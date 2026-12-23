//! Undoing journal entries and expiring old backups.
use super::*;

impl Journal {
    /// Undo an entry. Refuses when HEAD moved since the operation (newer work exists).
    pub fn undo(&mut self, id: u64, repo: &Repo, cancel: &CancelToken) -> Result<String, JournalError> {
        let e = self
            .entry(id)
            .cloned()
            .ok_or_else(|| JournalError::NotUndoable("unknown entry".into()))?;
        if !e.undoable() {
            return Err(JournalError::NotUndoable(format!(
                "{} cannot be undone",
                e.kind.label()
            )));
        }
        let current = Snapshot::capture(repo, &[], cancel)?;
        let after = e.after.clone().unwrap_or_default();
        let ref_moving = !matches!(
            e.kind,
            OpKind::Discard | OpKind::StashDrop | OpKind::BranchDelete | OpKind::BranchCreate
        );
        if ref_moving && (current.head_oid != after.head_oid || current.head_branch != after.head_branch) {
            return Err(JournalError::NotUndoable(
                "the repository changed after this operation; use the reflog to recover".into(),
            ));
        }
        let msg = match e.kind {
            OpKind::Commit | OpKind::Amend => match &e.before.head_oid {
                Some(target) => {
                    repo.reset(target, ResetMode::Soft, cancel)?;
                    format!("HEAD moved back to {}; the changes are staged", short(target))
                }
                None => {
                    repo.unborn_head(cancel)?;
                    "first commit removed; its files are staged".into()
                }
            },
            // A squash merge stages the changes and leaves HEAD alone.
            OpKind::Merge if e.after_tree.is_some() => {
                if repo.write_tree(cancel).ok() != e.after_tree {
                    return Err(JournalError::NotUndoable(
                        "the staged files changed after the squash merge".into(),
                    ));
                }
                repo.reset_merge(cancel)?;
                "the squashed changes were removed".into()
            }
            OpKind::Merge | OpKind::Rebase | OpKind::CherryPick | OpKind::Revert => {
                let target = e
                    .before
                    .head_oid
                    .clone()
                    .ok_or_else(|| JournalError::NotUndoable("no previous HEAD".into()))?;
                repo.reset_keep(&target, cancel)?;
                format!("HEAD restored to {}", short(&target))
            }
            OpKind::Reset => {
                let target = e
                    .before
                    .head_oid
                    .clone()
                    .ok_or_else(|| JournalError::NotUndoable("no previous HEAD".into()))?;
                let mode = e.reset_mode.as_deref();
                if let Some(backup) = &e.backup_ref {
                    match mode {
                        Some("soft") => repo.reset(&target, ResetMode::Soft, cancel)?,
                        Some("mixed") => repo.reset(&target, ResetMode::Mixed, cancel)?,
                        _ => {
                            // The hard reset left a clean tree: tracked changes are newer work.
                            let st = repo.status(cancel)?;
                            if st.staged() + st.unstaged() + st.conflicted() > 0 {
                                return Err(JournalError::NotUndoable(
                                    "there are newer uncommitted changes: commit or stash them first".into(),
                                ));
                            }
                            repo.reset(&target, ResetMode::Hard, cancel)?;
                            repo.stash_apply_ref(backup, cancel)?;
                        }
                    }
                } else if mode == Some("hard") && !repo.status(cancel)?.is_dirty() {
                    repo.reset(&target, ResetMode::Hard, cancel)?;
                } else {
                    repo.reset(&target, ResetMode::Soft, cancel)?;
                }
                format!("HEAD restored to {}", short(&target))
            }
            OpKind::Checkout => {
                match (&e.before.head_branch, &e.before.head_oid) {
                    (Some(b), _) => repo.checkout(b, cancel)?,
                    (None, Some(oid)) => repo.checkout_detached(oid, cancel)?,
                    _ => return Err(JournalError::NotUndoable("unknown previous HEAD".into())),
                }
                "previous checkout restored".into()
            }
            OpKind::BranchDelete => {
                let mut restored = Vec::new();
                for (name, oid) in &e.before.refs {
                    if let Some(oid) = oid {
                        repo.update_ref(name, oid, cancel)?;
                        restored.push(name.trim_start_matches("refs/heads/").to_owned());
                    }
                }
                format!("restored branch {}", restored.join(", "))
            }
            OpKind::BranchCreate => {
                let refs: Vec<(String, Option<String>)> =
                    e.after.iter().flat_map(|a| a.refs.clone()).collect();
                for (name, after_oid) in &refs {
                    if repo.read_ref(name, cancel)? != *after_oid {
                        return Err(JournalError::NotUndoable(
                            "branch has moved since creation; use the reflog to recover".into(),
                        ));
                    }
                }
                for (name, _) in &refs {
                    if current.head_branch.as_deref() == Some(name.trim_start_matches("refs/heads/")) {
                        match (&e.before.head_branch, &e.before.head_oid) {
                            (Some(b), _) => repo.checkout(b, cancel)?,
                            (None, Some(oid)) => repo.checkout_detached(oid, cancel)?,
                            _ => {
                                return Err(JournalError::NotUndoable(
                                    "cannot delete checked-out branch without previous HEAD".into(),
                                ));
                            }
                        }
                    }
                    repo.delete_ref(name, cancel)?;
                }
                "branch removed".into()
            }
            OpKind::Discard => {
                let now = file_states(repo, &e.files, cancel)?;
                let newer = e
                    .files
                    .iter()
                    .zip(&now)
                    .find(|(f, now)| f.after_known && **now != f.after_blob && **now != f.blob);
                if let Some((f, _)) = newer {
                    return Err(JournalError::NotUndoable(format!(
                        "{} was edited after the discard; commit, stash or copy that work first",
                        f.path
                    )));
                }
                for f in &e.files {
                    let full = git_core::safe_repo_path(&repo.root, &f.path)?;
                    match &f.blob {
                        Some(blob) => {
                            let bytes = repo.cat_file_blob(blob, cancel)?;
                            if let Some(dir) = full.parent() {
                                std::fs::create_dir_all(dir)?;
                            }
                            std::fs::write(&full, bytes)?;
                            set_executable(&full, f.executable);
                        }
                        None => {
                            let _ = std::fs::remove_file(&full);
                            if let Some(target) = &f.link {
                                make_symlink(target, &full)?;
                            }
                        }
                    }
                }
                format!("restored {} file(s)", e.files.len())
            }
            OpKind::StashDrop => {
                let (oid, message) = e
                    .stash
                    .clone()
                    .ok_or_else(|| JournalError::NotUndoable("stash id not recorded".into()))?;
                repo.stash_store(&oid, &message, cancel)?;
                "stash restored".into()
            }
            _ => unreachable!("checked by undoable()"),
        };
        if let Some(entry) = self.entry_mut(id) {
            entry.undone = true;
        }
        self.save()?;
        Ok(msg)
    }

    /// Delete backup refs older than `max_age_secs`.
    pub fn expire_backups(
        repo: &Repo,
        max_age_secs: u64,
        cancel: &CancelToken,
    ) -> Result<usize, JournalError> {
        let mut n = 0;
        let limit = now().saturating_sub(max_age_secs);
        for (name, _) in repo.list_refs(BACKUP_PREFIX.trim_end_matches('/'), cancel)? {
            let ts: u64 = name
                .trim_start_matches(BACKUP_PREFIX)
                .split('-')
                .next()
                .and_then(|t| t.parse().ok())
                .unwrap_or(0);
            if ts < limit {
                repo.delete_ref(&name, cancel)?;
                n += 1;
            }
        }
        Ok(n)
    }
}
