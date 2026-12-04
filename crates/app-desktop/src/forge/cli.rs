//! Running the forge CLIs: which one fits a remote, and a non-interactive runner with a
//! timeout and cooperative cancellation. `GIT_HERDER_GH`, `GIT_HERDER_GLAB` and
//! `GIT_HERDER_TEA` override the program (tests use recorded-output stand-ins).
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use git_core::CancelToken;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forge {
    GitHub,
    GitLab,
    Gitea,
}

impl Forge {
    /// The forge of a remote URL (`https://host/…`, `git@host:…`, `ssh://git@host/…`).
    pub fn from_url(url: &str) -> Option<Forge> {
        let rest = url.split("://").nth(1).unwrap_or(url);
        let rest = rest.rsplit('@').next().unwrap_or(rest);
        let host = rest.split([':', '/']).next()?.to_ascii_lowercase();
        if host.contains("github") {
            Some(Forge::GitHub)
        } else if host.contains("gitlab") {
            Some(Forge::GitLab)
        } else if host.contains("codeberg") || host.contains("gitea") || host.contains("forgejo") {
            Some(Forge::Gitea)
        } else {
            None
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Forge::GitHub => "GitHub",
            Forge::GitLab => "GitLab",
            Forge::Gitea => "Gitea",
        }
    }

    pub fn cli(self) -> ForgeCli {
        let (program, env) = match self {
            Forge::GitHub => ("gh", "GIT_HERDER_GH"),
            Forge::GitLab => ("glab", "GIT_HERDER_GLAB"),
            Forge::Gitea => ("tea", "GIT_HERDER_TEA"),
        };
        ForgeCli {
            forge: self,
            program: std::env::var(env).unwrap_or_else(|_| program.to_owned()),
        }
    }
}

pub struct ForgeCli {
    pub forge: Forge,
    pub program: String,
}

const TIMEOUT: Duration = Duration::from_secs(30);

impl ForgeCli {
    /// Runs the CLI in `dir` with no prompts and no colour; stdout on success.
    pub fn run(&self, dir: &Path, args: &[&str], cancel: &CancelToken) -> Result<String, String> {
        let mut cmd = Command::new(&self.program);
        cmd.args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("GH_PROMPT_DISABLED", "1")
            .env("GLAB_NO_PROMPT", "1")
            .env("NO_COLOR", "1")
            .env("GIT_TERMINAL_PROMPT", "0");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", self.program))?;
        let mut stdout = child.stdout.take().ok_or("missing stdout")?;
        let mut stderr = child.stderr.take().ok_or("missing stderr")?;
        let out_thread = std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = Vec::new();
            let _ = stdout.by_ref().take(4 * 1024 * 1024).read_to_end(&mut buf);
            buf
        });
        let err_thread = std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = Vec::new();
            let _ = stderr.by_ref().take(4 * 1024 * 1024).read_to_end(&mut buf);
            buf
        });
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                let out = out_thread.join().unwrap_or_default();
                let err_bytes = err_thread.join().unwrap_or_default();
                return if status.success() {
                    Ok(String::from_utf8_lossy(&out).into_owned())
                } else {
                    let err = String::from_utf8_lossy(&err_bytes);
                    Err(err
                        .lines()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("failed")
                        .to_owned())
                };
            }
            if cancel.is_cancelled() || start.elapsed() > TIMEOUT {
                let _ = child.kill();
                let _ = child.wait();
                let _ = (out_thread.join(), err_thread.join());
                return Err(if cancel.is_cancelled() {
                    "cancelled"
                } else {
                    "timed out"
                }
                .into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Open pull requests and recent CI runs.
    pub fn fetch(&self, dir: &Path, cancel: &CancelToken) -> ForgeData {
        let mut d = ForgeData {
            forge: Some(self.forge),
            ..Default::default()
        };
        let r = match self.forge {
            Forge::GitHub => self
                .run(
                    dir,
                    &[
                        "pr",
                        "list",
                        "--state",
                        "open",
                        "--limit",
                        "100",
                        "--json",
                        "number,title,headRefName,state,isDraft,url,reviewDecision,statusCheckRollup",
                    ],
                    cancel,
                )
                .and_then(|j| parse_gh_prs(&j))
                .and_then(|prs| {
                    d.prs = prs;
                    self.run(
                        dir,
                        &[
                            "run",
                            "list",
                            "--limit",
                            "50",
                            "--json",
                            "headBranch,headSha,status,conclusion",
                        ],
                        cancel,
                    )
                    .and_then(|j| parse_gh_runs(&j))
                }),
            Forge::GitLab => self
                .run(dir, &["mr", "list", "-F", "json"], cancel)
                .and_then(|j| parse_glab_mrs(&j))
                .and_then(|prs| {
                    d.prs = prs;
                    self.run(dir, &["ci", "list", "-F", "json"], cancel)
                        .and_then(|j| parse_glab_pipelines(&j))
                }),
            Forge::Gitea => self
                .run(
                    dir,
                    &[
                        "pulls",
                        "list",
                        "--output",
                        "json",
                        "--fields",
                        "index,title,head,state,url",
                    ],
                    cancel,
                )
                .and_then(|j| parse_tea_prs(&j))
                .map(|prs| {
                    d.prs = prs;
                    Vec::new()
                }),
        };
        match r {
            Ok(runs) => d.runs = runs,
            Err(e) => d.error = Some(e),
        }
        d
    }

    /// Opens a pull request from `branch` (already pushed); returns the CLI's output (URL).
    pub fn create(
        &self,
        dir: &Path,
        branch: &str,
        title: &str,
        cancel: &CancelToken,
    ) -> Result<String, String> {
        git_core::validate_branch_name(branch).map_err(|e| e.to_string())?;
        let head_flag = format!("--head={branch}");
        let source_flag = format!("--source-branch={branch}");
        let title_flag = format!("--title={title}");
        let args: Vec<&str> = match self.forge {
            Forge::GitHub => vec!["pr", "create", &head_flag, &title_flag, "--body="],
            Forge::GitLab => vec![
                "mr",
                "create",
                &source_flag,
                &title_flag,
                "--description=",
                "--yes",
            ],
            Forge::Gitea => vec!["pulls", "create", &head_flag, &title_flag],
        };
        self.run(dir, &args, cancel).map(|o| o.trim().to_owned())
    }

    /// Checks out a pull request locally.
    pub fn checkout(&self, dir: &Path, number: u64, cancel: &CancelToken) -> Result<String, String> {
        let n = number.to_string();
        let args: Vec<&str> = match self.forge {
            Forge::GitHub => vec!["pr", "checkout", &n],
            Forge::GitLab => vec!["mr", "checkout", &n],
            Forge::Gitea => vec!["pulls", "checkout", &n],
        };
        self.run(dir, &args, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_from_remote_urls() {
        assert_eq!(Forge::from_url("https://github.com/o/r.git"), Some(Forge::GitHub));
        assert_eq!(Forge::from_url("git@github.com:o/r.git"), Some(Forge::GitHub));
        assert_eq!(
            Forge::from_url("ssh://git@gitlab.example.com:2222/o/r"),
            Some(Forge::GitLab)
        );
        assert_eq!(Forge::from_url("https://codeberg.org/o/r"), Some(Forge::Gitea));
        assert_eq!(Forge::from_url("/srv/git/r.git"), None);
        assert_eq!(Forge::from_url("https://example.com/o/r"), None);
    }
}
