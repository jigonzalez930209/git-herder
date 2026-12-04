//! Plugins in the app: the bridge that answers their host calls ([`Bridge`]), the
//! operations they may propose ([`parse_op`]) and the app-side state ([`PluginsState`]).
//! The rules themselves (consent, trust, permissions, timeouts) live in `plugin-host`.
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender, bounded};
use git_core::log::LogQuery;
use git_core::{CancelToken, Git, Repo};
use parking_lot::{Mutex, RwLock};
use plugin_host::{CommandResult, Decoration, HostApp, PluginHost, RpcError};
use repo_store::ProjectId;
use serde_json::{Value, json};

use crate::ops::GitOp;

/// Something a plugin asks of the UI (each already allowed by its permissions).
#[derive(Debug)]
pub enum UiRequest {
    Notify {
        plugin: String,
        text: String,
    },
    OpenUrl {
        plugin: String,
        url: String,
    },
    Op {
        plugin: String,
        repo: PathBuf,
        op: GitOp,
    },
}

/// A finished plugin call, delivered to the UI thread.
#[derive(Debug)]
pub enum Done {
    Command {
        repo: ProjectId,
        plugin: String,
        title: String,
        result: Result<CommandResult, String>,
    },
    Decorations {
        repo: ProjectId,
        kind: plugin_host::DecorationKind,
        found: HashMap<String, Vec<Decoration>>,
        asked: Vec<String>,
    },
}

/// Answers host calls from plugin threads. Only trusted repositories are reachable.
pub struct Bridge {
    git: Option<Git>,
    pub trusted: Arc<RwLock<HashSet<PathBuf>>>,
    ui: Sender<UiRequest>,
    pub log: Arc<Mutex<VecDeque<String>>>,
}

/// Lines of plugin output kept for *Settings → Plugins*.
pub const LOG_LINES: usize = 300;

fn err(e: impl std::fmt::Display) -> RpcError {
    RpcError::remote(-32000, e.to_string())
}

fn bad(msg: &str) -> RpcError {
    RpcError::remote(RpcError::INVALID_PARAMS, msg)
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_owned)
}

impl HostApp for Bridge {
    fn host_call(&self, plugin: &str, method: &str, p: Value) -> Result<Value, RpcError> {
        let repo_path = || {
            s(&p, "repo")
                .map(PathBuf::from)
                .ok_or_else(|| bad("repo is required"))
        };
        let repo = || -> Result<Repo, RpcError> {
            let git = self.git.clone().ok_or_else(|| err("Git is not available"))?;
            Ok(Repo::new(git, repo_path()?))
        };
        let c = CancelToken::new();
        match method {
            "repo/log" => {
                let max = p.get("max").and_then(Value::as_u64).unwrap_or(50).min(1000) as usize;
                let mut q = LogQuery::page(0, max);
                if let Some(rev) = s(&p, "rev") {
                    q.revisions = vec![rev];
                }
                let log = repo()?.log(&q, &c).map_err(err)?;
                let commits: Vec<Value> = log
                    .iter()
                    .map(|c| {
                        json!({"oid": c.oid, "parents": c.parents, "author": c.author_name, "email": c.author_email,
                               "time": c.author_time, "summary": c.summary})
                    })
                    .collect();
                Ok(json!({ "commits": commits }))
            }
            "repo/show" => {
                let oid = s(&p, "oid").ok_or_else(|| bad("oid is required"))?;
                Ok(serde_json::to_value(repo()?.commit_details(&oid, &c).map_err(err)?).unwrap_or_default())
            }
            "repo/status" => Ok(serde_json::to_value(repo()?.status(&c).map_err(err)?).unwrap_or_default()),
            "repo/refs" => {
                let r = repo()?;
                Ok(json!({"branches": r.branches(&c).map_err(err)?, "tags": r.tags(&c).map_err(err)?}))
            }
            "ui/notify" => {
                let text = plugin_host::types::clean(&s(&p, "text").unwrap_or_default(), 300, false);
                let _ = self.ui.try_send(UiRequest::Notify {
                    plugin: plugin.into(),
                    text,
                });
                Ok(Value::Null)
            }
            "ui/open-url" => {
                let url =
                    plugin_host::types::clean_url(s(&p, "url")).ok_or_else(|| bad("only http(s) links"))?;
                let _ = self.ui.try_send(UiRequest::OpenUrl {
                    plugin: plugin.into(),
                    url,
                });
                Ok(Value::Null)
            }
            "ops/request" => {
                let op = parse_op(p.get("op").unwrap_or(&Value::Null)).map_err(|e| bad(&e))?;
                let _ = self.ui.try_send(UiRequest::Op {
                    plugin: plugin.into(),
                    repo: repo_path()?,
                    op,
                });
                // The user decides; the plugin only learns that it was proposed.
                Ok(json!({"proposed": true}))
            }
            _ => Err(RpcError::remote(RpcError::METHOD_NOT_FOUND, method)),
        }
    }

