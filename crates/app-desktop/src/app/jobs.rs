//! Results coming back from the Git scheduler.
use super::*;

impl App {
    // ------------------------------------------------------------------ jobs

    pub(crate) fn process_jobs(&mut self) {
        for c in self.engine.poll() {
            self.bulk_task_done(c.id, c.cancelled);
            if c.repo.is_some_and(|id| self.store.project(id).is_none()) {
                self.quiet_fetch.remove(&c.id);
                continue;
            }
            let Some(job) = c.output else {
                self.quiet_fetch.remove(&c.id);
                self.clear_loading_on_abort(c.repo, &c.label);
                continue;
            };
            self.apply_job(c.id, job);
        }
        self.bulk_finish_check();
    }

    fn clear_loading_on_abort(&mut self, repo: Option<ProjectId>, label: &str) {
        if label.starts_with("search ") {
            self.global_search.running = false;
        } else if label == "activity timeline" {
            self.timeline.running = false;
        } else if label.starts_with("clone ")
            && let Some(d) = &mut self.clone
        {
            d.running = false;
        }
        let Some(v) = repo.and_then(|r| self.views.get_mut(&r)) else {
            return;
        };
        if label.starts_with("analytics") {
            v.analytics_loading = false;
        } else if label.starts_with("diff ") {
            v.diff_loading = false;
        } else if label.starts_with("log ") {
            v.log_loading = false;
        } else if label.starts_with("radar ") {
            v.radar_loading = false;
        } else if label.starts_with("reflog ") {
            v.reflog_loading = false;
        } else if label.starts_with("range-diff ") {
            v.range_diff_loading = false;
        } else if label.starts_with("hooks ") {
            v.hooks_loading = false;
        } else if label.contains(" pr ")
            || label.starts_with("gh ")
            || label.starts_with("glab ")
            || label.starts_with("tea ")
        {
            v.forge_loading = false;
        }
    }

