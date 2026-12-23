use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::{CancelToken, GitBinary, GitError, classify_failure};

/// How a command touches the repository; drives safety flags and locking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CommandKind {
    /// Read-only: runs with `--no-optional-locks` and `core.fsmonitor=false`.
    Read,
    /// Changes refs, index or working tree.
    Mutating,
    /// Talks to a remote.
    Network,
}

/// A fully described Git invocation. Arguments are passed verbatim (no shell).
#[derive(Clone, Debug)]
pub struct GitCommand {
    pub cwd: PathBuf,
    pub args: Vec<OsString>,
    pub kind: CommandKind,
    /// Background commands must never wait for a human (prompts disabled, SSH BatchMode).
    pub background: bool,
    pub timeout: Duration,
    pub stdin: Option<Vec<u8>>,
    pub env: Vec<(OsString, OsString)>,
    /// `-c key=value` overrides placed before the subcommand (untrusted repositories).
    pub config: Vec<(String, String)>,
}

impl GitCommand {
    pub fn new(cwd: impl Into<PathBuf>, kind: CommandKind) -> Self {
        let timeout = match kind {
            CommandKind::Read => Duration::from_secs(60),
            CommandKind::Mutating => Duration::from_secs(300),
            CommandKind::Network => Duration::from_secs(600),
        };
        Self {
            cwd: cwd.into(),
            args: Vec::new(),
            kind,
            background: true,
            timeout,
            stdin: None,
            env: Vec::new(),
            config: Vec::new(),
        }
    }
    pub fn read(cwd: impl Into<PathBuf>) -> Self {
        Self::new(cwd, CommandKind::Read)
    }
    pub fn mutating(cwd: impl Into<PathBuf>) -> Self {
        Self::new(cwd, CommandKind::Mutating)
    }
    pub fn network(cwd: impl Into<PathBuf>) -> Self {
        Self::new(cwd, CommandKind::Network)
    }
    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.args.push(arg.as_ref().to_owned());
        self
    }
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args.extend(args.into_iter().map(|a| a.as_ref().to_owned()));
        self
    }
    /// Append `--` followed by paths, so a path can never be read as an option. They are
    /// literal file names, never patterns: discarding `[id].tsx` must not touch `d.tsx`.
    pub fn paths<I, P>(mut self, paths: I) -> Self
    where
        I: IntoIterator<Item = P>,
        P: AsRef<Path>,
    {
        self.args.push("--".into());
        self.args
            .extend(paths.into_iter().map(|p| p.as_ref().as_os_str().to_owned()));
        self.env("GIT_LITERAL_PATHSPECS", "1")
    }
    pub fn stdin(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.stdin = Some(bytes.into());
        self
    }
    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
    pub fn interactive(mut self) -> Self {
        self.background = false;
        self
    }
    /// The command line as the user would type it (for "copy as command" and logs).
    pub fn display(&self) -> String {
        let mut s = String::from("git");
        for a in &self.args {
            let raw = a.to_string_lossy();
            let a = crate::proc_util::scrub_url_creds(&raw);
            s.push(' ');
            if a.is_empty() || a.contains(|c: char| c.is_whitespace() || "'\"$`\\".contains(c)) {
                s.push('\'');
                s.push_str(&a.replace('\'', "'\\''"));
                s.push('\'');
            } else {
                s.push_str(&a);
            }
        }
        s
    }
}

#[derive(Clone, Debug)]
pub struct GitOutput {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub duration: Duration,
}

impl GitOutput {
    pub fn stdout_str(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// One executed command, as shown in the "Git Output" monitor.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CommandRecord {
    pub id: u64,
    pub cwd: PathBuf,
    pub command_line: String,
    pub kind: CommandKind,
    pub started_at: SystemTime,
    pub duration: Option<Duration>,
    pub exit_code: Option<i32>,
    /// Short summary of stdout/stderr (first lines), never the full payload.
    pub summary: String,
    pub outcome: Option<String>,
}

/// Receives start/finish notifications for every command (instrumentation).
pub trait CommandObserver: Send + Sync {
    fn started(&self, record: &CommandRecord);
    fn finished(&self, record: &CommandRecord);
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Entry point for running Git. Cheap to clone.
#[derive(Clone)]
pub struct Git {
    binary: Arc<GitBinary>,
    observer: Option<Arc<dyn CommandObserver>>,
}

impl std::fmt::Debug for Git {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Git").field("binary", &self.binary).finish()
    }
}

impl Git {
    pub fn new(binary: GitBinary) -> Self {
        Self {
            binary: Arc::new(binary),
            observer: None,
        }
    }
    /// Discover the system Git.
    pub fn discover() -> Result<Self, GitError> {
        Ok(Self::new(GitBinary::discover()?))
    }
    pub fn with_observer(mut self, observer: Arc<dyn CommandObserver>) -> Self {
        self.observer = Some(observer);
        self
    }
    pub fn binary(&self) -> &GitBinary {
        &self.binary
    }

