//! Hooks manager: the repository's hooks (`core.hooksPath` or `.git/hooks`), enabled or
//! disabled (renamed to `<name>.disabled`), samples left out, and whether the
//! `pre-commit` framework is configured.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    /// `pre-commit`, `commit-msg`…
    pub name: String,
    pub path: PathBuf,
    pub enabled: bool,
}

/// Hooks Git runs on its own (anything else in the folder is listed too).
pub const KNOWN_HOOKS: &[&str] = &[
    "applypatch-msg",
    "pre-applypatch",
    "post-applypatch",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "pre-rebase",
    "post-checkout",
    "post-merge",
    "pre-push",
    "post-rewrite",
    "reference-transaction",
];

/// Hooks in `dir`: `<name>` enabled, `<name>.disabled` disabled, `*.sample` ignored.
pub fn list_hooks(dir: &Path) -> Vec<Hook> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Hook> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            if file.ends_with(".sample") || file.starts_with('.') {
                return None;
            }
            let (name, enabled) = match file.strip_suffix(".disabled") {
                Some(n) => (n.to_owned(), false),
                None => (file.clone(), true),
            };
            Some(Hook {
                name,
                path: e.path(),
                enabled,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Enables or disables a hook by renaming it (nothing is deleted).
pub fn set_hook_enabled(hook: &Hook, enabled: bool) -> std::io::Result<PathBuf> {
    if hook.enabled == enabled {
        return Ok(hook.path.clone());
    }
    let dir = hook.path.parent().unwrap_or(Path::new("."));
    let to = if enabled {
        dir.join(&hook.name)
    } else {
        dir.join(format!("{}.disabled", hook.name))
    };
    if to.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} already exists", to.display()),
        ));
    }
    std::fs::rename(&hook.path, &to)?;
    Ok(to)
}

impl Repo {
    /// The folder Git runs hooks from: `core.hooksPath` (relative to the work tree) or
    /// `.git/hooks`.
    pub fn hooks_dir(&self, cancel: &CancelToken) -> Result<PathBuf, GitError> {
        let configured = self
            .out(self.read().args(["config", "--get", "core.hooksPath"]), cancel)
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if let Some(p) = configured {
            let p = PathBuf::from(p);
            return Ok(if p.is_absolute() { p } else { self.root.join(p) });
        }
        let p = self.out(self.read().args(["rev-parse", "--git-path", "hooks"]), cancel)?;
        let p = PathBuf::from(p.trim());
        Ok(if p.is_absolute() { p } else { self.root.join(p) })
    }

    pub fn hooks(&self, cancel: &CancelToken) -> Result<(PathBuf, Vec<Hook>), GitError> {
        let dir = self.hooks_dir(cancel)?;
        let hooks = list_hooks(&dir);
        Ok((dir, hooks))
    }

    /// `.pre-commit-config.yaml` at the root: the pre-commit framework is in use.
    pub fn uses_pre_commit(&self) -> bool {
        self.root.join(".pre-commit-config.yaml").is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_enable_and_disable() {
        let d = std::env::temp_dir().join(format!("gh-hooks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for f in ["pre-commit", "commit-msg.disabled", "pre-push.sample"] {
            std::fs::write(d.join(f), "#!/bin/sh\n").unwrap();
        }
        let h = list_hooks(&d);
        let names: Vec<(&str, bool)> = h.iter().map(|x| (x.name.as_str(), x.enabled)).collect();
        assert_eq!(names, vec![("commit-msg", false), ("pre-commit", true)]);
        let to = set_hook_enabled(&h[1], false).unwrap();
        assert!(to.ends_with("pre-commit.disabled") && to.exists());
        let h = list_hooks(&d);
        assert!(h.iter().all(|x| !x.enabled));
        set_hook_enabled(&h[0], true).unwrap();
        assert!(d.join("commit-msg").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
