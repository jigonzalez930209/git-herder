//! Untrusted repositories: Git configuration that runs programs is neutralised.
//!
//! A repository's own config (`.git/config`, `config.worktree` and the files they
//! include) can make ordinary commands execute programs: `status` runs filter drivers
//! and `core.fsmonitor`, `diff` and `blame` run `textconv`, commits run hooks, fetches
//! run `core.sshCommand`. A repository received as an archive or copied folder carries
//! that config with it. Until the user trusts the repository, every command gets
//! `-c key=<neutral>` for each such key the repository itself sets, and hooks are off.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::{CancelToken, Git, GitCommand, GitError};

/// Applied to every command of an untrusted repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UntrustedPolicy {
    /// An empty directory used as `core.hooksPath` (the repository's hooks never run).
    pub hooks_dir: PathBuf,
}

/// Lowercases the section and variable name while preserving subsection case.
fn canonical_config_key(key: &str) -> String {
    let Some(first) = key.find('.') else {
        return key.to_ascii_lowercase();
    };
    let Some(last) = key.rfind('.') else {
        return key.to_ascii_lowercase();
    };
    if first == last {
        return key.to_ascii_lowercase();
    }
    format!(
        "{}{}{}",
        key[..first].to_ascii_lowercase(),
        &key[first..=last],
        key[last + 1..].to_ascii_lowercase()
    )
}

/// Overrides for the keys a repository-scoped config may set, given its effective
/// config as `(scope, key, value)`. Only `local` / `worktree` keys are neutralised: the
/// user's own global and system config stays in force.
pub fn overrides_for(entries: &[(String, String, String)], hooks_dir: &Path) -> Vec<(String, String)> {
    let mut out = vec![
        ("core.fsmonitor".to_owned(), "false".to_owned()),
        (
            "core.hooksPath".to_owned(),
            hooks_dir.to_string_lossy().into_owned(),
        ),
    ];
    for (scope, key, _) in entries {
        if scope != "local" && scope != "worktree" {
            continue;
        }
        let k = key.to_ascii_lowercase();
        let neutral = match k.as_str() {
            "core.fsmonitor" | "core.hookspath" => None, // always overridden above
            "core.sshcommand" => Some("ssh"),
            "core.gitproxy" | "core.askpass" | "core.alternaterefscommand" | "diff.external" => Some(""),
            "core.pager" | "core.editor" | "sequence.editor" | "commit.template" => Some(""),
            "credential.helper" => Some(""),
            "gpg.program" | "gpg.openpgp.program" => Some("gpg"),
            "gpg.ssh.program" => Some("ssh-keygen"),
            "gpg.ssh.defaultkeycommand" | "uploadpack.packobjectshook" => Some(""),
            "gpg.x509.program" => Some("gpgsm"),
            _ if k.starts_with("credential.") && k.ends_with(".helper") => Some(""),
            _ if k.ends_with(".textconv") => Some(""),
            _ if k.starts_with("diff.") && k.ends_with(".command") => Some(""),
            _ if k.starts_with("filter.")
                && (k.ends_with(".clean") || k.ends_with(".smudge") || k.ends_with(".process")) =>
            {
                Some("")
            }
            _ if k.starts_with("merge.") && k.ends_with(".driver") => Some(""),
            _ if k.starts_with("remote.") && k.ends_with(".uploadpack") => Some("git-upload-pack"),
            _ if k.starts_with("remote.") && k.ends_with(".receivepack") => Some("git-receive-pack"),
            _ if k.starts_with("remote.") && k.ends_with(".vcs") => Some(""),
            _ if k.starts_with("submodule.") && k.ends_with(".update") => Some("none"),
            _ if k.starts_with("protocol.") && k.ends_with(".allow") => Some("user"),
            "protocol.allow" => Some("user"),
            _ => None,
        };
        let canon = canonical_config_key(key);
        if let Some(v) = neutral
            && !out.iter().any(|(ok, _)| canonical_config_key(ok) == canon)
        {
            out.push((key.clone(), v.to_owned()));
        }
    }
    out
}

/// Parses `git config --list --show-scope -z` output into `(scope, key, value)`.
pub fn parse_scoped_list(raw: &[u8]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut parts = raw.split(|b| *b == 0).filter(|p| !p.is_empty());
    // Each entry is "<scope>\0<key>\n<value>\0".
    while let (Some(scope), Some(kv)) = (parts.next(), parts.next()) {
        let scope = String::from_utf8_lossy(scope).into_owned();
        let kv = String::from_utf8_lossy(kv);
        let (k, v) = kv.split_once('\n').unwrap_or((&kv, ""));
        out.push((scope, k.to_owned(), v.to_owned()));
    }
    out
}

type CacheKey = (PathBuf, Option<SystemTime>, Option<SystemTime>);