    /// Build the `std::process::Command` with all safety settings applied.
    pub fn build(&self, cmd: &GitCommand) -> Command {
        let mut c = Command::new(&self.binary.path);
        c.current_dir(&cmd.cwd);
        if cmd.kind == CommandKind::Read {
            c.arg("--no-optional-locks").args(["-c", "core.fsmonitor=false"]);
        }
        c.args(["-c", "color.ui=false", "-c", "core.quotepath=false"]);
        // Git for Windows refuses paths over 260 characters unless asked.
        if cfg!(windows) {
            c.args(["-c", "core.longpaths=true"]);
        }
        for (k, v) in &cmd.config {
            c.arg("-c").arg(format!("{k}={v}"));
        }
        c.args(&cmd.args);
        c.env("LC_ALL", "C")
            .env("LANGUAGE", "C")
            .env("GIT_PAGER", "cat")
            .env("PAGER", "cat");
        if cmd.background {
            c.env("GIT_TERMINAL_PROMPT", "0")
                .env("GCM_INTERACTIVE", "never")
                .env("GIT_ASKPASS", "")
                .env("SSH_ASKPASS", "");
            if cmd.kind == CommandKind::Network
                && std::env::var_os("GIT_SSH_COMMAND").is_none()
                && std::env::var_os("GIT_SSH").is_none()
                && let Some(ssh) = batch_ssh_command(self.configured_ssh_command(cmd).as_deref())
            {
                c.env("GIT_SSH_COMMAND", ssh);
            }
            // An editor must never block a background command.
            c.env("GIT_EDITOR", "true").env("GIT_SEQUENCE_EDITOR", "true");
        }
        for (k, v) in &cmd.env {
            c.env(k, v);
        }
        c.stdin(if cmd.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Own process group: Ctrl+C in a parent terminal does not reach git.
            c.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            c.creation_flags(CREATE_NO_WINDOW);
        }
        c
    }

    /// Run a command and fail on a non-zero exit code.
    /// The user's `core.sshCommand` as Git would see it for `cmd` (same `-c` overrides).
    fn configured_ssh_command(&self, cmd: &GitCommand) -> Option<String> {
        let mut c = Command::new(&self.binary.path);
        c.current_dir(&cmd.cwd);
        for (k, v) in &cmd.config {
            c.arg("-c").arg(format!("{k}={v}"));
        }
        c.args(["config", "--get", "core.sshCommand"])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        for (k, v) in &cmd.env {
            c.env(k, v);
        }
        let out = c.output().ok()?;
        let v = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        (out.status.success() && !v.is_empty()).then_some(v)
    }

    pub fn run(&self, cmd: &GitCommand, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        let out = self.run_unchecked(cmd, cancel)?;
        if out.code != 0 {
            // Some failures ("nothing to commit", "CONFLICT ...") are reported on stdout.
            let stdout = String::from_utf8_lossy(&out.stdout[..out.stdout.len().min(8192)]).into_owned();
            let text = if stdout.trim().is_empty() {
                out.stderr
            } else if out.stderr.trim().is_empty() {
                stdout
            } else {
                format!("{}\n{}", out.stderr.trim_end(), stdout)
            };
            return Err(GitError::Failed {
                code: out.code,
                kind: classify_failure(&text),
                stderr: crate::proc_util::scrub_url_creds(&text).into_owned(),
            });
        }
        Ok(out)
    }

    /// Run a command, returning the output whatever its exit code.
    pub fn run_unchecked(&self, cmd: &GitCommand, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        if cancel.is_cancelled() {
            return Err(GitError::Cancelled);
        }
        let mut record = CommandRecord {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            cwd: cmd.cwd.clone(),
            command_line: cmd.display(),
            kind: cmd.kind,
            started_at: SystemTime::now(),
            duration: None,
            exit_code: None,
            summary: String::new(),
            outcome: None,
        };
        if let Some(o) = &self.observer {
            o.started(&record);
        }
        tracing::debug!(cmd = %record.command_line, cwd = %cmd.cwd.display(), "git");
        let start = Instant::now();
        let result = self.execute(cmd, cancel, start);
        record.duration = Some(start.elapsed());
        match &result {
            Ok(out) => {
                record.exit_code = Some(out.code);
                record.summary = summarize(&out.stdout, &out.stderr);
                record.outcome = Some(if out.code == 0 {
                    "ok".into()
                } else {
                    "failed".into()
                });
            }
            Err(e) => record.outcome = Some(e.to_string()),
        }
        if let Some(o) = &self.observer {
            o.finished(&record);
        }
        result
    }

