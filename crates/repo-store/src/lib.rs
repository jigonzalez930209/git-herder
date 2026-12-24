//! `repo-store`: everything Git Herder remembers.
//!
//! * [`Store`]: projects, groups, colors, favorites, settings and session in one JSON
//!   document with **versioned migrations** ([`migrate`]), atomic writes and a last-good
//!   backup used to recover from corruption.
//! * [`AnalyticsCache`]: SQLite cache keyed by `(repo_id, kind, head_oid)`.

mod cache;
mod migrate;
mod model;

pub use cache::AnalyticsCache;
pub use migrate::{CURRENT_VERSION, migrate};
pub use model::*;

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("cache: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("{0} is already in the workspace")]
    Duplicate(PathBuf),
    #[error("{0} does not exist")]
    NotFound(PathBuf),
    #[error("{0} is not a Git repository")]
    NotARepository(PathBuf),
    #[error("unknown id {0}")]
    UnknownId(u64),
    #[error("schema version {0} is newer than this build supports ({CURRENT_VERSION})")]
    TooNew(u32),
}

/// Directory for config, cache, logs and crash reports.
pub fn config_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("GIT_HERDER_CONFIG_DIR") {
        return PathBuf::from(p);
    }
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("git-herder")
}

/// How a load went (surfaced as a banner in the UI).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    Fresh,
    Loaded,
    Migrated {
        from: u32,
    },
    /// The file was corrupted; it was moved to `corrupt_copy` and the backup (or defaults) used.
    Recovered {
        corrupt_copy: PathBuf,
        from_backup: bool,
    },
}

/// The persistent workspace document.
#[derive(Debug)]
pub struct Store {
    path: PathBuf,
    pub data: StoreData,
    dirty: bool,
}

impl Store {
    pub fn default_path() -> PathBuf {
        config_dir().join("workspace.json")
    }

    pub fn in_memory() -> Self {
        Self {
            path: PathBuf::new(),
            data: StoreData::default(),
            dirty: false,
        }
    }

