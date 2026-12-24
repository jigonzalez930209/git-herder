//! Per-frame logic: polling, watchers, autosave and shutdown.
use super::*;

impl App {
    // ------------------------------------------------------------------ per-frame logic

    pub fn tick(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|i| i.stable_dt);
        self.window_focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        self.frame_times.push_back(dt);
        if self.frame_times.len() > 120 {
            self.frame_times.pop_front();
        }
        self.process_jobs();
        self.plugins_poll();
        self.poll_updates(ctx);
        // Plugin commands for menus drawn without the app at hand (files, sidebar).
        let offered = std::sync::Arc::new(self.plugins.host.commands(plugin_host::When::Palette));
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(crate::ui::PLUGIN_COMMANDS), offered));
        self.plugin_lines_for_selection(ctx);
        for (purpose, path) in self.picker.poll() {
            self.picked(ctx, purpose, path);
        }
        // Remote instance requests.
        let remote: Vec<Remote> = self
            .remote_rx
            .as_ref()
            .map(|r| r.try_iter().collect())
            .unwrap_or_default();
        for r in remote {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if let Remote::Open(Some(p)) = r {
                self.handle(ctx, Cmd::AddPath(p));
            }
        }
        // File watcher -> coalesced refreshes.
        for (id, change) in self.watcher.poll() {
            let active = self.active() == Some(id) || self.detached.contains(&id);
            let prio = if active { Priority::P1 } else { Priority::P2 };
            self.refresh(id, prio, change == Change::Git);
            if change == Change::Git && active {
                // External git activity (e.g. a commit from the console): reload the graph.
                if let Some(v) = self.views.get(&id)
                    && !v.commits.is_empty()
                {
                    self.reload_graph(id);
                }
            }
        }
        // Polling fallback + periodic refresh of the active repo.
        let poll_every = Duration::from_secs(self.store.data.settings.poll_interval_secs.max(5));
        if self.last_poll.elapsed() > poll_every {
            self.last_poll = Instant::now();
            for id in self.watcher.polling().to_vec() {
                self.refresh(id, Priority::P2, false);
            }
            for (id, v) in &mut self.views {
                if v.missing {
                    continue;
                }
                let _ = id;
            }
            let missing = self.store.missing();
            for id in self.store.data.sorted_ids() {
                let m = missing.contains(&id);
                self.view(id).missing = m;
            }
        }
        // Fetch once at start-up (after the first loads) and then on the opt-in interval,
        // strictly sequential at P2, so the sync badges show what is new on the remotes.
        let s = &self.store.data.settings;
        let at_start =
            !self.startup_fetch_done && s.fetch_on_start && self.started.elapsed() > Duration::from_secs(3);
        let periodic = s.auto_fetch
            && self.last_auto_fetch.elapsed() > Duration::from_secs(s.auto_fetch_minutes.max(5) * 60);
        if at_start || periodic {
            self.startup_fetch_done = true;
            self.last_auto_fetch = Instant::now();
            let ids: Vec<(ProjectId, PathBuf, bool)> = self
                .store
                .data
                .projects
                .iter()
                .map(|p| (p.id, p.path.clone(), p.overrides.auto_fetch.unwrap_or(true)))
                .collect();
            for (id, path, enabled) in ids {
                if enabled
                    && path.exists()
                    && let Some(tid) = self.engine.run_background(
                        id,
                        &path,
                        GitOp::Fetch {
                            remote: None,
                            prune: false,
                        },
                    )
                {
                    self.quiet_fetch.insert(tid);
                }
            }
        }
        self.enforce_diff_cap();
        if self.last_save.elapsed() > Duration::from_secs(2) {
            self.last_save = Instant::now();
            if let Err(e) = self.store.save_if_dirty() {
                tracing::warn!("saving workspace: {e}");
            }
        }
        // Keep repainting while work is in flight or an open terminal is active.
        let term_active = self.store.data.session.bottom_panel_open
            && self.bottom_tab == BottomTab::Terminal
            && self.console.is_active();
        let delay = if !self.engine.sched.is_idle() || self.watcher.has_pending() || term_active {
            Duration::from_millis(50)
        } else {
            Duration::from_millis(500)
        };
        ctx.request_repaint_after(delay);
        for &id in &self.detached {
            ctx.request_repaint_after_for(delay, crate::ui::detached::viewport_id(id));
        }
    }

    pub fn has_running_work(&self) -> bool {
        self.engine.sched.has_interactive_work() || self.console.has_running_processes()
    }

    pub fn shutdown(&mut self) {
        self.store.data.session.running = false;
        self.store.mark_dirty();
        let _ = self.store.save();
        let _ = self.engine.journal.lock().save();
        self.console.shutdown();
        self.plugins.host.shutdown();
    }

    pub fn pull_strategy(&self, id: ProjectId) -> PullStrategy {
        let pref = self
            .store
            .project(id)
            .and_then(|p| p.overrides.pull)
            .unwrap_or(self.store.data.settings.default_pull);
        match pref {
            PullPreference::Configured => PullStrategy::Configured,
            PullPreference::FastForwardOnly => PullStrategy::FastForwardOnly,
            PullPreference::Merge => PullStrategy::Merge,
            PullPreference::Rebase => PullStrategy::Rebase,
        }
    }

    pub fn uptime(&self) -> Duration {
        self.started.elapsed()
    }

    /// Keep cached diffs under `settings.diff_cache_mb`: background tabs are evicted
    /// first (largest first); the active tab is never evicted.
    pub fn enforce_diff_cap(&mut self) {
        let cap = self.store.data.settings.diff_cache_mb.max(1) * 1_048_576;
        let mut total: usize = self.views.values().map(RepoView::diff_bytes).sum();
        if total <= cap {
            return;
        }
        let active = self.active();
        let mut others: Vec<(ProjectId, usize)> = self
            .views
            .iter()
            .filter(|(id, _)| Some(**id) != active)
            .map(|(id, v)| (*id, v.diff_bytes()))
            .filter(|(_, b)| *b > 0)
            .collect();
        others.sort_by_key(|x| std::cmp::Reverse(x.1));
        for (id, bytes) in others {
            if total <= cap {
                break;
            }
            if let Some(v) = self.views.get_mut(&id) {
                v.evict_diffs();
                total -= bytes;
            }
        }
    }
}