/// Per repository, recomputed when its config files change.
type Overrides = Vec<(String, String)>;
type Cache = Option<HashMap<PathBuf, (CacheKey, Overrides)>>;

static CACHE: Mutex<Cache> = Mutex::new(None);

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn resolve_git_dir(root: &Path) -> (PathBuf, PathBuf) {
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_file() {
        std::fs::read_to_string(&dot_git)
            .ok()
            .and_then(|s| {
                s.lines()
                    .next()
                    .and_then(|l| l.strip_prefix("gitdir:"))
                    .map(|p| p.trim().to_owned())
            })
            .map(|p| {
                let rel = PathBuf::from(p);
                if rel.is_absolute() { rel } else { root.join(rel) }
            })
            .unwrap_or(dot_git)
    } else if dot_git.is_dir() {
        dot_git
    } else if root.join("config").is_file() {
        root.to_path_buf()
    } else {
        dot_git
    };
    let common_dir = std::fs::read_to_string(git_dir.join("commondir"))
        .ok()
        .map(|s| {
            let rel = PathBuf::from(s.trim());
            if rel.is_absolute() { rel } else { git_dir.join(rel) }
        })
        .unwrap_or_else(|| git_dir.clone());
    (git_dir, common_dir)
}

/// The overrides for the repository at `root` (cached; one `git config` call when the
/// repository's config changed). Listing the config never runs anything.
pub fn untrusted_overrides(
    git: &Git,
    root: &Path,
    policy: &UntrustedPolicy,
    cancel: &CancelToken,
) -> Result<Vec<(String, String)>, GitError> {
    let (git_dir, common_dir) = resolve_git_dir(root);
    let key: CacheKey = (
        policy.hooks_dir.clone(),
        mtime(&common_dir.join("config")),
        mtime(&git_dir.join("config.worktree")),
    );
    if let Some((k, v)) = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .get(root)
        && *k == key
    {
        return Ok(v.clone());
    }
    let cmd = GitCommand::read(root).args(["config", "--list", "--show-scope", "--includes", "-z"]);
    let out = git.run_unchecked(&cmd, cancel)?;
    let parsed = parse_scoped_list(&out.stdout);
    let has_local_include = parsed.iter().any(|(scope, k, _)| {
        (scope == "local" || scope == "worktree")
            && (k.eq_ignore_ascii_case("include.path")
                || (k.to_ascii_lowercase().starts_with("includeif.")
                    && k.to_ascii_lowercase().ends_with(".path")))
    });
    let list = overrides_for(&parsed, &policy.hooks_dir);
    if !has_local_include {
        CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert_with(HashMap::new)
            .insert(root.to_path_buf(), (key, list.clone()));
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(scope: &str, k: &str, v: &str) -> (String, String, String) {
        (scope.into(), k.into(), v.into())
    }

    #[test]
    fn only_repository_scoped_keys_are_neutralised() {
        let list = [
            e("global", "credential.helper", "osxkeychain"),
            e("local", "filter.lfs.process", "git-lfs filter-process"),
            e("local", "filter.a.clean", "true"),
            e("local", "filter.A.clean", "evil"),
            e("local", "diff.evil.textconv", "sh -c x"),
            e("worktree", "core.sshCommand", "evil"),
            e("local", "gpg.ssh.defaultKeyCommand", "evil"),
            e("local", "uploadpack.packObjectsHook", "evil"),
            e("local", "submodule.evil.update", "!evil"),
            e("local", "user.name", "Someone"),
        ];
        let o = overrides_for(&list, Path::new("/no-hooks"));
        let get = |k: &str| o.iter().find(|(ok, _)| ok == k).map(|(_, v)| v.as_str());
        assert_eq!(get("core.fsmonitor"), Some("false"));
        assert_eq!(get("core.hooksPath"), Some("/no-hooks"));
        assert_eq!(get("filter.lfs.process"), Some(""));
        assert_eq!(get("filter.a.clean"), Some(""));
        assert_eq!(get("filter.A.clean"), Some(""));
        assert_eq!(get("diff.evil.textconv"), Some(""));
        assert_eq!(get("core.sshCommand"), Some("ssh"));
        assert_eq!(get("gpg.ssh.defaultKeyCommand"), Some(""));
        assert_eq!(get("uploadpack.packObjectsHook"), Some(""));
        assert_eq!(get("submodule.evil.update"), Some("none"));
        assert_eq!(get("credential.helper"), None, "the user's global helper stays");
        assert_eq!(get("user.name"), None);
    }

    #[test]
    fn parses_scoped_entries() {
        let raw = b"global\0user.name\nA\0local\0filter.x.clean\nsh -c y\0";
        assert_eq!(
            parse_scoped_list(raw),
            vec![
                e("global", "user.name", "A"),
                e("local", "filter.x.clean", "sh -c y")
            ]
        );
    }
}
