//! Builders for real Git repositories in temporary directories.
//!
//! Uses the system `git` directly (not `git-core`) so fixtures stay independent of the
//! code under test. Identity, dates and config are pinned for deterministic output.
#![allow(clippy::missing_panics_doc)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use tempfile::TempDir;

/// Run git in `dir` with a pinned environment, panicking on failure.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_raw(dir, args);
    assert!(
        out.status.success(),
        "git {args:?} failed in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn git_raw(dir: &Path, args: &[&str]) -> std::process::Output {
    base_cmd(dir).args(args).output().expect("spawn git")
}

fn base_cmd(dir: &Path) -> Command {
    hermetic_env();
    let mut c = Command::new("git");
    c.current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Test Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "Test Committer")
        .env("GIT_COMMITTER_EMAIL", "committer@example.com")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_path())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "protocol.file.allow=always",
        ]);
    c
}

fn null_path() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

/// Make the environment of the *current process* hermetic for code under test that runs
/// git itself (global config disabled, identity set).
pub fn hermetic_env() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(set_hermetic_env);
}

fn set_hermetic_env() {
    let vars = [
        ("GIT_AUTHOR_NAME", "Test Author"),
        ("GIT_AUTHOR_EMAIL", "author@example.com"),
        ("GIT_COMMITTER_NAME", "Test Committer"),
        ("GIT_COMMITTER_EMAIL", "committer@example.com"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", null_path()),
        ("GIT_CONFIG_COUNT", "2"),
        ("GIT_CONFIG_KEY_0", "protocol.file.allow"),
        ("GIT_CONFIG_VALUE_0", "always"),
        ("GIT_CONFIG_KEY_1", "init.defaultBranch"),
        ("GIT_CONFIG_VALUE_1", "main"),
    ];
    for (k, v) in vars {
        // Runs exactly once, before any fixture spawns git (see `base_cmd`).
        #[allow(unsafe_code)]
        unsafe {
            std::env::set_var(k, v)
        };
    }
}

/// Sets an environment variable for the test process (e.g. a stand-in CLI path). Call
/// before the app starts its worker threads.
pub fn set_env(key: &str, value: &std::ffi::OsStr) {
    #[allow(unsafe_code)]
    // SAFETY: tests call this before spawning the threads that read the environment.
    unsafe {
        std::env::set_var(key, value)
    };
}

/// A repository in a temporary directory, deleted on drop.
pub struct TestRepo {
    pub dir: TempDir,
    /// The work tree: `dir` itself, or a fixed-name folder inside it ([`TestRepo::named`]).
    root: PathBuf,
    _fixed: Option<FixedDir>,
    clock: i64,
}

/// Removes a fixed-name fixture folder on drop.
struct FixedDir(PathBuf);

impl Drop for FixedDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl TestRepo {
    /// Empty repository (no commits).
    pub fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("gh-fixture-")
            .tempdir()
            .expect("tempdir");
        let root = dir.path().to_path_buf();
        Self::init(dir, root, None)
    }

    /// Empty repository in a folder called `name`, under a fixed parent
    /// (`<temp>/git-herder-fixtures/`), so names and paths shown in the UI are the same on
    /// every run (screenshot baselines). The folder is recreated; deleted on drop.
    pub fn named(name: &str) -> Self {
        let parent = std::env::temp_dir().join("git-herder-fixtures");
        std::fs::create_dir_all(&parent).expect("fixtures dir");
        let root = parent.join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).expect("fixture dir");
        let dir = tempfile::tempdir_in(&parent).expect("tempdir");
        let fixed = FixedDir(root.clone());
        Self::init(dir, root, Some(fixed))
    }

    fn init(dir: TempDir, root: PathBuf, fixed: Option<FixedDir>) -> Self {
        git(&root, &["init", "-q"]);
        git(&root, &["config", "user.name", "Test Author"]);
        git(&root, &["config", "user.email", "author@example.com"]);
        Self {
            dir,
            root,
            _fixed: fixed,
            clock: 1_700_000_000,
        }
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    pub fn git(&self, args: &[&str]) -> String {
        git(self.path(), args)
    }

    pub fn write(&self, rel: &str, content: &str) -> &Self {
        let p = self.path().join(rel);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(p, content).expect("write");
        self
    }

    pub fn write_bytes(&self, rel: &str, content: &[u8]) -> &Self {
        let p = self.path().join(rel);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(p, content).expect("write");
        self
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.path().join(rel)).expect("read")
    }

    /// Stage everything and commit with a deterministic, increasing date. Returns the oid.
    pub fn commit_all(&mut self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.commit_staged(msg)
    }

    pub fn commit_staged(&mut self, msg: &str) -> String {
        self.clock += 60;
        let date = format!("{} +0000", self.clock);
        let out = base_cmd(self.path())
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .args(["commit", "-q", "--allow-empty", "-m", msg])
            .output()
            .expect("commit");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        self.head()
    }

    /// Sets the clock of the next commit (`commit_*` adds 60 s first): equal or
    /// decreasing dates exercise history ordering.
    pub fn set_clock(&mut self, secs: i64) {
        self.clock = secs;
    }

    pub fn commit_file(&mut self, rel: &str, content: &str, msg: &str) -> String {
        self.write(rel, content);
        self.commit_all(msg)
    }

    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"]).trim().to_owned()
    }

    pub fn branch(&self, name: &str) {
        self.git(&["branch", name]);
    }

    pub fn checkout(&self, name: &str) {
        self.git(&["checkout", "-q", name]);
    }

    pub fn checkout_new(&self, name: &str) {
        self.git(&["checkout", "-q", "-b", name]);
    }

    /// Bare clone acting as `origin`, with upstream configured for `main`.
    pub fn add_bare_remote(&self) -> TempDir {
        let bare = tempfile::Builder::new()
            .prefix("gh-remote-")
            .tempdir()
            .expect("tempdir");
        git(bare.path(), &["init", "-q", "--bare"]);
        self.git(&["remote", "add", "origin", bare.path().to_str().expect("utf8")]);
        self.git(&["push", "-q", "-u", "origin", "HEAD:main"]);
        self.git(&["fetch", "-q", "origin"]);
        self.git(&["branch", "-q", "--set-upstream-to=origin/main"]);
        bare
    }

    /// Clone `remote` into a fresh temp dir (a second "user").
    pub fn clone_from(remote: &Path) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("gh-clone-")
            .tempdir()
            .expect("tempdir");
        git(dir.path(), &["clone", "-q", remote.to_str().expect("utf8"), "."]);
        git(dir.path(), &["config", "user.name", "Other"]);
        git(dir.path(), &["config", "user.email", "other@example.com"]);
        Self {
            root: dir.path().to_path_buf(),
            dir,
            _fixed: None,
            clock: 1_800_000_000,
        }
    }

    /// Generate `n` linear commits fast with `git fast-import` (branches every `branch_every`).
    pub fn fast_history(&self, n: usize, branch_every: usize) {
        let mut child = base_cmd(self.path())
            .args(["fast-import", "--quiet"])
            .stdin(Stdio::piped())
            .spawn()
            .expect("fast-import");
        let mut s = String::new();
        let mut mark_main = 0usize;
        for i in 1..=n {
            let on_side = branch_every > 0 && i % branch_every == 0 && mark_main > 0;
            let branch = if on_side {
                format!("refs/heads/side{i}")
            } else {
                "refs/heads/main".to_owned()
            };
            let content = format!("line {i}\n");
            let msg = format!("commit {i}");
            let (author, ts) = (i % 7, 1_600_000_000 + i * 600);
            s.push_str(&format!(
                "commit {branch}\nmark :{i}\nauthor A{author} <a{author}@x> {ts} +0000\ncommitter C <c@x> {ts} +0000\ndata {}\n{msg}\n",
                msg.len()
            ));
            if mark_main > 0 {
                s.push_str(&format!("from :{mark_main}\n"));
            }
            s.push_str(&format!(
                "M 644 inline f{}.txt\ndata {}\n{}\n",
                i % 50,
                content.len(),
                content
            ));
            if !on_side {
                mark_main = i;
            }
        }
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(s.as_bytes())
            .expect("write");
        assert!(child.wait().expect("wait").success());
        self.git(&["reset", "-q", "--hard", "main"]);
    }
}

