//! Plugins from the app's side: commands, decorations and events run on their own
//! threads (a plugin can take seconds); results come back through channels polled
//! every frame.
use plugin_host::{Context, DecorationKind, EventName, When};

use super::*;
use crate::plugins::{Done, UiRequest};

/// Graph rows asked for decorations at once.
pub const DECORATE_BATCH: usize = 200;

impl App {
    fn plugin_repo(&self, id: ProjectId) -> Option<(PathBuf, bool)> {
        self.store
            .project(id)
            .map(|p| (p.path.clone(), p.overrides.trusted))
    }

    /// Runs a plugin command with the context its place implies.
    pub(crate) fn plugin_run(&mut self, id: ProjectId, plugin: String, command: String, mut ctx: Context) {
        let Some((path, trusted)) = self.plugin_repo(id) else {
            return;
        };
        if !trusted {
            self.toasts.error(t("plugins.untrusted"));
            return;
        }
        ctx.repo = path;
        let title = self
            .plugins
            .host
            .commands(When::Palette)
            .into_iter()
            .find(|c| c.plugin == plugin && c.id == command)
            .map(|c| format!("{} › {}", c.plugin_name, c.title))
            .unwrap_or_else(|| command.clone());
        self.plugins.running.push((plugin.clone(), title.clone()));
        let (host, tx) = (self.plugins.host.clone(), self.plugins.done_tx.clone());
        std::thread::spawn(move || {
            let result = host.run_command(&plugin, &command, &ctx);
            let _ = tx.try_send(Done::Command {
                repo: id,
                plugin,
                title,
                result,
            });
        });
    }

    /// Asks the plugins for decorations of commits not asked yet (a background call;
    /// rows show them when they arrive).
    pub(crate) fn plugin_decorate(&mut self, id: ProjectId, kind: DecorationKind, oids: &[String]) {
        if !self.plugins.host.decorates(kind) {
            return;
        }
        let Some((path, true)) = self.plugin_repo(id) else {
            return;
        };
        let line = kind == DecorationKind::CommitLine;
        let asked: Vec<String> = oids
            .iter()
            .filter(|o| !self.plugins.asked.contains(&(id, (*o).clone(), line)))
            .take(DECORATE_BATCH)
            .cloned()
            .collect();
        for o in &asked {
            self.plugins.asked.insert((id, o.clone(), line));
        }
        if asked.is_empty() {
            return;
        }
        let (host, tx) = (self.plugins.host.clone(), self.plugins.done_tx.clone());
        std::thread::spawn(move || {
            let found = host.decorate(kind, &path, &asked);
            let _ = tx.try_send(Done::Decorations {
                repo: id,
                kind,
                found,
                asked,
            });
        });
    }

    /// Commit-view lines of the selected commit, published for the Commit view (asked
    /// from the plugins the first time).
    pub(crate) fn plugin_lines_for_selection(&mut self, ctx: &egui::Context) {
        let key = egui::Id::unique(crate::ui::PLUGIN_LINES);
        let sel = self
            .active()
            .and_then(|id| Some((id, self.views.get(&id)?.selected.clone()?)));
        let Some((id, oid)) = sel else {
            ctx.data_mut(|d| d.remove_temp::<std::sync::Arc<Vec<plugin_host::Decoration>>>(key));
            return;
        };
        let lines = self.plugins.lines.get(&id).and_then(|m| m.get(&oid)).cloned();
        match lines {
            Some(l) => {
                ctx.data_mut(|d| d.insert_temp(key, std::sync::Arc::new(l)));
            }
            None => {
                ctx.data_mut(|d| d.remove_temp::<std::sync::Arc<Vec<plugin_host::Decoration>>>(key));
                self.plugin_decorate(id, DecorationKind::CommitLine, &[oid]);
            }
        }
    }

    /// Tells subscribed plugins what an operation did; history changes drop decorations.
    pub(crate) fn plugin_after_op(&mut self, id: ProjectId, label: &str) {
        let event = [
            ("Commit", EventName::AfterCommit),
            ("Amend", EventName::AfterCommit),
            ("Fetch", EventName::AfterFetch),
            ("Checkout", EventName::AfterCheckout),
            ("Push", EventName::AfterPush),
            ("Pull", EventName::AfterPull),
            ("Merge", EventName::AfterMerge),
        ]
        .into_iter()
        .find(|(p, _)| label.starts_with(p))
        .map(|(_, e)| e);
        let Some((path, trusted)) = self.plugin_repo(id) else {
            return;
        };
        if !matches!(
            event,
            None | Some(EventName::AfterCheckout | EventName::AfterPush)
        ) {
            self.plugins.invalidate(id, &path);
        }
        if let Some(e) = event
            && trusted
        {
            let host = self.plugins.host.clone();
            let detail = serde_json::json!({ "label": label });
            std::thread::spawn(move || host.event(e, &path, detail));
        }
    }

