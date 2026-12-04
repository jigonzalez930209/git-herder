//! Tabs, refresh requests and small view helpers of the application.
use super::*;

impl App {
    // `RepoView::new` is not `Default`: it starts with a 30-day metrics range.
    #[allow(clippy::unwrap_or_default)]
    pub fn view(&mut self, id: ProjectId) -> &mut RepoView {
        self.views.entry(id).or_insert_with(RepoView::new)
    }

    pub fn active(&self) -> Option<ProjectId> {
        self.store.data.session.active_tab
    }

    /// Reads pull requests / CI for `id` when its remote is on a known forge.
    pub(crate) fn load_forge(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let Some(url) = crate::engine::forge::forge_remote(self.view(id).info.as_ref()) else {
            return;
        };
        if crate::forge::Forge::from_url(&url).is_some() {
            self.view(id).forge_loading = true;
            self.engine.load_forge(id, &path, &url);
        }
    }

    /// Every repository that exists on disk, in sidebar order.
    pub(crate) fn all_repo_paths(&self) -> Vec<(ProjectId, PathBuf)> {
        self.store
            .data
            .sorted_ids()
            .into_iter()
            .filter_map(|id| self.path_of(id).filter(|p| p.exists()).map(|p| (id, p)))
            .collect()
    }

    pub(crate) fn path_of(&self, id: ProjectId) -> Option<PathBuf> {
        self.store.project(id).map(|p| p.path.clone())
    }

    /// Queue status (+ refs) refresh for a repo.
    pub fn refresh(&mut self, id: ProjectId, prio: Priority, full: bool) {
        let Some(path) = self.path_of(id) else { return };
        if !path.exists() {
            self.view(id).missing = true;
            return;
        }
        self.view(id).missing = false;
        self.engine.refresh_status(id, &path, prio);
        if full || prio <= Priority::P1 || self.views.get(&id).is_none_or(|v| v.info.is_none()) {
            self.engine.refresh_info(id, &path, prio);
        }
    }

    pub fn reload_graph(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let v = self.view(id);
        v.soft_reset_log();
        v.log_loading = true;
        let (q, generation) = (v.log_query(0), v.log_generation);
        self.engine.load_log(id, &path, q, generation, Priority::P1);
    }

    pub(crate) fn load_more(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let v = self.view(id);
        if v.log_loading || v.log_done {
            return;
        }
        v.log_loading = true;
        let (q, generation) = (v.log_query(v.commits.len()), v.log_generation);
        self.engine.load_log(id, &path, q, generation, Priority::P1);
    }

    /// Focus or open a project's tab.
    pub fn activate(&mut self, id: ProjectId) {
        if self.detached.contains(&id) {
            // Already in its own window: bring that window forward.
            self.focus_detached = Some(id);
            return;
        }
        let s = &mut self.store.data.session;
        if !s.open_tabs.contains(&id) {
            s.open_tabs.push(id);
        }
        s.active_tab = Some(id);
        self.store.mark_dirty();
        if id == DASHBOARD {
            return;
        }
        let prefs = self.store.data.session.graph_prefs(id);
        let needs_graph = self.view(id).commits.is_empty();
        self.view(id).prefs = prefs;
        if let Some(dirty) = self
            .views
            .get(&id)
            .and_then(|v| v.status.as_ref())
            .map(|s| s.is_dirty())
        {
            self.view(id).apply_default_tab(dirty);
        }
        self.refresh(id, Priority::P1, true);
        if needs_graph {
            self.reload_graph(id);
        }
        if let Some(p) = self.store.project_mut(id) {
            p.last_opened = Some(now_secs() as u64);
        }
        let analytics = self.store.data.settings.analytics_enabled
            && !self
                .store
                .project(id)
                .is_some_and(|p| p.overrides.analytics_excluded);
        if analytics
            && self
                .views
                .get(&id)
                .is_some_and(|v| v.analytics.is_none() && !v.analytics_loading)
        {
            self.request_analytics(id, false);
        }
        self.console.on_activate(id);
    }

    pub(crate) fn request_analytics(&mut self, id: ProjectId, force: bool) {
        let Some(path) = self.path_of(id) else { return };
        self.view(id).analytics_loading = true;
        self.engine.analytics(id, &path, force, true, now_secs());
    }

    /// Moves a repository tab into its own window; the main window shows the next tab.
    pub(crate) fn detach_tab(&mut self, id: ProjectId) {
        if id == DASHBOARD || self.detached.contains(&id) || self.store.project(id).is_none() {
            return;
        }
        // Loaded as a tab first (graph, status), then taken out of the strip.
        self.activate(id);
        let s = &mut self.store.data.session;
        if let Some(pos) = s.open_tabs.iter().position(|t| *t == id) {
            s.open_tabs.remove(pos);
            s.active_tab = s
                .open_tabs
                .get(pos.min(s.open_tabs.len().saturating_sub(1)))
                .copied();
        }
        self.detached.push(id);
        self.store.mark_dirty();
        if let Some(a) = self.store.data.session.active_tab {
            self.activate(a);
        }
    }

    /// Puts a detached repository back as a tab of the main window (its window closes).
    pub(crate) fn attach_tab(&mut self, id: ProjectId) {
        self.detached.retain(|d| *d != id);
        if self.store.project(id).is_some() {
            self.activate(id);
        }
    }

    pub(crate) fn close_tab(&mut self, id: ProjectId) {
        let s = &mut self.store.data.session;
        let Some(pos) = s.open_tabs.iter().position(|t| *t == id) else {
            return;
        };
        s.open_tabs.remove(pos);
        if s.active_tab == Some(id) {
            s.active_tab = s
                .open_tabs
                .get(pos.min(s.open_tabs.len().saturating_sub(1)))
                .copied();
        }
        // Release heavy buffers of closed tabs (diffs, graph pages); keep the sidebar status.
        if let Some(v) = self.views.get_mut(&id) {
            v.diff = None;
            v.details_files.clear();
            v.blame = None;
            v.history = None;
            v.reset_log();
        }
        self.console.close_project(id);
        self.store.mark_dirty();
        if let Some(a) = self.store.data.session.active_tab {
            self.activate(a);
        }
    }

    pub(crate) fn cycle_tab(&mut self, delta: isize) {
        let tabs = self.store.data.session.open_tabs.clone();
        if tabs.is_empty() {
            return;
        }
        let cur = self
            .active()
            .and_then(|a| tabs.iter().position(|t| *t == a))
            .unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(tabs.len() as isize) as usize;
        self.activate(tabs[next]);
    }

    pub fn toast_err(&mut self, msg: impl Into<String>) {
        self.toasts.error(msg.into());
    }

    pub(crate) fn apply_keybinding_overrides(&mut self) {
        for (cmd, chord) in self.store.data.settings.keybindings.clone() {
            if let (Some((m, k)), Some(c)) = (ui::dialogs::parse_chord(&chord), command_by_id(&cmd)) {
                self.keymap.insert(m, k, c);
            }
        }
    }
}
