//! Application-level command handling (window, workspace, tabs, groups).
use super::*;

impl App {
    // ------------------------------------------------------------------ commands

    pub fn handle(&mut self, ctx: &egui::Context, cmd: Cmd) {
        // Read-only mode: palette, shortcuts, menus and buttons all end here.
        if self.engine.git.is_none() && cmd.needs_git() {
            self.toasts.error(t("error.needs_git").to_owned());
            return;
        }
        match cmd {
            Cmd::Quit => crisol::apply_window_action(ctx, crisol::WindowAction::Close),
            Cmd::ToggleSidebar => {
                let s = &mut self.store.data.session;
                s.sidebar_visible = !s.sidebar_visible;
                self.store.mark_dirty();
            }
            Cmd::ToggleConsole => {
                let s = &mut self.store.data.session;
                s.bottom_panel_open = !s.bottom_panel_open;
                self.store.mark_dirty();
            }
            Cmd::OpenPalette => {
                self.quick_open = false;
                self.palette.open();
                self.palette.query = ">".into();
            }
            Cmd::QuickOpen => {
                self.quick_open = true;
                self.palette.open();
            }
            Cmd::OpenSettings => {
                self.settings_draft = self.store.data.settings.clone();
                self.settings_open = true;
            }
            Cmd::OpenSettingsTab(tab) => {
                self.settings_draft = self.store.data.settings.clone();
                self.settings_open = true;
                self.settings_tab = Some(tab);
            }
            Cmd::OpenBottomTab(tab) => {
                self.bottom_tab = tab;
                self.store.data.session.bottom_panel_open = true;
                self.store.mark_dirty();
            }
            Cmd::ShowShortcuts => {
                self.settings_draft = self.store.data.settings.clone();
                self.settings_open = true;
                self.settings_tab = Some(6);
            }
            Cmd::About => self.about_open = true,
            Cmd::AddRepository => {
                self.picker.request(ctx, PickFor::AddRepository);
            }
            Cmd::AddPath(p) => self.add_path(&p),
            Cmd::ScanFolder => {
                self.picker.request(ctx, PickFor::ScanFolder);
            }
            Cmd::CloneDialog => {
                self.clone = Some(CloneDialog {
                    depth: 1,
                    ..Default::default()
                })
            }
            Cmd::NewGroup => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::NewGroup,
                    value: String::new(),
                    second: String::new(),
                    error: None,
                })
            }
            Cmd::OpenTab(id) => self.activate(id),
            Cmd::CloseTab(id) => self.close_tab(id),
            Cmd::DetachTab(id) => self.detach_tab(id),
            Cmd::AttachTab(id) => self.attach_tab(id),
            Cmd::CloseActiveTab => {
                if let Some(a) = self.active() {
                    self.close_tab(a);
                }
            }
            Cmd::NextTab => self.cycle_tab(1),
            Cmd::PrevTab => self.cycle_tab(-1),
            Cmd::OpenDashboard => self.activate(DASHBOARD),
            Cmd::RemoveProject(id) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.forget_repo(&path);
                    self.engine.untrust_path(&path);
                    self.plugins.invalidate(id, &path);
                }
                self.close_tab(id);
                self.detached.retain(|d| *d != id);
                self.watcher.unwatch(id);
                self.views.remove(&id);
                if let Some(c) = &self.engine.cache {
                    let _ = c.lock().forget_repo(id);
                }
                let _ = self.store.remove_project(id);
                self.plugins_sync_trust();
                self.engine.sched.cancel_where(|r, _, _| r == Some(id));
            }
            Cmd::LocateProject(id) => {
                self.picker.request(ctx, PickFor::Locate(id));
            }
            Cmd::Reveal(p) => {
                // Never opens the file itself (repository content may be a program).
                if let Err(e) = super::open::reveal(&p) {
                    self.toast_err(e.to_string());
                }
            }
            Cmd::OpenInEditor(p) => {
                let editor = self
                    .store
                    .data
                    .settings
                    .editor
                    .clone()
                    .filter(|e| !e.trim().is_empty());
                let r = match editor {
                    Some(ed) => {
                        let mut parts = ed.split_whitespace();
                        let prog = parts.next().unwrap_or_default().to_owned();
                        let mut cmd = std::process::Command::new(prog);
                        cmd.args(parts).arg(&p);
                        super::open::spawn_detached(cmd)
                    }
                    None => super::open::open_file(&p).map(|o| {
                        if o == super::open::Opened::RevealedInstead {
                            self.toasts.info(t("toast.not_opened_executable"));
                        }
                    }),
                };
                if let Err(e) = r {
                    self.toast_err(e.to_string());
                }
            }
            Cmd::CopyText(s) => {
                ctx.copy_text(s);
                self.toasts.info(t("toast.copied"));
            }
            Cmd::ToggleFavorite(id) => {
                let _ = self.store.toggle_favorite(id);
            }
            Cmd::SetColor(id, c) => {
                let _ = self.store.set_color(id, c);
            }
            Cmd::MoveToGroup(id, g) => {
                let _ = self.store.move_to_group(id, g);
            }
            Cmd::Reorder(id, target) => {
                let _ = self.store.move_before(id, target);
            }
            Cmd::RenameGroup(g) => {
                let name = self
                    .store
                    .data
                    .groups
                    .iter()
                    .find(|x| x.id == g)
                    .map(|x| x.name.clone())
                    .unwrap_or_default();
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::RenameGroup(g),
                    value: name,
                    second: String::new(),
                    error: None,
                });
            }
            Cmd::DeleteGroup(g) => {
                let _ = self.store.delete_group(g);
            }
            Cmd::ToggleGroup(g) => self.store.toggle_group_collapsed(g),
            Cmd::TrustRepo(id) => {
                if let Some(p) = self.store.project_mut(id) {
                    p.overrides.trusted = true;
                    let path = p.path.clone();
                    self.engine.trusted.insert(path);
                    self.store.mark_dirty();
                    self.plugins_sync_trust();
                    // Reload with the repository's own configuration (filters, textconv).
                    self.handle(ctx, Cmd::Refresh(id));
                }
            }
            Cmd::RenameFilePrompt(id, path) => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::RenameFile(id, path.clone()),
                    value: path,
                    second: String::new(),
                    error: None,
                });
            }
            Cmd::RenameProject(id) => {
                let name = self.store.project(id).map(|p| p.name.clone()).unwrap_or_default();
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::RenameProject(id),
                    value: name,
                    second: String::new(),
                    error: None,
                });
            }
            Cmd::Refresh(id) => {
                self.refresh(id, Priority::P0, true);
                self.reload_graph(id);
                self.load_forge(id);
            }
            Cmd::RefreshAll => {
                for id in self.store.data.sorted_ids() {
                    self.refresh(id, Priority::P2, true);
                }
            }
            Cmd::FetchAll => self.start_bulk(BulkOp::Fetch, BulkScope::All, None),
            Cmd::PullAllFf => self.start_bulk(BulkOp::PullFf, BulkScope::All, None),
            Cmd::Bulk(op, scope) => self.start_bulk(op, scope, None),
            Cmd::BulkRetry => self.retry_bulk(),
            Cmd::GitSkipScan(id, op) => {
                self.findings = None;
                self.scan_bypass = Some(id);
                self.run_op(id, op);
            }
            Cmd::DismissFindings => {
                if let Some((id, ..)) = self.findings.take() {
                    self.view(id).commit_box.sent = None;
                }
            }
            Cmd::RepoSettings(id) => self.repo_settings = id,
            Cmd::Ai(id, task) => self.ai_request(id, task),
            Cmd::Simulate(id, op) => self.preview(id, op),
            Cmd::DismissPreview => self.simulation = None,
            Cmd::RunPreviewed => {
                // The preview counts as the confirmation: run it as shown.
                if let Some((id, op, _)) = self.simulation.take() {
                    if op.is_destructive() {
                        self.run_op(id, op);
                    } else {
                        self.preview_bypass = Some(id);
                        self.request_op(id, op);
                    }
                }
            }
            Cmd::WsSnapshotPrompt => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::Snapshot,
                    value: String::new(),
                    second: String::new(),
                    error: None,
                });
            }
            c @ (Cmd::WsDeps
            | Cmd::WsSnapshot(_)
            | Cmd::WsDeleteSnapshot(_)
            | Cmd::WsRestore(_)
            | Cmd::WsDiff(..)
            | Cmd::WsAt(_)
            | Cmd::WsReleasePlan
            | Cmd::WsRelease
            | Cmd::WsSaveChangeSet
            | Cmd::WsDeleteChangeSet(_)
            | Cmd::WsChangeSet(..)
            | Cmd::WsUndoLast) => self.workspace_cmd(c),
            Cmd::AiConsent(allow) => self.ai_consent(allow),
            Cmd::CloseExplanation => self.ai.explanation = None,
            Cmd::PluginRun(id, plugin, command, c) => self.plugin_run(id, plugin, command, c),
            Cmd::OpenPlugins => {
                self.settings_draft = self.store.data.settings.clone();
                self.settings_open = true;
                self.settings_tab = Some(4);
            }
            Cmd::PluginToggle(p, on) => self.plugin_toggle(&p, on),
            Cmd::PluginsReload => self.plugins_reload(),
            Cmd::OpenPluginsFolder => {
                let dir = self.plugins.host.dir().to_owned();
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = ::open::that_detached(&dir) {
                    self.toast_err(e.to_string());
                }
            }
            Cmd::PluginOp(accept) => self.plugin_op_answer(accept),
            Cmd::ClosePluginMessage => self.plugins.message = None,
            Cmd::PluginDecorate(id, oids, lines) => {
                let kind = if lines {
                    plugin_host::DecorationKind::CommitLine
                } else {
                    plugin_host::DecorationKind::CommitBadge
                };
                self.plugin_decorate(id, kind, &oids);
            }
            c @ (Cmd::LoadLastMessage(_)
            | Cmd::LoadReflog(_)
            | Cmd::LoadRangeDiff(..)
            | Cmd::LoadLfs(_)
            | Cmd::LoadRadar(_)
            | Cmd::LoadSymbols(..)
            | Cmd::Rehearse(..)
            | Cmd::LoadHooks(_)
            | Cmd::ToggleHook(..)
            | Cmd::LfsLockPrompt(_)
            | Cmd::BrowseTree(..)
            | Cmd::CloseTree(_)
            | Cmd::OpenFileAt(..)
            | Cmd::SaveFileAt(..)) => self.history_cmd(ctx, c),
            Cmd::LoadForge(id) => self.load_forge(id),
            Cmd::CreatePrPrompt(id, branch) => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::CreatePr(id, branch.clone()),
                    value: branch.replace(['-', '_', '/'], " "),
                    second: String::new(),
                    error: None,
                });
            }
            Cmd::CheckoutPr(id, n) => {
                if let (Some(path), Some(forge)) = (
                    self.path_of(id),
                    self.view(id).forge.as_ref().and_then(|f| f.forge),
                ) {
                    self.engine.forge_checkout(id, &path, forge, n);
                }
            }
            Cmd::OpenUrl(url) => {
                if (url.starts_with("https://") || url.starts_with("http://"))
                    && let Err(e) = ::open::that_detached(&url)
                {
                    self.toast_err(e.to_string());
                }
            }
            Cmd::Toast(msg) => {
                self.toasts.info(msg);
            }
            Cmd::FocusBranch(id, b) => self.view(id).prefs.focus_branch = b,
            Cmd::SaveViewPrompt => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::SaveView,
                    value: String::new(),
                    second: String::new(),
                    error: None,
                });
            }
            Cmd::ApplyView(i) => {
                if let Some(v) = self.store.data.saved_views.get(i).cloned() {
                    let f = &mut self.sidebar;
                    f.filter = v.filter;
                    f.dirty_only = v.dirty_only;
                    f.ahead_only = v.ahead_only;
                    f.behind_only = v.behind_only;
                    f.group_filter = v.group;
                    f.active_view = Some(v.name);
                }
            }
            Cmd::DeleteView(i) => {
                if i < self.store.data.saved_views.len() {
                    let removed = self.store.data.saved_views.remove(i);
                    if self.sidebar.active_view.as_deref() == Some(removed.name.as_str()) {
                        self.sidebar.active_view = None;
                    }
                    self.store.mark_dirty();
                }
            }
            Cmd::ClearSidebarFilter => {
                let f = &mut self.sidebar;
                f.filter.clear();
                f.dirty_only = false;
                f.ahead_only = false;
                f.behind_only = false;
                f.group_filter = None;
                f.active_view = None;
            }
            Cmd::BulkConfirm(true) => self.confirm_bulk(),
            Cmd::BulkConfirm(false) => self.bulk_confirm = None,
            Cmd::ShowView(id, tab) => {
                let v = self.view(id);
                v.tab = tab;
                v.tab_chosen = true;
            }
            Cmd::ActiveView(tab) => {
                if let Some(id) = self.active().filter(|a| *a != DASHBOARD) {
                    let v = self.view(id);
                    v.tab = tab;
                    v.tab_chosen = true;
                }
            }
            Cmd::ShowBulkReport(open) => self.bulk_report_open = open && self.bulk_report.is_some(),
            Cmd::BulkCheckoutPrompt(scope) => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::BulkCheckout(scope),
                    value: String::new(),
                    second: String::new(),
                    error: None,
                });
            }
            Cmd::CancelTask(task) => {
                self.engine.sched.cancel(task);
            }
            Cmd::CancelBulk => {
                if let Some(b) = &mut self.bulk {
                    for (task, _) in std::mem::take(&mut b.tasks) {
                        self.engine.sched.cancel(task);
                    }
                    b.done = b.total;
                    self.toasts.info(t("toast.bulk_cancelled"));
                }
                self.bulk_finish_check();
            }
            other => self.handle_repo(ctx, other),
        }
    }
}

