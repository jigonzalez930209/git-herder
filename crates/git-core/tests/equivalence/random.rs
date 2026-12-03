//! Random histories (fast-import): many equal dates, several roots, octopus merges,
//! branches, light and annotated tags, a notes-like ref, detached or attached HEAD.
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// xorshift: reproducible without a dependency; the seed is printed on failure.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("git");
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).expect("utf8")
}

/// A random history written with fast-import; returns nothing, the repo is in `dir`.
pub fn build(dir: &Path, rng: &mut Rng) {
    git(dir, &["init", "-q", "-b", "main"]);
    let n = 2 + rng.below(40);
    let mut s = String::new();
    for i in 1..=n {
        // Few distinct dates: most orders are decided by ties.
        let t = 1_700_000_000 + 1000 * rng.below(4) as i64;
        // `reset` first: without `from` the commit is a root, not a child of the tip.
        s += &format!(
            "reset refs/heads/tmp\ncommit refs/heads/tmp\nmark :{i}\ncommitter C <c@x> {t} +0000\ndata 2\nc\n"
        );
        if i > 1 && rng.below(8) != 0 {
            let k = 1 + rng.below(3).min(i - 2);
            let mut ps: Vec<usize> = (0..k).map(|_| 1 + rng.below(i - 1)).collect();
            ps.dedup();
            s += &format!("from :{}\n", ps[0]);
            for p in &ps[1..] {
                if *p != ps[0] {
                    s += &format!("merge :{p}\n");
                }
            }
        }
        s += &format!("M 644 inline f{i}\ndata 2\nx\n\n");
    }
    // Refs on random commits: branches, light and annotated tags, a non-branch ref.
    for (k, name) in ["refs/heads/main", "refs/heads/zz", "refs/tags/t1", "refs/notes/x"]
        .iter()
        .enumerate()
    {
        if k == 0 || rng.below(2) == 0 {
            s += &format!("reset {name}\nfrom :{}\n\n", 1 + rng.below(n));
        }
    }
    if rng.below(2) == 0 {
        s += &format!(
            "tag a1\nfrom :{}\ntagger T <t@x> 1700000000 +0000\ndata 2\na\n\n",
            1 + rng.below(n)
        );
    }
    let mut child = Command::new("git")
        .current_dir(dir)
        .args(["fast-import", "--quiet", "--force"])
        .stdin(Stdio::piped())
        .spawn()
        .expect("fast-import");
    child.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success(), "fast-import failed:\n{s}");
    // HEAD: main (attached), or detached on a random commit.
    if rng.below(3) == 0 {
        let all = git(dir, &["rev-list", "--all"]);
        let oids: Vec<&str> = all.lines().collect();
        let pick = oids[rng.below(oids.len())];
        git(dir, &["update-ref", "--no-deref", "HEAD", pick]);
    }
}

/// A few commits on top of random existing ones, after the commit-graph was written.
pub fn add_commits(dir: &Path, rng: &mut Rng) {
    let all = git(dir, &["rev-list", "--all"]);
    let oids: Vec<String> = all.lines().map(str::to_owned).collect();
    for i in 0..1 + rng.below(5) {
        let t = 1_700_000_000 + 1000 * rng.below(4) as i64;
        let p1 = &oids[rng.below(oids.len())];
        let p2 = &oids[rng.below(oids.len())];
        let tree = git(dir, &["rev-parse", &format!("{p1}^{{tree}}")])
            .trim()
            .to_owned();
        let mut args = vec!["commit-tree", tree.as_str(), "-p", p1.as_str(), "-m", "late"];
        if p2 != p1 && rng.below(2) == 0 {
            args.extend(["-p", p2.as_str()]);
        }
        let out = Command::new("git")
            .current_dir(dir)
            .env("GIT_COMMITTER_DATE", format!("{t} +0000"))
            .env("GIT_AUTHOR_DATE", format!("{t} +0000"))
            .args(&args)
            .output()
            .unwrap();
        let oid = String::from_utf8(out.stdout).unwrap().trim().to_owned();
        git(dir, &["update-ref", &format!("refs/heads/late{i}"), &oid]);
    }
}
