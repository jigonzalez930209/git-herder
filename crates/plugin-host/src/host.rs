//! The plugins of one app: discovery, consent, lazy start, permissions, timeouts and
//! decoration cache. Every call blocks (up to its timeout): call it from a worker thread.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::manifest::{Broken, DecorationKind, EventName, Installed, Permission, When, discover};
use crate::rpc::{Handler, Logger, Process, RpcError};
use crate::types::{
    BADGE_MAX, Badge, CommandResult, Context, Decoration, LINE_MAX, OfferedCommand, PluginInfo,
};

/// What the app provides to plugins.
pub trait HostApp: Send + Sync {
    /// Answers a host call the plugin is allowed to make (`repo/*`, `ui/*`, `ops/request`).
    fn host_call(&self, plugin: &str, method: &str, params: Value) -> Result<Value, RpcError>;
    /// Plugins never run for repositories that are not trusted.
    fn is_trusted(&self, repo: &Path) -> bool;
    /// A stderr line or protocol problem, shown in the Git Output log.
    fn log(&self, plugin: &str, line: &str);
    fn app_version(&self) -> String;
    fn language(&self) -> String;
}

#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub start: Duration,
    pub decorate: Duration,
    pub command: Duration,
    pub event: Duration,
    pub shutdown: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(5),
            decorate: Duration::from_secs(2),
            command: Duration::from_secs(30),
            event: Duration::from_secs(5),
            shutdown: Duration::from_secs(1),
        }
    }
}

/// Timeouts in a row after which a plugin is suspended for the session.
pub const STRIKES: u32 = 3;

struct Entry {
    plugin: Installed,
    enabled: bool,
    needs_reconsent: bool,
    proc: Option<Arc<Process>>,
    strikes: u32,
    suspended: bool,
    last_error: Option<String>,
}

type CacheKey = (String, PathBuf, String, DecorationKind);

pub struct PluginHost {
    app: Arc<dyn HostApp>,
    dir: PathBuf,
    entries: Mutex<Vec<Entry>>,
    broken: Mutex<Vec<Broken>>,
    cache: Mutex<HashMap<CacheKey, Vec<Badge>>>,
    pub timeouts: Timeouts,
}

/// The permission a host method needs, `None` when there is no such method.
fn permission_for(method: &str) -> Option<Permission> {
    Some(match method {
        "repo/log" | "repo/show" | "repo/status" | "repo/refs" => Permission::ReadRepo,
        "ui/notify" => Permission::Notify,
        "ui/open-url" => Permission::OpenUrl,
        "ops/request" => Permission::WriteRepo,
        _ => return None,
    })
}

