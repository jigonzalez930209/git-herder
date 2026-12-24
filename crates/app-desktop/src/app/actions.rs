//! Actions shared by several commands: adding repositories, diffs, selection, running operations.
use super::*;

impl App {
    pub(crate) fn add_path(&mut self, p: &Path) {
        if let Some(existing) = self.store.find_by_path(p).map(|x| x.id) {
            self.activate(existing);
            return;
        }
        match self.store.add_project(p) {
            Ok(id) => {
                self.watcher.watch(id, p);
                self.activate(id);
                self.toasts.success(tf("toast.added", &[&p.display()]));
            }
            Err(repo_store::StoreError::NotARepository(_)) => {
                // Maybe a subdirectory of a repository: resolve its top level.
                self.engine.discover(0, p.to_path_buf());
            }
            Err(e) => self.toast_err(e.to_string()),
        }
    }

    pub(crate) fn load_diff(&mut self, id: ProjectId, key: DiffKey) {
        let Some(path) = self.path_of(id) else { return };
        let ws = self.view(id).ignore_ws;
        let generation = {
            let v = self.view(id);
            v.diff_generation = v.diff_generation.wrapping_add(1);
            v.line_sel.clear();
            v.images.clear();
            v.diff_generation
        };
        let submitted = self.engine.load_diff(id, &path, generation, key, ws);
        self.view(id).diff_loading = submitted;
    }

    pub(crate) fn select_commit(&mut self, id: ProjectId, oid: String) {
        let Some(path) = self.path_of(id) else { return };
        let (cmp, generation) = {
            let v = self.view(id);
            v.selected = Some(oid.clone());
            if oid == WORKTREE_ROW {
                v.tab = InspectorTab::Changes;
                v.tab_chosen = true;
                return;
            }
            v.tab = InspectorTab::Commit;
            v.tab_chosen = true;
            v.diff_generation = v.diff_generation.wrapping_add(1);
            (v.compare.clone(), v.diff_generation)
        };
        if let Some(cmp) = cmp {
            let submitted = self.engine.load_diff(
                id,
                &path,
                generation,
                DiffKey::Compare(cmp, Some(oid.clone())),
                false,
            );
            self.view(id).diff_loading = submitted;
        } else {
            self.engine.load_details(id, &path, oid.clone());
            self.engine.semantic_commit(id, &path, oid.clone());
            let submitted = self
                .engine
                .load_diff(id, &path, generation, DiffKey::Commit(oid), false);
            self.view(id).diff_loading = submitted;
        }
    }

    /// Ask for confirmation for destructive ops and pushes to protected branches.
    pub(crate) fn request_op(&mut self, id: ProjectId, op: GitOp) {
        if let Some(why) = self.policy_refusal(id, &op) {
            self.toasts.error(why);
            return;
        }
        // Risky operations show their exact result first (simulated in a sandbox).
        let risky = matches!(
            op,
            GitOp::Merge { .. }
                | GitOp::Rebase { .. }
                | GitOp::RebaseInteractive { .. }
                | GitOp::CherryPick(_)
                | GitOp::Revert(_)
                | GitOp::Reset { .. }
        );
        if risky && self.store.data.settings.preview_risky && self.preview_bypass.take() != Some(id) {
            self.preview(id, op);
            return;
        }
        let protected_push = match &op {
            GitOp::Push { branch, .. } => {
                let b = branch.clone().or_else(|| {
                    self.views
                        .get(&id)
                        .and_then(|v| v.status.as_ref())
                        .and_then(|s| s.branch.clone())
                });
                b.is_some_and(|b| self.store.data.settings.is_protected(&b))
            }
            _ => false,
        };
        if op.is_destructive() || protected_push || matches!(op, GitOp::FetchAllBranches) {
            let (title, message) = ui::dialogs::confirm_text(&op, protected_push);
            self.confirm = Some(PendingConfirm {
                repo: id,
                op,
                title,
                message,
            });
        } else {
            self.run_op(id, op);
        }
    }

    /// Simulates `op` and shows its result (see `ops::sandbox`).
    pub(crate) fn preview(&mut self, id: ProjectId, op: GitOp) {
        let Some(path) = self.path_of(id) else { return };
        let upstream = self
            .views
            .get(&id)
            .and_then(|v| v.status.as_ref())
            .and_then(|s| s.upstream.clone());
        self.engine.simulate(id, &path, op, upstream);
    }

    pub(crate) fn run_op(&mut self, id: ProjectId, op: GitOp) {
        if self.engine.git.is_none() {
            self.toasts.error(crate::i18n::t("error.needs_git").to_owned());
            return;
        }
        let Some(path) = self.path_of(id) else { return };
        self.view(id).switching = match &op {
            GitOp::Checkout {
                target,
                auto_stash: false,
            } => Some(target.clone()),
            _ => None,
        };
        if matches!(op, GitOp::Commit { .. }) {
            let cb = &mut self.view(id).commit_box;
            if cb.sent.is_none() {
                cb.sent = Some(cb.message.clone());
            }
        }
        // Commits and pushes are scanned for secrets first (unless the user continued).
        let scanned = matches!(op, GitOp::Commit { .. } | GitOp::Push { .. });
        if scanned && self.store.data.settings.secret_scan && self.scan_bypass.take() != Some(id) {
            let upstream = self
                .views
                .get(&id)
                .and_then(|v| v.status.as_ref())
                .and_then(|s| s.upstream.clone());
            self.engine.preflight(id, &path, op, upstream);
            return;
        }
        if matches!(op, GitOp::Commit { .. }) {
            self.view(id).commit_box.warnings.clear();
        }
        if self.engine.run(id, &path, op).is_some() {
            self.view(id).running_ops += 1;
        }
    }

    pub(crate) fn apply_high_contrast(&mut self, ctx: &egui::Context) {
        let on = self.store.data.settings.high_contrast;
        // High contrast overwrites the theme's visuals every frame; turning it off must
        // restore them.
        if self.high_contrast && !on {
            self.theme.apply(ctx);
        }
        self.high_contrast = on;
    }

    pub fn apply_settings(&mut self, ctx: &egui::Context, s: Settings) {
        crate::i18n::set_language(&s.language);
        self.theme.set_follow_system(ctx, s.follow_system_theme);
        self.theme.set_requested(ctx, ThemeId::from_setting(&s.theme));
        self.theme.set_reduced_motion(ctx, s.reduced_motion);
        ctx.set_zoom_factor(s.ui_scale.clamp(0.5, 3.0));
        self.watcher.debounce = Duration::from_millis(s.watcher_debounce_ms);
        self.engine.analytics_max_commits = s.analytics_max_commits;
        self.store.data.settings = s;
        self.keymap = keymap_for(&self.store.data.settings.keybindings);
        self.apply_high_contrast(ctx);
        self.engine
            .set_time_limit(self.store.data.settings.command_timeout_secs);
        self.store.mark_dirty();
    }
}