    pub(crate) fn apply_job(&mut self, task_id: git_scheduler::TaskId, job: Job) {
        match job {
            Job::Status(id, r) => {
                let v = self.view(id);
                let before_dirty = v.status.as_ref().is_some_and(|s| s.is_dirty());
                let before_head = v.status.as_ref().and_then(|s| s.head_oid.clone());
                match r {
                    Ok(s) => {
                        let head_changed = before_head != s.head_oid;
                        let dirty = s.is_dirty();
                        let dirty_changed = before_dirty != dirty;
                        v.status = Some(s);
                        v.apply_default_tab(dirty);
                        v.status_error = None;
                        v.failure = None;
                        v.last_refresh = Some(Instant::now());
                        let open = !v.commits.is_empty() || v.log_loading;
                        if open && (head_changed && !v.log_loading) {
                            self.reload_graph(id);
                        } else if open && dirty_changed && !v.log_loading {
                            v.rebuild_layout();
                        }
                        // Keep the commit box warnings in sync with what is staged.
                        if self.active() == Some(id)
                            && self
                                .views
                                .get(&id)
                                .is_some_and(|v| v.tab == InspectorTab::Changes)
                        {
                            self.refresh_warnings(id);
                        }
                    }
                    Err(e) => {
                        v.failure = Some(git_core::classify_failure(&e));
                        v.status_error = Some(e);
                    }
                }
            }
            Job::Info(id, r) => {
                let v = self.view(id);
                match r {
                    Ok(i) => {
                        if v.commit_box.message.is_empty()
                            && !v.commit_box.prefilled_template
                            && let Some(tpl) = &i.template
                        {
                            v.commit_box.message = tpl
                                .lines()
                                .filter(|l| !l.starts_with('#'))
                                .collect::<Vec<_>>()
                                .join("\n")
                                .trim()
                                .to_owned();
                            v.commit_box.prefilled_template = true;
                        }
                        let i_lfs = i.lfs;
                        v.info = Some(*i);
                        v.info_error = None;
                        let lfs = i_lfs && v.lfs.is_none();
                        // First look at an open tab: ask its forge for pull requests / CI.
                        if v.forge.is_none() && !v.forge_loading {
                            let open = self.store.data.session.open_tabs.contains(&id);
                            if open {
                                self.load_forge(id);
                            }
                        }
                        if lfs && self.store.data.session.open_tabs.contains(&id) {
                            self.handle_lfs_load(id);
                        }
                        let first = self
                            .views
                            .get(&id)
                            .is_some_and(|v| v.radar.is_none() && !v.radar_loading);
                        if first && self.store.data.session.open_tabs.contains(&id) {
                            self.load_radar(id);
                        }
                    }
                    Err(e) => v.info_error = Some(e),
                }
            }
            Job::Log {
                repo,
                generation,
                skip,
                result,
            } => {
                let v = self.view(repo);
                if generation != v.log_generation {
                    return;
                }
                v.log_loading = false;
                match result {
                    Ok(page) => {
                        if v.log_replace && skip == 0 {
                            v.log_replace = false;
                            v.commits.clear();
                            v.rows.clear();
                            v.layout = git_graph::GraphLayout::new();
                        }
                        if skip != v.commits.len() {
                            return;
                        }
                        v.log_done = page.len() < PAGE;
                        v.commits.extend(page);
                        v.rebuild_layout();
                        v.log_error = None;
                    }
                    Err(e) => {
                        if v.log_replace {
                            v.log_replace = false;
                            v.commits.clear();
                            v.rows.clear();
                            v.layout = git_graph::GraphLayout::new();
                        }
                        v.log_error = Some(e)
                    }
                }
            }
            Job::Diff(id, generation, key, _ws, r) => {
                let v = self.view(id);
                if generation != v.diff_generation {
                    return;
                }
                v.diff_loading = false;
                match r {
                    Ok(files) => {
                        if matches!(key, DiffKey::Commit(_) | DiffKey::Compare(..)) {
                            v.details_files = files.clone();
                        }
                        v.diff = Some((key, files));
                    }
                    Err(e) => self.toast_err(e),
                }
            }
            Job::Details(id, oid, r) => match r {
                Ok(d) => {
                    let v = self.view(id);
                    if v.selected.as_deref() == Some(&oid) {
                        v.details = Some(*d);
                    }
                }
                Err(e) => self.toast_err(e),
            },
            Job::Blame(id, f, r) => match r {
                Ok(b) => self.view(id).blame = Some((f, b)),
                Err(e) => self.toast_err(e),
            },
            Job::History(id, f, r) => match r {
                Ok(h) => self.view(id).history = Some((f, h)),
                Err(e) => self.toast_err(e),
            },
            Job::Analytics(id, head, r) => {
                let v = self.view(id);
                v.analytics_loading = false;
                match r {
                    Ok(a) => {
                        v.analytics = Some(*a);
                        v.analytics_head = Some(head);
                        v.analytics_error = None;
                    }
                    Err(e) => v.analytics_error = Some(e),
                }
            }
            Job::Op(id, outcome) => self.op_done(task_id, id, *outcome),
            Job::Clone(r) => {
                if let Some(d) = &mut self.clone {
                    d.running = false;
                }
                match r {
                    Ok(path) => {
                        let group = self.clone.as_ref().and_then(|d| d.group);
                        self.clone = None;
                        self.add_path(&path);
                        if let Some(id) = self.store.find_by_path(&path).map(|p| p.id) {
                            let _ = self.store.move_to_group(id, group);
                        }
                    }
                    Err(e) => {
                        if let Some(d) = &mut self.clone {
                            d.error = Some(e);
                        } else {
                            self.toast_err(e);
                        }
                    }
                }
            }
            Job::Scan(paths) => {
                let mut added = 0;
                for p in paths {
                    if self.store.find_by_path(&p).is_none()
                        && let Ok(id) = self.store.add_project(&p)
                    {
                        self.watcher.watch(id, &p);
                        self.refresh(id, Priority::P2, false);
                        added += 1;
                    }
                }
                self.toasts.success(tf("toast.scan_done", &[&added]));
            }
            Job::Conflict(id, f, r) => match r {
                Ok(v3) => {
                    let n = v3[1]
                        .as_deref()
                        .map(|s| {
                            crate::ui::conflict::hunks(
                                v3[0].as_deref().unwrap_or(""),
                                s,
                                v3[2].as_deref().unwrap_or(""),
                            )
                            .len()
                        })
                        .unwrap_or(0);
                    let v = self.view(id);
                    v.conflict = Some((f, v3));
                    v.conflict_choice = vec![0; n];
                }
                Err(e) => self.toast_err(e),
            },
            Job::RebasePlan(id, base, r) => match r {
                Ok(p) if p.is_empty() => {
                    self.toasts.info(t("toast.rebase_empty"));
                }
                Ok(p) => self.view(id).rebase_plan = Some((base, p)),
                Err(e) => self.toast_err(e),
            },
            Job::Forge(id, data) => {
                let v = self.view(id);
                v.forge_loading = false;
                v.forge = Some(*data);
            }
            Job::ForgeAction(id, r) => {
                match r {
                    Ok(msg) => {
                        self.toasts
                            .success(tf("forge.done", &[&msg.lines().last().unwrap_or("")]));
                    }
                    Err(e) => self.toast_err(tf("forge.failed", &[&e])),
                }
                self.refresh(id, Priority::P1, true);
                self.reload_graph(id);
                self.load_forge(id);
            }
            j @ (Job::Reflog(..)
            | Job::RangeDiff(..)
            | Job::Tree(..)
            | Job::Exported(..)
            | Job::Lfs(..)
            | Job::Radar(..)
            | Job::Rehearsal(..)
            | Job::Semantic(..)
            | Job::Symbols(..)
            | Job::Preflight(..)
            | Job::Hooks(..)) => self.history_job(j),
            Job::Ai(id, task, r) => self.ai_answer(id, task, r),
            Job::Simulation(id, op, r) => match r {
                Ok(report) => self.simulation = Some((id, *op, report)),
                Err(e) => {
                    self.toast_err(tf("sim.failed", &[&e]));
                    self.sim_error = Some(e);
                }
            },
            j @ (Job::Deps(_)
            | Job::Snapshot(_)
            | Job::SnapshotDiff(..)
            | Job::AtDate(..)
            | Job::ReleasePlan(..)
            | Job::Multi(..)) => self.workspace_job(j),
            Job::Search(q, results) => {
                self.global_search.running = false;
                self.global_search.results = results;
                self.global_search.last_query = q.text;
            }
            Job::Activity(since, items) => {
                self.timeline.running = false;
                self.timeline.since = Some(since);
                self.timeline.items = items;
            }
            Job::Warnings(id, w) => self.view(id).commit_box.warnings = w,
            Job::Images(id, r) => {
                let v = self.view(id);
                match r {
                    Ok(pair) => {
                        v.images_loading.remove(&(pair.key.clone(), pair.path.clone()));
                        v.images.insert(pair.path.clone(), *pair);
                    }
                    Err(e) => {
                        // The failed request is unknown: let every pending one retry.
                        v.images_loading.clear();
                        self.toast_err(e);
                    }
                }
            }
            Job::Preview(id, what, r) => match r {
                Ok(text) => self.view(id).preview = Some((what, text)),
                Err(e) => self.toast_err(e),
            },
            Job::UpdateCheck(r) => match r {
                Ok(Some(v)) => {
                    self.update_available = Some(v.clone());
                    self.toasts.info(tf("toast.update", &[&v]));
                }
                Ok(None) => {}
                Err(e) => tracing::info!("update check failed: {e}"),
            },
            Job::Discover(_, r) => match r {
                Ok(root) => {
                    if self.store.find_by_path(&root).is_some() {
                        let id = self.store.find_by_path(&root).map(|p| p.id).expect("checked");
                        self.activate(id);
                    } else {
                        match self.store.add_project(&root) {
                            Ok(id) => {
                                self.watcher.watch(id, &root);
                                self.activate(id);
                            }
                            Err(e) => self.toast_err(e.to_string()),
                        }
                    }
                }
                Err(e) => self.toast_err(e),
            },
        }
    }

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
        let v = self.view(id);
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
            if o.label.starts_with("Commit") || o.label.starts_with("Amend") {
                v.commit_box = Default::default();
            }
            if o.label.starts_with("Interactive rebase") {
                v.rebase_plan = None;
            }
            if o.label.starts_with("Resolve") || o.label.starts_with("Accept") {
                v.conflict = None;
            }
            let msg = if o.message.trim().is_empty() {
                o.label.clone()
            } else {
                format!("{}: {}", o.label, o.message.lines().next().unwrap_or(""))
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
            if !in_bulk {
                self.os_notify(&o.label, o.message.lines().next().unwrap_or(""));
            }
            let text = match o.kind {
                Some(FailureKind::AuthRequired) => tf("error.auth", &[&o.label]),
                Some(FailureKind::IndexLocked) => tf("error.locked", &[&o.label]),
                Some(FailureKind::DubiousOwnership) => tf("error.dubious", &[&o.label]),
                Some(FailureKind::NonFastForward) => tf("error.nonff", &[&o.label]),
                Some(FailureKind::StaleLease) => tf("error.lease", &[&o.label]),
                Some(FailureKind::Conflict) => tf("error.conflict", &[&o.label]),
                Some(FailureKind::HookFailed) => tf("error.hook", &[&o.label]),
                _ => format!("{}: {}", o.label, o.message.lines().next().unwrap_or("")),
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

    pub(crate) fn refresh_warnings(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let large = self.store.data.settings.large_file_warning_mb;
        // `git diff --cached` runs on the worker; small index sizes only.
        if self
            .views
            .get(&id)
            .and_then(|v| v.status.as_ref())
            .is_some_and(|s| s.staged() > 0 && s.staged() <= 200)
        {
            self.engine.load_warnings(id, &path, large);
        } else {
            self.view(id).commit_box.warnings.clear();
        }
    }
}