impl PluginHost {
    /// `consents`: plugin id → the consent key the user confirmed (see
    /// [`crate::Manifest::consent_key`]).
    pub fn new(app: Arc<dyn HostApp>, dir: PathBuf, consents: &HashMap<String, String>) -> Self {
        let h = Self {
            app,
            dir,
            entries: Mutex::default(),
            broken: Mutex::default(),
            cache: Mutex::default(),
            timeouts: Timeouts::default(),
        };
        h.reload(consents);
        h
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Discovers the plugins again; running ones are stopped and start on next use.
    pub fn reload(&self, consents: &HashMap<String, String>) {
        self.shutdown();
        let (ok, broken) = discover(&self.dir);
        *self.entries.lock() = ok
            .into_iter()
            .map(|plugin| {
                let given = consents.get(&plugin.manifest.id);
                let key = plugin.manifest.consent_key();
                Entry {
                    enabled: given == Some(&key),
                    needs_reconsent: given.is_some_and(|g| *g != key),
                    plugin,
                    proc: None,
                    strikes: 0,
                    suspended: false,
                    last_error: None,
                }
            })
            .collect();
        *self.broken.lock() = broken;
        self.cache.lock().clear();
    }

    pub fn list(&self) -> Vec<PluginInfo> {
        self.entries
            .lock()
            .iter()
            .map(|e| {
                let m = &e.plugin.manifest;
                PluginInfo {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    version: m.version.clone(),
                    description: m.description.clone(),
                    dir: e.plugin.dir.clone(),
                    command: m.command.clone(),
                    permissions: m.permissions.clone(),
                    enabled: e.enabled,
                    needs_reconsent: e.needs_reconsent,
                    running: e.proc.as_ref().is_some_and(|p| p.is_alive()),
                    suspended: e.suspended,
                    last_error: e.last_error.clone(),
                }
            })
            .collect()
    }

    pub fn broken(&self) -> Vec<Broken> {
        self.broken.lock().clone()
    }

    /// Turns a plugin on or off. Returns the consent key to store when it was turned on.
    pub fn set_enabled(&self, id: &str, on: bool) -> Option<String> {
        let mut entries = self.entries.lock();
        let e = entries.iter_mut().find(|e| e.plugin.manifest.id == id)?;
        e.enabled = on;
        e.needs_reconsent = false;
        e.suspended = false;
        e.strikes = 0;
        e.last_error = None;
        if !on && let Some(p) = e.proc.take() {
            std::thread::spawn(move || p.shutdown(Duration::from_secs(1)));
        }
        self.cache.lock().retain(|k, _| k.0 != id);
        on.then(|| e.plugin.manifest.consent_key())
    }

    fn usable(e: &Entry) -> bool {
        e.enabled && !e.suspended
    }

    /// Commands of enabled plugins for a place (`palette` lists every command).
    pub fn commands(&self, when: When) -> Vec<OfferedCommand> {
        let entries = self.entries.lock();
        let mut out = Vec::new();
        for e in entries.iter().filter(|e| Self::usable(e)) {
            let m = &e.plugin.manifest;
            for c in &m.contributes.commands {
                if when == When::Palette || c.when == when {
                    out.push(OfferedCommand {
                        plugin: m.id.clone(),
                        plugin_name: m.name.clone(),
                        id: c.id.clone(),
                        title: c.title.clone(),
                        when: c.when,
                    });
                }
            }
        }
        out
    }

    /// Whether any enabled plugin decorates `kind` (so the app can skip the work).
    pub fn decorates(&self, kind: DecorationKind) -> bool {
        self.entries
            .lock()
            .iter()
            .any(|e| Self::usable(e) && e.plugin.manifest.decorates(kind))
    }

    pub fn has_permission(&self, id: &str, p: Permission) -> bool {
        self.entries
            .lock()
            .iter()
            .find(|e| e.plugin.manifest.id == id)
            .is_some_and(|e| e.plugin.manifest.has(p))
    }

    /// The running process of `id`, started (with the handshake) when needed.
    fn process(&self, id: &str) -> Result<Arc<Process>, String> {
        let (dir, manifest) = {
            let entries = self.entries.lock();
            let e = entries
                .iter()
                .find(|e| e.plugin.manifest.id == id)
                .ok_or("no such plugin")?;
            if !Self::usable(e) {
                return Err("the plugin is turned off".into());
            }
            if let Some(p) = e.proc.as_ref().filter(|p| p.is_alive()) {
                return Ok(p.clone());
            }
            (e.plugin.dir.clone(), e.plugin.manifest.clone())
        };
        let app = self.app.clone();
        let (pid, perms) = (manifest.id.clone(), manifest.permissions.clone());
        let handler: Handler = Arc::new(move |method: &str, params: Value| {
            let need = permission_for(method).ok_or_else(|| {
                RpcError::remote(RpcError::METHOD_NOT_FOUND, format!("unknown method {method}"))
            })?;
            if !perms.contains(&need) {
                return Err(RpcError::remote(
                    RpcError::DENIED,
                    format!(
                        "{method} needs the {} permission",
                        crate::manifest::perm_str(need)
                    ),
                ));
            }
            if let Some(repo) = params.get("repo").and_then(Value::as_str)
                && !app.is_trusted(Path::new(repo))
            {
                return Err(RpcError::remote(
                    RpcError::DENIED,
                    "the repository is not trusted",
                ));
            }
            app.host_call(&pid, method, params)
        });
        let (app, pid) = (self.app.clone(), manifest.id.clone());
        let log: Logger = Arc::new(move |line: &str| app.log(&pid, line));
        let proc =
            Arc::new(Process::spawn(&manifest.command, &dir, handler, log).map_err(|e| e.to_string())?);
        let init = json!({"api": crate::API_VERSION, "app_version": self.app.app_version(), "language": self.app.language()});
        proc.request("initialize", init, self.timeouts.start)
            .map_err(|e| format!("initialize: {e}"))?;
        let mut entries = self.entries.lock();
        let Some(e) = entries.iter_mut().find(|e| e.plugin.manifest.id == id) else {
            std::thread::spawn(move || proc.shutdown(Duration::from_millis(200)));
            return Err("no such plugin".into());
        };
        if !Self::usable(e) {
            std::thread::spawn(move || proc.shutdown(Duration::from_millis(200)));
            return Err("the plugin is turned off".into());
        }
        if let Some(existing) = e.proc.as_ref().filter(|p| p.is_alive()) {
            let existing = existing.clone();
            std::thread::spawn(move || proc.shutdown(Duration::from_millis(200)));
            return Ok(existing);
        }
        e.proc = Some(proc.clone());
        Ok(proc)
    }

    /// Records the outcome of a call: timeouts count towards suspension.
    fn note(&self, id: &str, res: &Result<Value, String>, timed_out: bool) {
        let mut entries = self.entries.lock();
        let Some(e) = entries.iter_mut().find(|e| e.plugin.manifest.id == id) else {
            return;
        };
        if timed_out {
            e.strikes += 1;
            if e.strikes >= STRIKES {
                e.suspended = true;
                e.last_error = Some(format!("suspended for this session: {STRIKES} timeouts in a row"));
                if let Some(p) = e.proc.take() {
                    std::thread::spawn(move || p.shutdown(Duration::from_millis(200)));
                }
                return;
            }
        } else {
            e.strikes = 0;
        }
        e.last_error = res.as_ref().err().cloned();
    }

    fn call(
        &self,
        id: &str,
        repo: &Path,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        if !self.app.is_trusted(repo) {
            return Err("plugins do not run for repositories that are not trusted".into());
        }
        let proc = match self.process(id) {
            Ok(p) => p,
            Err(e) => {
                self.note(id, &Err(e.clone()), false);
                return Err(e);
            }
        };
        let raw = proc.request(method, params, timeout);
        let timed_out = raw == Err(RpcError::Timeout);
        let res = raw.map_err(|e| e.to_string());
        self.note(id, &res, timed_out);
        res
    }

    /// Runs a plugin command (30 s by default).
    pub fn run_command(&self, plugin: &str, command: &str, ctx: &Context) -> Result<CommandResult, String> {
        let v = self.call(
            plugin,
            &ctx.repo,
            "command/run",
            json!({"command": command, "context": ctx}),
            self.timeouts.command,
        )?;
        let can_write = self.has_permission(plugin, Permission::WriteRepo);
        serde_json::from_value::<CommandResult>(v)
            .map(CommandResult::sanitized)
            .map(|mut r| {
                if !can_write {
                    r.ops.clear();
                }
                r
            })
            .map_err(|e| format!("invalid answer: {e}"))
    }

    /// Badges (`CommitBadge`) or lines (`CommitLine`) for commits, from every enabled
    /// plugin that declares the kind. Cached per (plugin, repo, oid); a plugin that is
    /// late or fails adds nothing.
    pub fn decorate(
        &self,
        kind: DecorationKind,
        repo: &Path,
        oids: &[String],
    ) -> HashMap<String, Vec<Decoration>> {
        let mut out: HashMap<String, Vec<Decoration>> = HashMap::new();
        if !self.app.is_trusted(repo) {
            return out;
        }
        let plugins: Vec<(String, String)> = self
            .entries
            .lock()
            .iter()
            .filter(|e| Self::usable(e) && e.plugin.manifest.decorates(kind))
            .map(|e| (e.plugin.manifest.id.clone(), e.plugin.manifest.name.clone()))
            .collect();
        let (method, max) = match kind {
            DecorationKind::CommitLine => ("decorate/commit-lines", LINE_MAX),
            _ => ("decorate/commits", BADGE_MAX),
        };
        for (id, name) in plugins {
            let missing: Vec<String> = {
                let cache = self.cache.lock();
                oids.iter()
                    .filter(|o| !cache.contains_key(&(id.clone(), repo.to_owned(), (*o).clone(), kind)))
                    .cloned()
                    .collect()
            };
            if !missing.is_empty() {
                let params = json!({"repo": repo, "oids": missing});
                if let Ok(v) = self.call(&id, repo, method, params, self.timeouts.decorate) {
                    let mut got: HashMap<String, Vec<Badge>> =
                        serde_json::from_value(v.get("badges").cloned().unwrap_or_default())
                            .unwrap_or_default();
                    let mut cache = self.cache.lock();
                    if cache.len() >= 4096 {
                        cache.clear();
                    }
                    for o in &missing {
                        let list = got
                            .remove(o)
                            .unwrap_or_default()
                            .into_iter()
                            .take(3)
                            .filter_map(|b| b.sanitized(max))
                            .collect();
                        cache.insert((id.clone(), repo.to_owned(), o.clone(), kind), list);
                    }
                }
            }
            let cache = self.cache.lock();
            for o in oids {
                if let Some(list) = cache.get(&(id.clone(), repo.to_owned(), o.clone(), kind)) {
                    out.entry(o.clone())
                        .or_default()
                        .extend(list.iter().map(|b| Decoration {
                            plugin_name: name.clone(),
                            badge: b.clone(),
                        }));
                }
            }
        }
        out
    }

    /// Forgets the decorations of a repository (after a fetch, commit or rewrite).
    pub fn invalidate(&self, repo: &Path) {
        self.cache.lock().retain(|k, _| k.1 != repo);
    }

    /// Tells the subscribed plugins about an event (a notification: nothing is awaited
    /// but the write).
    pub fn event(&self, name: EventName, repo: &Path, detail: Value) {
        if !self.app.is_trusted(repo) {
            return;
        }
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| Self::usable(e) && e.plugin.manifest.subscribes(name))
            .map(|e| e.plugin.manifest.id.clone())
            .collect();
        for id in ids {
            match self.process(&id) {
                Ok(p) => {
                    let _ = p.notify(
                        "event",
                        json!({"name": name.as_str(), "repo": repo, "detail": detail}),
                    );
                }
                Err(e) => self.note(&id, &Err(e), false),
            }
        }
    }

    /// Stops every running plugin (`shutdown`, then kill after the grace time).
    pub fn shutdown(&self) {
        let procs: Vec<Arc<Process>> = self
            .entries
            .lock()
            .iter_mut()
            .filter_map(|e| e.proc.take())
            .collect();
        let grace = self.timeouts.shutdown;
        let handles: Vec<_> = procs
            .into_iter()
            .map(|p| std::thread::spawn(move || p.shutdown(grace)))
            .collect();
        for h in handles {
            let _ = h.join();
        }
    }
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}
