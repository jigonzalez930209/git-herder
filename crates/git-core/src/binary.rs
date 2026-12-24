use std::path::{Path, PathBuf};
use std::process::Command;

use crate::GitError;

/// Oldest Git release supported (porcelain v2 `-z`, `worktree list -z`, `--no-optional-locks`).
pub const MIN_GIT_VERSION: GitVersion = GitVersion {
    major: 2,
    minor: 36,
    patch: 0,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl GitVersion {
    /// Parse `git version 2.43.0` / `git version 2.39.3 (Apple Git-146)` / `2.41.0.windows.1`.
    pub fn parse(text: &str) -> Option<Self> {
        let rest = text.trim().strip_prefix("git version ")?;
        let token = rest.split_whitespace().next()?;
        let mut nums = token.split('.').map(|p| {
            p.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse::<u32>()
                .ok()
        });
        let major = nums.next()??;
        let minor = nums.next()??;
        let patch = nums.next().flatten().unwrap_or(0);
        Some(Self { major, minor, patch })
    }
}

impl std::fmt::Display for GitVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A located and version-checked `git` executable.
#[derive(Clone, Debug)]
pub struct GitBinary {
    pub path: PathBuf,
    pub version: GitVersion,
}

impl GitBinary {
    /// Find `git` (honouring `GIT_HERDER_GIT`, then `PATH`) and check its version.
    pub fn discover() -> Result<Self, GitError> {
        let candidate = std::env::var_os("GIT_HERDER_GIT")
            .map(PathBuf::from)
            .or_else(|| find_in_path(if cfg!(windows) { "git.exe" } else { "git" }))
            .ok_or(GitError::NotFound)?;
        Self::at(&candidate)
    }

    pub fn at(path: &Path) -> Result<Self, GitError> {
        let mut c = Command::new(path);
        c.arg("--version").env("LC_ALL", "C");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = c.output().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                GitError::NotFound
            } else {
                GitError::Spawn(e)
            }
        })?;
        let text = String::from_utf8_lossy(&out.stdout);
        let version = GitVersion::parse(&text).ok_or_else(|| GitError::Parse(text.to_string()))?;
        if version < MIN_GIT_VERSION {
            return Err(GitError::TooOld {
                found: version.to_string(),
                required: MIN_GIT_VERSION.to_string(),
            });
        }
        Ok(Self {
            path: path.to_path_buf(),
            version,
        })
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_versions() {
        assert_eq!(
            GitVersion::parse("git version 2.43.0\n"),
            Some(GitVersion {
                major: 2,
                minor: 43,
                patch: 0
            })
        );
        assert_eq!(
            GitVersion::parse("git version 2.39.3 (Apple Git-146)"),
            Some(GitVersion {
                major: 2,
                minor: 39,
                patch: 3
            })
        );
        assert_eq!(
            GitVersion::parse("git version 2.41.0.windows.1"),
            Some(GitVersion {
                major: 2,
                minor: 41,
                patch: 0
            })
        );
        assert_eq!(GitVersion::parse("nope"), None);
        assert!(GitVersion::parse("git version 2.20.1").unwrap() < MIN_GIT_VERSION);
    }
    #[test]
    fn discovers_system_git() {
        let git = GitBinary::discover().expect("git installed");
        assert!(git.version >= MIN_GIT_VERSION);
    }
}