    /// Turns a plugin on (the user saw its command and permissions) or off.
    pub(crate) fn plugin_toggle(&mut self, plugin: &str, on: bool) {
        let key = self.plugins.host.set_enabled(plugin, on);
        let c = &mut self.store.data.settings.plugin_consents;
        c.retain(|(id, _)| id != plugin);
        if let Some(k) = key {
            c.push((plugin.to_owned(), k));
        }
        self.settings_draft.plugin_consents = c.clone();
        self.store.mark_dirty();
        self.plugins.badges.clear();
        self.plugins.lines.clear();
        self.plugins.asked.clear();
    }

    pub(crate) fn plugins_reload(&mut self) {
        let consents = self.store.data.settings.plugin_consents.iter().cloned().collect();
        let host = self.plugins.host.clone();
        host.reload(&consents);
        self.plugins.badges.clear();
        self.plugins.lines.clear();
        self.plugins.asked.clear();
        self.toasts.info(crate::i18n::tn(
            "plugins.reloaded",
            host.list().len(),
            &[&host.list().len()],
        ));
    }

    /// The trusted set the plugins see follows the repositories' trust.
    pub(crate) fn plugins_sync_trust(&mut self) {
        let set = self
            .store
            .data
            .projects
            .iter()
            .filter(|p| p.overrides.trusted)
            .map(|p| p.path.clone())
            .collect();
        *self.plugins.bridge.trusted.write() = set;
    }

    /// The user answered a proposed operation.
    pub(crate) fn plugin_op_answer(&mut self, accept: bool) {
        if let Some((id, _, op)) = self.plugins.proposed.take()
            && accept
        {
            self.request_op(id, op);
        }
    }

    /// Per frame: requests from plugins and finished calls.
    pub(crate) fn plugins_poll(&mut self) {
        let reqs: Vec<UiRequest> = self.plugins.ui_rx.try_iter().collect();
        let name = |app: &App, id: &str| {
            app.plugins
                .host
                .list()
                .into_iter()
                .find(|p| p.id == id)
                .map_or_else(|| id.to_owned(), |p| p.name)
        };
        for r in reqs {
            match r {
                UiRequest::Notify { plugin, text } => {
                    let n = name(self, &plugin);
                    self.toasts.info(format!("{n}: {text}"));
                }
                UiRequest::OpenUrl { plugin, url } => {
                    let throttled = self
                        .plugins
                        .last_open_url
                        .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1));
                    if !throttled {
                        self.plugins.last_open_url = Some(std::time::Instant::now());
                        if let Err(e) = ::open::that_detached(&url) {
                            let n = name(self, &plugin);
                            self.toast_err(format!("{n}: {e}"));
                        }
                    }
                }
                UiRequest::Op { plugin, repo, op } => {
                    let id = self
                        .store
                        .data
                        .projects
                        .iter()
                        .find(|p| p.path == repo)
                        .map(|p| p.id);
                    // One proposal at a time; the user always sees it before anything runs.
                    if let Some(id) = id
                        && self.plugins.proposed.is_none()
                    {
                        let n = name(self, &plugin);
                        self.plugins.proposed = Some((id, n, op));
                    }
                }
            }
        }
        let done: Vec<Done> = self.plugins.done_rx.try_iter().collect();
        for d in done {
            match d {
                Done::Command {
                    repo,
                    plugin,
                    title,
                    result,
                } => {
                    if let Some(i) = self
                        .plugins
                        .running
                        .iter()
                        .position(|r| r.0 == plugin && r.1 == title)
                    {
                        self.plugins.running.remove(i);
                    }
                    match result {
                        Ok(r) => {
                            if let Some(m) = r.result {
                                if m.long || m.text.lines().count() > 3 || m.text.len() > 200 {
                                    self.plugins.message = Some((title, m.text));
                                } else if !m.text.trim().is_empty() {
                                    self.toasts.info(format!("{title}: {}", m.text));
                                }
                            }
                            if self
                                .plugins
                                .host
                                .has_permission(&plugin, plugin_host::Permission::WriteRepo)
                            {
                                for op in r.ops.iter().filter_map(|v| crate::plugins::parse_op(v).ok()) {
                                    if self.plugins.proposed.is_none() {
                                        let n = name(self, &plugin);
                                        self.plugins.proposed = Some((repo, n, op));
                                    }
                                }
                            }
                        }
                        Err(e) => self.toast_err(format!("{title}: {e}")),
                    }
                }
                Done::Decorations {
                    repo,
                    kind,
                    found,
                    asked,
                } => {
                    let map = if kind == DecorationKind::CommitLine {
                        self.plugins.lines.entry(repo).or_default()
                    } else {
                        self.plugins.badges.entry(repo).or_default()
                    };
                    for o in asked {
                        let list = found.get(&o).cloned().unwrap_or_default();
                        map.insert(o, list);
                    }
                }
            }
        }
    }
}