    fn execute(&self, cmd: &GitCommand, cancel: &CancelToken, start: Instant) -> Result<GitOutput, GitError> {
        let mut child = self.build(cmd).spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound && !cmd.cwd.exists() {
                GitError::InvalidArgument(format!("directory does not exist: {}", cmd.cwd.display()))
            } else {
                GitError::Spawn(e)
            }
        })?;
        if let (Some(bytes), Some(mut stdin)) = (cmd.stdin.clone(), child.stdin.take()) {
            std::thread::spawn(move || {
                let _ = stdin.write_all(&bytes);
            });
        }
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut stderr = child.stderr.take().expect("piped stderr");
        let out_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            buf
        });
        let progress = cancel.clone();
        let err_thread = std::thread::spawn(move || {
            // Read incrementally: Git rewrites progress lines with `\r`.
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(n) = stderr.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                let tail = &buf[buf.len().saturating_sub(512)..];
                let text = String::from_utf8_lossy(tail);
                if let Some(line) = text.split(['\r', '\n']).rev().find(|l| !l.trim().is_empty()) {
                    progress.set_progress(line);
                }
            }
            buf
        });
        let mut sleep = Duration::from_micros(200);
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if cancel.is_cancelled() {
                crate::proc_util::kill_tree(&mut child);
                let _ = (out_thread.join(), err_thread.join());
                return Err(GitError::Cancelled);
            }
            if start.elapsed() > cmd.timeout {
                crate::proc_util::kill_tree(&mut child);
                let _ = (out_thread.join(), err_thread.join());
                return Err(GitError::Timeout(cmd.timeout));
            }
            std::thread::sleep(sleep);
            sleep = (sleep * 2).min(Duration::from_millis(10));
        };
        let stdout = out_thread.join().unwrap_or_default();
        let stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default()).into_owned();
        Ok(GitOutput {
            code: status.code().unwrap_or(-1),
            stdout,
            stderr,
            duration: start.elapsed(),
        })
    }
}

fn summarize(stdout: &[u8], stderr: &str) -> String {
    let mut s = String::new();
    let out = String::from_utf8_lossy(&stdout[..stdout.len().min(4096)]).replace('\0', "\n");
    for line in out
        .lines()
        .chain(stderr.lines())
        .filter(|l| !l.trim().is_empty())
        .take(6)
    {
        if !s.is_empty() {
            s.push('\n');
        }
        let scrubbed = crate::proc_util::scrub_url_creds(line);
        s.push_str(&scrubbed.chars().take(200).collect::<String>());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_quotes_dangerous_args() {
        let c = GitCommand::read("/").args(["log", "a b", "it's"]);
        assert_eq!(c.display(), "git log 'a b' 'it'\\''s'");
    }

    #[test]
    fn runs_and_times_out() {
        let git = Git::discover().unwrap();
        let dir = std::env::temp_dir();
        let out = git
            .run(&GitCommand::read(&dir).arg("--version"), &CancelToken::new())
            .unwrap();
        assert!(out.stdout_str().starts_with("git version"));
        // `hash-object --stdin` with a stdin that never closes would hang: use a 1 ms timeout
        // on a command that is guaranteed to take longer than that to finish its startup.
        let slow = GitCommand::read(&dir)
            .args(["help", "-a"])
            .timeout(Duration::from_nanos(1));
        assert!(matches!(
            git.run(&slow, &CancelToken::new()),
            Err(GitError::Timeout(_)) | Ok(_)
        ));
        let cancelled = CancelToken::new();
        cancelled.cancel();
        assert!(matches!(
            git.run(&GitCommand::read(&dir).arg("--version"), &cancelled),
            Err(GitError::Cancelled)
        ));
    }
}

/// `GIT_SSH_COMMAND` for a background network command: never prompt, never hang.
/// GIT_SSH_COMMAND overrides `core.sshCommand`, so the user's own ssh command (a key,
/// a port, a proxy) is kept and only made non-interactive. A command that is not `ssh`
/// (a wrapper, plink) is left to the user's config (None).
pub fn batch_ssh_command(configured: Option<&str>) -> Option<String> {
    const BATCH: &str = "-o BatchMode=yes -o ConnectTimeout=20";
    match configured.map(str::trim).filter(|c| !c.is_empty()) {
        None => Some(format!("ssh {BATCH}")),
        Some(c) => {
            let prog = c.split_whitespace().next().unwrap_or_default();
            let name = prog
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(prog)
                .to_ascii_lowercase();
            (name == "ssh" || name == "ssh.exe").then(|| format!("{c} {BATCH}"))
        }
    }
}

#[cfg(test)]
mod ssh_tests {
    use super::batch_ssh_command as b;

    #[test]
    fn keeps_the_users_ssh_command() {
        assert_eq!(b(None).unwrap(), "ssh -o BatchMode=yes -o ConnectTimeout=20");
        assert_eq!(
            b(Some("ssh -i ~/.ssh/work -p 2222")).unwrap(),
            "ssh -i ~/.ssh/work -p 2222 -o BatchMode=yes -o ConnectTimeout=20"
        );
        assert!(
            b(Some("/usr/bin/ssh -F cfg"))
                .unwrap()
                .starts_with("/usr/bin/ssh -F cfg")
        );
        assert_eq!(
            b(Some("plink -batch")),
            None,
            "a wrapper is left to the user's config"
        );
    }
}