    /// Open (or create) the store at `path`, migrating and recovering as needed.
    pub fn open(path: &Path) -> Result<(Self, LoadOutcome), StoreError> {
        let backup = path.with_extension("json.bak");
        let (data, outcome) = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (StoreData::default(), LoadOutcome::Fresh),
            Err(e) => return Err(e.into()),
            Ok(text) => match parse(&text) {
                Ok((d, from)) if from == CURRENT_VERSION => (d, LoadOutcome::Loaded),
                Ok((d, from)) => (d, LoadOutcome::Migrated { from }),
                Err(StoreError::TooNew(v)) => return Err(StoreError::TooNew(v)),
                Err(_) => {
                    let corrupt = path.with_extension(format!("corrupt-{}", std::process::id()));
                    std::fs::rename(path, &corrupt)?;
                    let from_backup = std::fs::read_to_string(&backup).ok().and_then(|t| parse(&t).ok());
                    let ok = from_backup.is_some();
                    (
                        from_backup.map(|x| x.0).unwrap_or_default(),
                        LoadOutcome::Recovered {
                            corrupt_copy: corrupt,
                            from_backup: ok,
                        },
                    )
                }
            },
        };
        let mut s = Self {
            path: path.to_path_buf(),
            data,
            dirty: outcome != LoadOutcome::Loaded,
        };
        s.data.normalize();
        if s.dirty {
            s.save()?;
        }
        Ok((s, outcome))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Atomic write (temp file + rename); the previous good file becomes the backup.
    pub fn save(&mut self) -> Result<(), StoreError> {
        if self.path.as_os_str().is_empty() {
            self.dirty = false;
            return Ok(());
        }
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
            }
        }
        let json = serde_json::to_vec_pretty(&self.data)?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        if self.path.exists() {
            let bak = self.path.with_extension("json.bak");
            let _ = std::fs::copy(&self.path, &bak);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&bak, std::fs::Permissions::from_mode(0o600));
            }
        }
        std::fs::rename(tmp, &self.path)?;
        self.dirty = false;
        Ok(())
    }

    pub fn save_if_dirty(&mut self) -> Result<(), StoreError> {
        if self.dirty { self.save() } else { Ok(()) }
    }

    // ------------------------------------------------------------- projects

    /// Register a repository. `kind` is detected by the caller (git-core) or with
    /// [`detect_kind`].
    pub fn add_project(&mut self, path: &Path) -> Result<ProjectId, StoreError> {
        if !path.exists() {
            return Err(StoreError::NotFound(path.to_path_buf()));
        }
        let canonical = canonical(path);
        let kind = detect_kind(&canonical).ok_or_else(|| StoreError::NotARepository(canonical.clone()))?;
        if self
            .data
            .projects
            .iter()
            .any(|p| canonical_eq(&p.path, &canonical))
        {
            return Err(StoreError::Duplicate(canonical));
        }
        let id = self.data.next_id();
        let name = canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| canonical.display().to_string());
        let color = self.data.next_color();
        let order = self.data.projects.len() as u32;
        self.data.projects.push(Project {
            id,
            path: canonical,
            name,
            color,
            group: None,
            favorite: false,
            order,
            kind,
            overrides: RepoOverrides::default(),
            last_opened: None,
        });
        self.dirty = true;
        Ok(id)
    }

    pub fn remove_project(&mut self, id: ProjectId) -> Result<Project, StoreError> {
        let pos = self
            .data
            .projects
            .iter()
            .position(|p| p.id == id)
            .ok_or(StoreError::UnknownId(id))?;
        let p = self.data.projects.remove(pos);
        self.data.session.open_tabs.retain(|t| *t != id);
        if self.data.session.active_tab == Some(id) {
            self.data.session.active_tab = self.data.session.open_tabs.first().copied();
        }
        self.data.renumber();
        self.dirty = true;
        Ok(p)
    }

    pub fn project(&self, id: ProjectId) -> Option<&Project> {
        self.data.projects.iter().find(|p| p.id == id)
    }

    pub fn project_mut(&mut self, id: ProjectId) -> Option<&mut Project> {
        self.dirty = true;
        self.data.projects.iter_mut().find(|p| p.id == id)
    }

    pub fn find_by_path(&self, path: &Path) -> Option<&Project> {
        let c = canonical(path);
        self.data.projects.iter().find(|p| canonical_eq(&p.path, &c))
    }

    /// Move a project to position `to` (within the global order).
    /// Place `id` right before `target` in the sidebar order.
    pub fn move_before(&mut self, id: ProjectId, target: ProjectId) -> Result<(), StoreError> {
        let rest: Vec<ProjectId> = self.data.sorted_ids().into_iter().filter(|x| *x != id).collect();
        let to = rest
            .iter()
            .position(|x| *x == target)
            .ok_or(StoreError::UnknownId(target))?;
        self.reorder(id, to)
    }

    pub fn reorder(&mut self, id: ProjectId, to: usize) -> Result<(), StoreError> {
        let mut sorted = self.data.sorted_ids();
        let from = sorted
            .iter()
            .position(|x| *x == id)
            .ok_or(StoreError::UnknownId(id))?;
        let item = sorted.remove(from);
        sorted.insert(to.min(sorted.len()), item);
        for (i, pid) in sorted.iter().enumerate() {
            if let Some(p) = self.data.projects.iter_mut().find(|p| p.id == *pid) {
                p.order = i as u32;
            }
        }
        self.dirty = true;
        Ok(())
    }

    pub fn set_color(&mut self, id: ProjectId, color: [u8; 3]) -> Result<(), StoreError> {
        self.project_mut(id).ok_or(StoreError::UnknownId(id))?.color = color;
        Ok(())
    }

    pub fn toggle_favorite(&mut self, id: ProjectId) -> Result<bool, StoreError> {
        let p = self.project_mut(id).ok_or(StoreError::UnknownId(id))?;
        p.favorite = !p.favorite;
        Ok(p.favorite)
    }

    /// Point a missing project at its new location.
    pub fn relocate(&mut self, id: ProjectId, new_path: &Path) -> Result<(), StoreError> {
        let c = canonical(new_path);
        let kind = detect_kind(&c).ok_or_else(|| StoreError::NotARepository(c.clone()))?;
        if self
            .data
            .projects
            .iter()
            .any(|p| p.id != id && canonical_eq(&p.path, &c))
        {
            return Err(StoreError::Duplicate(c));
        }
        let p = self.project_mut(id).ok_or(StoreError::UnknownId(id))?;
        p.path = c;
        p.kind = kind;
        p.overrides.trusted = false;
        p.overrides.ai_consent = false;
        Ok(())
    }

    /// Projects whose directory no longer exists or is no longer a repository.
    pub fn missing(&self) -> Vec<ProjectId> {
        self.data
            .projects
            .iter()
            .filter(|p| detect_kind(&p.path).is_none())
            .map(|p| p.id)
            .collect()
    }

    // ------------------------------------------------------------- groups

    pub fn create_group(&mut self, name: &str) -> GroupId {
        let id = self.data.next_id();
        let order = self.data.groups.len() as u32;
        self.data.groups.push(Group {
            id,
            name: name.trim().to_owned(),
            collapsed: false,
            order,
        });
        self.dirty = true;
        id
    }

    pub fn rename_group(&mut self, id: GroupId, name: &str) -> Result<(), StoreError> {
        let g = self
            .data
            .groups
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or(StoreError::UnknownId(id))?;
        g.name = name.trim().to_owned();
        self.dirty = true;
        Ok(())
    }

    /// Delete a group; its projects become ungrouped (never deleted).
    pub fn delete_group(&mut self, id: GroupId) -> Result<(), StoreError> {
        let pos = self
            .data
            .groups
            .iter()
            .position(|g| g.id == id)
            .ok_or(StoreError::UnknownId(id))?;
        self.data.groups.remove(pos);
        for p in self.data.projects.iter_mut().filter(|p| p.group == Some(id)) {
            p.group = None;
        }
        for (i, g) in self.data.groups.iter_mut().enumerate() {
            g.order = i as u32;
        }
        self.dirty = true;
        Ok(())
    }

    pub fn toggle_group_collapsed(&mut self, id: GroupId) {
        if let Some(g) = self.data.groups.iter_mut().find(|g| g.id == id) {
            g.collapsed = !g.collapsed;
            self.dirty = true;
        }
    }

    /// Move a project into a group (drag & drop); `None` = ungrouped.
    pub fn move_to_group(&mut self, id: ProjectId, group: Option<GroupId>) -> Result<(), StoreError> {
        if let Some(g) = group
            && !self.data.groups.iter().any(|x| x.id == g)
        {
            return Err(StoreError::UnknownId(g));
        }
        self.project_mut(id).ok_or(StoreError::UnknownId(id))?.group = group;
        Ok(())
    }
}