    fn is_trusted(&self, repo: &Path) -> bool {
        self.trusted.read().contains(repo)
    }

    fn log(&self, plugin: &str, line: &str) {
        tracing::info!(plugin, "{line}");
        let mut l = self.log.lock();
        if l.len() >= LOG_LINES {
            l.pop_front();
        }
        l.push_back(format!(
            "[{plugin}] {}",
            plugin_host::types::clean(line, 500, false)
        ));
    }

    fn app_version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }

    fn language(&self) -> String {
        crate::i18n::language().into()
    }
}

/// The operations a plugin may propose (`ops/request`). Each is shown to the user and,
/// when accepted, runs through the normal path: policies, preview, journal, undo.
pub fn parse_op(v: &Value) -> Result<GitOp, String> {
    let kind = s(v, "kind").ok_or("op.kind is required")?;
    let need = |k: &str| {
        s(v, k)
            .filter(|x| !x.trim().is_empty())
            .ok_or(format!("op.{k} is required"))
    };
    Ok(match kind.as_str() {
        "fetch" => GitOp::Fetch {
            remote: s(v, "remote"),
            prune: v.get("prune").and_then(Value::as_bool).unwrap_or(false),
        },
        "checkout" => GitOp::Checkout {
            target: need("target")?,
            auto_stash: false,
        },
        "create-branch" => GitOp::CreateBranch {
            name: need("name")?,
            start: s(v, "start"),
            checkout: v.get("checkout").and_then(Value::as_bool).unwrap_or(false),
        },
        "create-tag" => GitOp::CreateTag {
            name: need("name")?,
            rev: s(v, "rev").unwrap_or_else(|| "HEAD".into()),
            message: s(v, "message"),
        },
        "set-note" => GitOp::SetNote {
            rev: need("rev")?,
            text: need("text")?,
        },
        "cherry-pick" => GitOp::CherryPick(need("rev")?),
        "revert" => GitOp::Revert(need("rev")?),
        other => return Err(format!("unsupported op kind \"{other}\"")),
    })
}

/// The app's plugin state.
pub struct PluginsState {
    pub host: Arc<PluginHost>,
    pub bridge: Arc<Bridge>,
    pub ui_rx: Receiver<UiRequest>,
    pub done_tx: Sender<Done>,
    pub done_rx: Receiver<Done>,
    /// Commands in flight: (plugin, command title).
    pub running: Vec<(String, String)>,
    /// Decorations shown in the UI, per repository and commit.
    pub badges: HashMap<ProjectId, HashMap<String, Vec<Decoration>>>,
    pub lines: HashMap<ProjectId, HashMap<String, Vec<Decoration>>>,
    /// Commits already asked for (or in flight), so a frame does not ask twice.
    pub asked: HashSet<(ProjectId, String, bool)>,
    /// A proposed operation waiting for the user: (repository, plugin name, operation).
    pub proposed: Option<(ProjectId, String, GitOp)>,
    /// A long command result: (title, text).
    pub message: Option<(String, String)>,
    pub last_open_url: Option<std::time::Instant>,
    pub settings_open: bool,
}

impl PluginsState {
    pub fn new(
        config_dir: &Path,
        git: Option<Git>,
        trusted: HashSet<PathBuf>,
        consents: &[(String, String)],
    ) -> Self {
        let (ui_tx, ui_rx) = bounded(256);
        let (done_tx, done_rx) = bounded(256);
        let bridge = Arc::new(Bridge {
            git,
            trusted: Arc::new(RwLock::new(trusted)),
            ui: ui_tx,
            log: Arc::default(),
        });
        let consents: HashMap<String, String> = consents.iter().cloned().collect();
        let host = Arc::new(PluginHost::new(
            bridge.clone(),
            config_dir.join("plugins"),
            &consents,
        ));
        Self {
            host,
            bridge,
            ui_rx,
            done_tx,
            done_rx,
            running: Vec::new(),
            badges: HashMap::new(),
            lines: HashMap::new(),
            asked: HashSet::new(),
            proposed: None,
            message: None,
            last_open_url: None,
            settings_open: false,
        }
    }

    /// Forgets the decorations of a repository (its history changed).
    pub fn invalidate(&mut self, id: ProjectId, path: &Path) {
        self.badges.remove(&id);
        self.lines.remove(&id);
        self.asked.retain(|a| a.0 != id);
        self.host.invalidate(path);
    }
}
