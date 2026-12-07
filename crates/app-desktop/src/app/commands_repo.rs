//! Repository-level command handling (Git operations, terminal, graph, inspector).
use super::*;

impl App {
    /// Repository-level commands (Git operations, terminal, graph, inspector).
    pub fn handle_repo(&mut self, ctx: &egui::Context, cmd: Cmd) {
        match cmd {
            Cmd::Git(id, op) => self.request_op(id, op),
            Cmd::GitConfirmed(id, op) => self.run_op(id, op),
            Cmd::UndoLast(id) => {
                let Some(path) = self.path_of(id) else { return };
                let last = self
                    .engine
                    .journal
                    .lock()
                    .last_undoable(&path)
                    .map(|e| (e.id, e.label.clone()));
                match last {
                    Some((eid, label)) => {
                        self.confirm = Some(PendingConfirm {
                            repo: id,
                            op: GitOp::Undo(eid),
                            title: t("confirm.undo_title").to_owned(),
                            message: tf("confirm.undo_message", &[&label]),
                        })
                    }
                    None => {
                        self.toasts.info(t("toast.nothing_to_undo"));
                    }
                }
            }
            Cmd::RunInTerminal(id, command) => {
                let trusted = self.store.project(id).is_some_and(|p| p.overrides.trusted);
                let is_safe_dir_fix = command.starts_with("git config --global --add safe.directory ");
                if !trusted && !is_safe_dir_fix {
                    self.toasts.error(t("hooks.untrusted"));
                    return;
                }
                self.store.data.session.bottom_panel_open = true;
                self.bottom_tab = BottomTab::Terminal;
                if let Some(path) = self.path_of(id) {
                    let shell = self.store.data.settings.shell.clone();
                    let scroll = self.store.data.settings.scrollback_lines;
                    if let Err(e) = self
                        .console
                        .run_command(id, &path, shell.as_deref(), scroll, &command)
                    {
                        self.toast_err(e);
                    }
                }
            }
            Cmd::NewTerminal(id) | Cmd::SplitTerminal(id) | Cmd::RestartTerminal(id) => {
                let Some(path) = self.path_of(id) else { return };
                let shell = self.store.data.settings.shell.clone();
                let scroll = self.store.data.settings.scrollback_lines;
                let r = match cmd {
                    Cmd::NewTerminal(_) => self.console.new_terminal(id, &path, shell.as_deref(), scroll),
                    Cmd::SplitTerminal(_) => self.console.split(id, &path, shell.as_deref(), scroll),
                    _ => self.console.restart(id, &path, shell.as_deref(), scroll),
                };
                if let Err(e) = r {
                    self.toast_err(e);
                }
            }
            Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomReset => {
                let z = match cmd {
                    Cmd::ZoomIn => (ctx.zoom_factor() + 0.1).min(3.0),
                    Cmd::ZoomOut => (ctx.zoom_factor() - 0.1).max(0.5),
                    _ => 1.0,
                };
                ctx.set_zoom_factor(z);
                self.store.data.settings.ui_scale = z;
                self.store.mark_dirty();
            }
            Cmd::SetTheme(id) => {
                self.theme.set_follow_system(ctx, false);
                self.theme.set_requested(ctx, id);
                self.store.data.settings.theme = id.as_setting().to_owned();
                self.store.data.settings.follow_system_theme = false;
                self.store.mark_dirty();
            }
            Cmd::SetLanguage(l) => {
                crate::i18n::set_language(&l);
                self.store.data.settings.language = l;
                self.store.mark_dirty();
            }
            Cmd::ToggleHighContrast => {
                self.high_contrast = !self.high_contrast;
                // High contrast overwrites the theme's visuals every frame; turning it off
                // must restore them.
                if !self.high_contrast {
                    self.theme.apply(ctx);
                }
            }
            Cmd::ExportDiagnostics => self.picker.request(ctx, PickFor::ExportDiagnostics),
            Cmd::ExportSettings => self.picker.request(ctx, PickFor::ExportSettings),
            Cmd::ImportSettings => self.picker.request(ctx, PickFor::ImportSettings),
            Cmd::CheckUpdates => self.engine.check_update(env!("CARGO_PKG_VERSION")),
            Cmd::JumpToHead => {
                if let Some(id) = self.active()
                    && id != DASHBOARD
                {
                    let v = self.view(id);
                    if let Some(row) = v.head_row() {
                        v.scroll_to_row = Some(row);
                        v.selected = v.rows.get(row).map(|r| r.id.clone());
                    }
                }
            }
            Cmd::FocusSearch => self.search_focus = true,
            Cmd::GlobalSearch(q) => {
                let repos = self.all_repo_paths();
                self.global_search.running = self.engine.global_search(q, repos);
            }
            Cmd::LoadActivity(days) => {
                let since = crate::app::now_secs() - days * 86_400;
                let repos = self.all_repo_paths();
                self.timeline.days = days;
                self.timeline.running = self.engine.activity(since, repos);
            }
            Cmd::SelectCommit(id, oid) => self.select_commit(id, oid),
            Cmd::SetCompare(id, base) => {
                let v = self.view(id);
                v.compare = base;
                if let Some(sel) = v.selected.clone().filter(|s| v.compare.as_ref() != Some(s)) {
                    self.select_commit(id, sel);
                }
            }
            Cmd::Analytics(id, force) => self.request_analytics(id, force),
            Cmd::LoadMore(id) => self.load_more(id),
            Cmd::ReloadGraph(id) => {
                let prefs = self.view(id).prefs.clone();
                self.store.data.session.set_graph_prefs(id, prefs);
                self.store.mark_dirty();
                self.reload_graph(id);
            }
            Cmd::Preview(id, what) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.preview(id, &path, what);
                }
            }
            Cmd::BranchPrompt(id, start) => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::NewBranch(id, start),
                    value: String::new(),
                    second: String::new(),
                    error: None,
                })
            }
            Cmd::TagPrompt(id, rev) => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::NewTag(id, rev),
                    value: String::new(),
                    second: String::new(),
                    error: None,
                })
            }
            Cmd::RenameBranchPrompt(id, old) => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::RenameBranch(id, old.clone()),
                    value: old,
                    second: String::new(),
                    error: None,
                })
            }
            Cmd::RemotePrompt(id) => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::AddRemote(id),
                    value: "origin".into(),
                    second: String::new(),
                    error: None,
                })
            }
            Cmd::WorktreePrompt(id, branch) => {
                let base = self
                    .path_of(id)
                    .and_then(|p| p.parent().map(Path::to_path_buf))
                    .unwrap_or_default();
                let name = self.store.project(id).map(|p| p.name.clone()).unwrap_or_default();
                let suffix = branch
                    .clone()
                    .unwrap_or_else(|| "worktree".into())
                    .replace('/', "-");
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::Worktree(id, branch),
                    value: base.join(format!("{name}-{suffix}")).display().to_string(),
                    second: String::new(),
                    error: None,
                })
            }
            Cmd::OpenWorktree(p) => self.add_path(&p),
            Cmd::OpenSubmodule(id, sub) => {
                if let Some(path) = self.path_of(id) {
                    self.add_path(&path.join(sub));
                }
            }
            Cmd::StartRebasePlan(id, base) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.load_rebase_plan(id, &path, base);
                    let v = self.view(id);
                    v.tab = InspectorTab::Tools;
                    v.tools_sub = crate::state::ToolsSubTab::RebaseBisect;
                    v.tab_chosen = true;
                }
            }
            Cmd::LoadConflict(id, file) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.load_conflict(id, &path, file);
                }
            }
            Cmd::LoadDiff(id, key) => self.load_diff(id, key),
            Cmd::GoToCommit(id, oid) => {
                let v = self.view(id);
                v.scroll_to_row = v.row_of(&oid);
                self.select_commit(id, oid);
            }
            Cmd::ShowFile(id, key, file) => {
                let v = self.view(id);
                v.tab = InspectorTab::Changes;
                v.tab_chosen = true;
                v.selected = Some(WORKTREE_ROW.into());
                v.selected_file = Some((key.clone(), file));
                self.load_diff(id, key);
            }
            Cmd::LoadImages(id, key, file) => {
                if let Some(path) = self.path_of(id) {
                    self.view(id).images_loading.insert((key.clone(), file.clone()));
                    self.engine.load_images(id, &path, key, file);
                }
            }
            Cmd::LoadBlame(id, f) => {
                if let Some(path) = self.path_of(id) {
                    let v = self.view(id);
                    v.tab = InspectorTab::File;
                    v.tab_chosen = true;
                    self.engine.load_blame(id, &path, f);
                }
            }
            Cmd::LoadHistory(id, f) => {
                if let Some(path) = self.path_of(id) {
                    let v = self.view(id);
                    v.tab = InspectorTab::File;
                    v.tab_chosen = true;
                    self.engine.load_history(id, &path, f);
                }
            }
            Cmd::DismissBanner(i) if i < self.banners.len() => {
                self.banners.remove(i);
            }
            _ => {}
        }
    }
}