impl Default for TestRepo {
    fn default() -> Self {
        Self::new()
    }
}

/// Every repository state needed by the integration suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Empty,
    Clean,
    Untracked,
    Unstaged,
    Staged,
    Ahead,
    Behind,
    Diverged,
    Detached,
    Conflict,
    WithWorktree,
    WithSubmodule,
}

impl Scenario {
    pub const ALL: [Scenario; 12] = [
        Scenario::Empty,
        Scenario::Clean,
        Scenario::Untracked,
        Scenario::Unstaged,
        Scenario::Staged,
        Scenario::Ahead,
        Scenario::Behind,
        Scenario::Diverged,
        Scenario::Detached,
        Scenario::Conflict,
        Scenario::WithWorktree,
        Scenario::WithSubmodule,
    ];
}

/// A built scenario; keeps helper directories alive.
pub struct Built {
    pub repo: TestRepo,
    pub keep: Vec<TempDir>,
}

pub fn build(s: Scenario) -> Built {
    build_in(s, TestRepo::new())
}

/// [`build`] in a fixed-name folder ([`TestRepo::named`]), for screenshot baselines.
pub fn build_named(s: Scenario, name: &str) -> Built {
    build_in(s, TestRepo::named(name))
}

fn build_in(s: Scenario, mut r: TestRepo) -> Built {
    let mut keep = Vec::new();
    if s == Scenario::Empty {
        return Built { repo: r, keep };
    }
    r.commit_file("README.md", "hello\n", "init");
    match s {
        Scenario::Empty | Scenario::Clean => {}
        Scenario::Untracked => {
            r.write("new file.txt", "x");
        }
        Scenario::Unstaged => {
            r.write("README.md", "changed\n");
        }
        Scenario::Staged => {
            r.write("staged.txt", "s");
            r.git(&["add", "staged.txt"]);
        }
        Scenario::Ahead => {
            keep.push(r.add_bare_remote());
            r.commit_file("a.txt", "a", "local 1");
            r.commit_file("b.txt", "b", "local 2");
        }
        Scenario::Behind | Scenario::Diverged => {
            let bare = r.add_bare_remote();
            let mut other = TestRepo::clone_from(bare.path());
            other.commit_file("remote.txt", "r", "remote change");
            other.git(&["push", "-q", "origin", "HEAD:main"]);
            if s == Scenario::Diverged {
                r.commit_file("local.txt", "l", "local change");
            }
            r.git(&["fetch", "-q", "origin"]);
            keep.push(bare);
            keep.push(other.dir);
        }
        Scenario::Detached => {
            let first = r.head();
            r.commit_file("x", "x", "second");
            r.git(&["checkout", "-q", "--detach", &first]);
        }
        Scenario::Conflict => {
            r.commit_file("c.txt", "base\n", "base");
            r.checkout_new("other");
            r.commit_file("c.txt", "theirs\n", "theirs");
            r.checkout("main");
            r.commit_file("c.txt", "ours\n", "ours");
            let _ = git_raw(r.path(), &["merge", "other"]);
        }
        Scenario::WithWorktree => {
            let wt = tempfile::Builder::new()
                .prefix("gh-wt-")
                .tempdir()
                .expect("tempdir");
            let p = wt.path().join("wt");
            r.git(&[
                "worktree",
                "add",
                "-q",
                "-b",
                "wt-branch",
                p.to_str().expect("utf8"),
            ]);
            keep.push(wt);
        }
        Scenario::WithSubmodule => {
            let mut sub = TestRepo::new();
            sub.commit_file("lib.rs", "pub fn x() {}\n", "lib");
            r.git(&[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                sub.path().to_str().expect("utf8"),
                "libs/sub",
            ]);
            r.commit_all("add submodule");
            keep.push(sub.dir);
        }
    }
    Built { repo: r, keep }
}

/// Path helper for tests that need a non-repository directory.
pub fn plain_dir() -> TempDir {
    tempfile::tempdir().expect("tempdir")
}

pub fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub fn join(p: &Path, rel: &str) -> PathBuf {
    p.join(rel)
}
