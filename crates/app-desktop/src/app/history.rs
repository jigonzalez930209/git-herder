//! Reflog, tree at a commit and file export: commands and results.
use super::*;
use crate::state::TreeBrowse;

impl App {
    pub(crate) fn history_cmd(&mut self, ctx: &egui::Context, cmd: Cmd) {
        match cmd {
            Cmd::LoadLastMessage(id) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.last_message(id, &path);
                }
            }
            Cmd::LoadReflog(id) => {
                if let Some(path) = self.path_of(id) {
                    let v = self.view(id);
                    v.reflog_tried = true;
                    v.reflog_loading = true;
                    self.engine.load_reflog(id, &path);
                }
            }
            Cmd::LoadRangeDiff(id, ranges) => {
                if let Some(path) = self.path_of(id) {
                    self.view(id).range_diff_loading = true;
                    self.engine.load_range_diff(id, &path, ranges);
                }
            }
            Cmd::BrowseTree(id, rev, dir) => {
                let Some(path) = self.path_of(id) else { return };
                let v = self.view(id);
                v.tree = Some(TreeBrowse {
                    rev: rev.clone(),
                    dir: dir.clone(),
                    entries: Vec::new(),
                    loading: true,
                    error: None,
                });
                self.engine.load_tree(id, &path, rev, dir);
            }
            Cmd::CloseTree(id) => self.view(id).tree = None,
            Cmd::LoadLfs(id) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.load_lfs(id, &path);
                }
            }
            Cmd::LoadRadar(id) => self.load_radar(id),
            Cmd::LoadSymbols(id, file) => {
                if let Some(path) = self.path_of(id) {
                    let v = self.view(id);
                    v.symbols = None;
                    v.symbol_open = None;
                    self.engine.file_symbols(id, &path, file);
                }
            }
            Cmd::Rehearse(id, onto) => {
                if let Some(path) = self.path_of(id) {
                    self.view(id).rehearsal = None;
                    self.engine.rehearse(id, &path, onto);
                }
            }
            Cmd::LoadHooks(id) => {
                if let Some(path) = self.path_of(id) {
                    let v = self.view(id);
                    v.hooks_tried = true;
                    v.hooks_loading = true;
                    self.engine.load_hooks(id, &path);
                }
            }
            Cmd::ToggleHook(id, hook, enable) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.toggle_hook(id, &path, hook, enable);
                }
            }
            Cmd::LfsLockPrompt(id) => {
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::LfsLock(id),
                    value: String::new(),
                    second: String::new(),
                    error: None,
                });
            }
            Cmd::OpenFileAt(id, rev, file) => {
                let Some(path) = self.path_of(id) else { return };
                // A read-only copy in the app's private preview folder, named after the commit.
                let safe_rev: String = rev
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .take(12)
                    .collect();
                let safe_rev = if safe_rev.is_empty() { "head" } else { &safe_rev };
                let raw_name = file.rsplit(['/', '\\']).next().unwrap_or("file");
                let name = if raw_name.is_empty() || raw_name == "." || raw_name == ".." {
                    "file"
                } else {
                    raw_name
                };
                let dest = self.config_dir.join("preview").join(safe_rev).join(name);
                self.engine.export_file(id, &path, rev, file, dest, true);
            }
            Cmd::SaveFileAt(id, rev, file) => {
                self.pending_save = Some((id, rev, file));
                self.picker.request(ctx, PickFor::SaveFileAt);
            }
            _ => {}
        }
    }

    pub(crate) fn history_job(&mut self, job: Job) {
        match job {
            Job::RangeDiff(id, r) => {
                let v = self.view(id);
                v.range_diff_loading = false;
                v.range_diff = Some(r);
            }
            Job::Reflog(id, r) => {
                let v = self.view(id);
                v.reflog_loading = false;
                match r {
                    Ok(e) => v.reflog = Some(e),
                    Err(e) => self.toast_err(e),
                }
            }
            Job::Tree(id, rev, dir, r) => {
                let v = self.view(id);
                if let Some(t) = v.tree.as_mut().filter(|t| t.rev == rev && t.dir == dir) {
                    t.loading = false;
                    match r {
                        Ok(e) => t.entries = e,
                        Err(e) => t.error = Some(e),
                    }
                }
            }
            Job::Lfs(id, state) => self.view(id).lfs = Some(*state),
            Job::Hooks(id, r) => {
                let v = self.view(id);
                v.hooks_loading = false;
                v.hooks = Some(r);
            }
            // Pre-empted by interactive work (P1 cancels running P3 tasks): run it again
            // once that is done; a cancelled result never replaces a real one.
            Job::Radar(id, Err(e)) if e == "cancelled" => {
                if self.views.get(&id).is_some_and(|v| v.radar_loading) {
                    self.load_radar(id);
                }
            }
            Job::Radar(id, r) => {
                let v = self.view(id);
                v.radar_loading = false;
                v.radar = Some(r);
            }
            Job::Rehearsal(id, onto, r) => self.view(id).rehearsal = Some((onto, r)),
            Job::Semantic(id, oid, r) => {
                let v = self.view(id);
                if v.selected.as_deref() == Some(oid.as_str()) {
                    v.semantic = Some((oid, r));
                }
            }
            Job::Symbols(_, Err(e)) if e == "cancelled" => {}
            Job::Symbols(id, r) => self.view(id).symbols = Some(r),
            Job::LastMessage(id, r) => match r {
                Ok(m) => {
                    let cb = &mut self.view(id).commit_box;
                    if cb.amend && cb.message.trim().is_empty() {
                        cb.message.clone_from(&m);
                        cb.loaded = Some(m);
                    }
                }
                Err(e) => self.toast_err(e),
            },
            Job::Preflight(id, op, r) => match r {
                Ok(f) if f.is_empty() => {
                    self.scan_bypass = Some(id);
                    self.run_op(id, *op);
                }
                Ok(f) => self.findings = Some((id, *op, f)),
                Err(e) => {
                    self.view(id).commit_box.sent = None;
                    self.toast_err(tf("secrets.scan_failed", &[&e]));
                }
            },
            Job::Exported(r, open) => match r {
                Ok(p) if open => {
                    if let Err(e) = crate::app::open::open_file(&p) {
                        self.toast_err(e.to_string());
                    }
                }
                Ok(p) => {
                    self.toasts.success(tf("tree.saved", &[&p.display()]));
                }
                Err(e) => self.toast_err(e),
            },
            _ => {}
        }
    }

    /// Runs the Conflict Radar (background, P3) for `id`.
    pub(crate) fn load_radar(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let upstream = self
            .views
            .get(&id)
            .and_then(|v| v.status.as_ref())
            .and_then(|s| s.upstream.clone());
        let v = self.view(id);
        v.radar_tried = true;
        v.radar_loading = true;
        self.engine.radar(id, &path, upstream);
    }

    pub(crate) fn handle_lfs_load(&mut self, id: ProjectId) {
        if let Some(path) = self.path_of(id) {
            self.engine.load_lfs(id, &path);
        }
    }

    /// Reads the selected commit's details again (its note changed).
    pub(crate) fn reload_details(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let v = self.view(id);
        v.note_edit = None;
        if let Some(sel) = v.selected.clone().filter(|s| s != WORKTREE_ROW) {
            self.engine.load_details(id, &path, sel);
        }
    }

    /// The save dialog answered for [`Cmd::SaveFileAt`].
    pub(crate) fn save_file_picked(&mut self, dest: PathBuf) {
        if let Some((id, rev, file)) = self.pending_save.take()
            && let Some(path) = self.path_of(id)
        {
            self.engine.export_file(id, &path, rev, file, dest, false);
        }
    }
}