impl App {
    /// Acts on a path chosen in a native dialog (see [`super::picker`]).
    pub(super) fn picked(&mut self, ctx: &egui::Context, purpose: PickFor, path: PathBuf) {
        match purpose {
            PickFor::AddRepository => self.handle(ctx, Cmd::AddPath(path)),
            PickFor::SaveFileAt => self.save_file_picked(path),
            PickFor::ScanFolder => {
                self.engine.scan_root(path);
                self.toasts.info(t("toast.scanning"));
            }
            PickFor::Locate(id) => {
                let old = self.path_of(id);
                match self.store.relocate(id, &path) {
                    Ok(()) => {
                        if let Some(old) = old {
                            self.engine.forget_repo(&old);
                            self.engine.untrust_path(&old);
                            self.plugins.invalidate(id, &old);
                        }
                        self.plugins_sync_trust();
                        self.watcher.unwatch(id);
                        self.watcher.watch(id, &path);
                        let v = self.view(id);
                        v.missing = false;
                        v.forge = None;
                        self.refresh(id, Priority::P0, true);
                        self.reload_graph(id);
                    }
                    Err(e) => self.toast_err(e.to_string()),
                }
            }
            PickFor::CloneDest => {
                if let Some(c) = &mut self.clone {
                    c.dest = path.display().to_string();
                }
            }
            PickFor::ExportDiagnostics => {
                let extra = format!(
                    "git: {}\nrepos: {}\nscheduler: {:?}\n",
                    self.engine
                        .git
                        .as_ref()
                        .map(|g| g.binary().version.to_string())
                        .unwrap_or_else(|| "missing".into()),
                    self.store.data.projects.len(),
                    self.engine.sched.snapshot().stats
                );
                match crate::diagnostics::export_diagnostics(&self.config_dir, &path, &extra) {
                    Ok(()) => {
                        self.toasts.success(t("toast.diagnostics_saved"));
                    }
                    Err(e) => self.toast_err(e.to_string()),
                }
            }
            PickFor::ExportSettings => {
                let r = serde_json::to_vec_pretty(&self.store.data.settings)
                    .map_err(|e| e.to_string())
                    .and_then(|b| std::fs::write(path, b).map_err(|e| e.to_string()));
                if let Err(e) = r {
                    self.toast_err(e);
                }
            }
            PickFor::ImportSettings => {
                match std::fs::read_to_string(path)
                    .map_err(|e| e.to_string())
                    .and_then(|s| serde_json::from_str::<Settings>(&s).map_err(|e| e.to_string()))
                {
                    Ok(mut s) => {
                        // Preserve security-sensitive local settings (exec paths, plugin
                        // consents, and AI endpoint/env-var configuration).
                        let cur = &self.store.data.settings;
                        s.plugin_consents = cur.plugin_consents.clone();
                        s.shell = cur.shell.clone();
                        s.editor = cur.editor.clone();
                        s.diff_tool = cur.diff_tool.clone();
                        s.merge_tool = cur.merge_tool.clone();
                        s.ai = cur.ai.clone();
                        self.apply_settings(ctx, s);
                        self.toasts.success(t("toast.settings_imported"));
                    }
                    Err(e) => self.toast_err(e),
                }
            }
        }
    }
}