fn parse(text: &str) -> Result<(StoreData, u32), StoreError> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    let (value, from) = migrate(value)?;
    Ok((serde_json::from_value(value)?, from))
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p)
        .map(strip_verbatim)
        .unwrap_or_else(|_| p.to_path_buf())
}

fn strip_verbatim(p: PathBuf) -> PathBuf {
    // Windows `\\?\C:\x` -> `C:\x` (shorter, matches what users type).
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

fn canonical_eq(a: &Path, b: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        // Case-insensitive file systems by default.
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/// Classify a directory without running Git.
pub fn detect_kind(path: &Path) -> Option<ProjectKind> {
    let dotgit = path.join(".git");
    if dotgit.is_dir() {
        return Some(ProjectKind::Normal);
    }
    if dotgit.is_file() {
        let text = std::fs::read_to_string(&dotgit).ok()?;
        let gitdir = text.strip_prefix("gitdir:")?.trim();
        return Some(
            if gitdir.contains("/worktrees/") || gitdir.contains("\\worktrees\\") {
                ProjectKind::Worktree
            } else {
                ProjectKind::Submodule
            },
        );
    }
    (path.join("HEAD").is_file() && path.join("objects").is_dir() && path.join("refs").is_dir())
        .then_some(ProjectKind::Bare)
}

#[cfg(test)]
mod tests;
