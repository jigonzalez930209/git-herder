//! What happens in the app when a Git operation finishes.
use super::*;

impl App {
    pub(crate) fn op_done(
        &mut self,
        task_id: git_scheduler::TaskId,
        id: ProjectId,
        o: crate::ops::OpOutcome,
    ) {
        // Automatic fetches stay silent; failures go to the log and the status bar.
        let quiet = o.label.starts_with("Fetch") && self.quiet_fetch.remove(&task_id);
        // Bulk actions report per repository in their own table, not in toasts.
        let in_bulk = self.bulk_record(task_id, id, &o);
        if o.ok {
            self.plugin_after_op(id, &o.label);
        }
        // New remote state: look for conflicts again (open tabs only).
        if o.ok && o.label.starts_with("Fetch") && self.store.data.session.open_tabs.contains(&id) {
            self.load_radar(id);
        }
        if o.ok && o.label.starts_with("Note") {
            self.reload_details(id);
        }
        let shown = crate::ops::label_text(&o.label);
        let v = self.view(id);
        let commit = o.label.starts_with("Commit") || o.label.starts_with("Amend");
        if commit && !o.ok {
            v.commit_box.sent = None;
        }
        if quiet {
            if !o.ok {
                tracing::warn!(
                    "automatic fetch failed: {}",
                    o.message.lines().next().unwrap_or("")
                );
            }
        } else if o.ok {
            if !in_bulk {
                v.running_ops = v.running_ops.saturating_sub(1);
            }
            v.last_failure = None;
            if commit {
                let sent = v.commit_box.sent.take();
                let newer = sent.is_some_and(|s| s != v.commit_box.message);
                let message = std::mem::take(&mut v.commit_box.message);
                v.commit_box = Default::default();
                if newer {
                    v.commit_box.message = message;
                    v.commit_box.prefilled_template = true;
                }
            }
            if o.label.starts_with("Interactive rebase") {
                v.rebase_plan = None;
            }
            if o.label.starts_with("Resolve") || o.label.starts_with("Accept") {
                v.conflict = None;
            }
            let msg = if o.message.trim().is_empty() {
                shown.clone()
            } else {
                format!("{}: {}", shown, o.message.lines().next().unwrap_or(""))
            };
            if !in_bulk {
                if o.label.starts_with("Fetch") || o.label.starts_with("Pull") || o.label.starts_with("Push")
                {
                    self.os_notify("Git Herder", &msg);
                }
                self.toasts.success(msg);
            }
        } else {
            if !in_bulk {
                v.running_ops = v.running_ops.saturating_sub(1);
            }
            v.last_failure = Some(o.clone());
            let blocked = v
                .switching
                .take()
                .filter(|_| o.kind == Some(FailureKind::LocalChangesWouldBeOverwritten));
            if let Some(target) = blocked.filter(|_| !in_bulk) {
                self.confirm = Some(PendingConfirm {
                    repo: id,
                    title: t("switch.title").to_owned(),
                    message: tf("switch.body", &[&target]),
                    op: GitOp::Checkout {
                        target,
                        auto_stash: true,
                    },
                });
                self.refresh(id, Priority::P1, true);
                return;
            }
            if !in_bulk {
                self.os_notify(&shown, o.message.lines().next().unwrap_or(""));
            }
            let text = match o.kind {
                Some(FailureKind::AuthRequired) => tf("error.auth", &[&shown]),
                Some(FailureKind::IndexLocked) => tf("error.locked", &[&shown]),
                Some(FailureKind::DubiousOwnership) => tf("error.dubious", &[&shown]),
                Some(FailureKind::NonFastForward) => tf("error.nonff", &[&shown]),
                Some(FailureKind::StaleLease) => tf("error.lease", &[&shown]),
                Some(FailureKind::Conflict) => tf("error.conflict", &[&shown]),
                Some(FailureKind::HookFailed) => tf("error.hook", &[&shown]),
                _ => format!("{}: {}", shown, o.message.lines().next().unwrap_or("")),
            };
            if !in_bulk {
                self.toasts.error(text);
            }
        }
        // Mutations change status, refs and history.
        self.refresh(id, Priority::P1, true);
        if self.views.get(&id).is_some_and(|v| !v.commits.is_empty()) {
            self.reload_graph(id);
        }
        if let Some(DiffKey::Unstaged(_) | DiffKey::Staged(_) | DiffKey::Untracked(_)) = self
            .views
            .get(&id)
            .and_then(|v| v.diff.as_ref())
            .map(|d| d.0.clone())
            && let Some((key, _)) = self.views.get(&id).and_then(|v| v.selected_file.clone())
        {
            self.load_diff(id, key);
        }
    }
}
