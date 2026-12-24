//! A plugin process: JSON-RPC 2.0, one message per line on stdin / stdout; stderr lines
//! go to the log. Requests from the app wait with a timeout; requests from the plugin
//! (host API) are answered by a handler on their own thread, so a slow host call never
//! stops the reader.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use parking_lot::Mutex;
use serde_json::{Value, json};

/// Largest message accepted from a plugin.
pub const MAX_MESSAGE: usize = 1024 * 1024;
/// Maximum concurrent host API calls per plugin process.
const MAX_HOST_CALLS: usize = 8;

fn is_sensitive_env(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    k == "SSH_AUTH_SOCK"
        || k.ends_with("_API_KEY")
        || k.ends_with("_TOKEN")
        || k.ends_with("_SECRET")
        || k.ends_with("_PASSWORD")
        || k.ends_with("_PASSWD")
        || k.starts_with("AWS_")
        || k.starts_with("GH_")
        || k.starts_with("GITLAB_")
        || k.starts_with("OPENAI_")
        || k.starts_with("ANTHROPIC_")
}

fn kill_child(child: &mut Child) {
    // See `git_core::proc_util`: a system call is immediate, the `kill` program is not.
    #[cfg(unix)]
    if child.id() > 1
        && let Some(pid) = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RpcError {
    #[error("the plugin did not answer in time")]
    Timeout,
    #[error("the plugin is not running")]
    Exited,
    #[error("{message}")]
    Remote { code: i64, message: String },
    #[error("cannot start the plugin: {0}")]
    Spawn(String),
}

impl RpcError {
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    /// The plugin lacks the permission for a host call.
    pub const DENIED: i64 = -32001;

    pub fn remote(code: i64, message: impl Into<String>) -> Self {
        Self::Remote {
            code,
            message: message.into(),
        }
    }
}

/// Answers the plugin's requests and notifications: `(method, params) -> result`.
pub type Handler = Arc<dyn Fn(&str, Value) -> Result<Value, RpcError> + Send + Sync>;
/// Receives the plugin's stderr lines and protocol problems.
pub type Logger = Arc<dyn Fn(&str) + Send + Sync>;

type Pending = Arc<Mutex<HashMap<u64, Sender<Result<Value, RpcError>>>>>;

pub struct Process {
    child: Mutex<Child>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    pending: Pending,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
}

fn write_line(stdin: &Mutex<Option<ChildStdin>>, msg: &Value) -> Result<(), RpcError> {
    let mut g = stdin.lock();
    let w = g.as_mut().ok_or(RpcError::Exited)?;
    let mut line = serde_json::to_vec(msg).unwrap_or_default();
    line.push(b'\n');
    w.write_all(&line)
        .and_then(|()| w.flush())
        .map_err(|_| RpcError::Exited)
}

/// Reads one line of at most [`MAX_MESSAGE`] bytes; `Ok(None)` at end of stream. A longer
/// line is consumed and reported as `Err(len)`.
fn read_line(r: &mut impl BufRead) -> std::io::Result<Option<Result<Vec<u8>, usize>>> {
    let mut buf = Vec::new();
    let n = r
        .by_ref()
        .take(MAX_MESSAGE as u64 + 1)
        .read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() != Some(&b'\n') && buf.len() > MAX_MESSAGE {
        // Skip the rest of the oversized line.
        let mut skipped = buf.len();
        loop {
            let mut rest = Vec::new();
            let k = r.by_ref().take(MAX_MESSAGE as u64).read_until(b'\n', &mut rest)?;
            skipped += k;
            if k == 0 || rest.last() == Some(&b'\n') {
                break;
            }
        }
        return Ok(Some(Err(skipped)));
    }
    Ok(Some(Ok(buf)))
}

impl Process {
    /// Starts `command` in `dir` and the threads that read its stdout and stderr.
    pub fn spawn(command: &[String], dir: &Path, handler: Handler, log: Logger) -> Result<Self, RpcError> {
        let (prog, args) = command
            .split_first()
            .ok_or_else(|| RpcError::Spawn("empty command".into()))?;
        let mut cmd = Command::new(prog);
        cmd.args(args)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, _) in std::env::vars_os() {
            if is_sensitive_env(&k.to_string_lossy()) {
                cmd.env_remove(k);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: no console window flashes up for a plugin.
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().map_err(|e| RpcError::Spawn(format!("{prog}: {e}")))?;
        let Some(stdout) = child.stdout.take() else {
            kill_child(&mut child);
            return Err(RpcError::Exited);
        };
        let Some(stderr) = child.stderr.take() else {
            kill_child(&mut child);
            return Err(RpcError::Exited);
        };
        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let pending: Pending = Arc::default();
        let alive = Arc::new(AtomicBool::new(true));
        let active_calls = Arc::new(AtomicUsize::new(0));

        let l2 = log.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("plugin-stderr".into())
            .spawn(move || {
                let mut r = BufReader::new(stderr);
                while let Ok(Some(line)) = read_line(&mut r) {
                    let line = line.unwrap_or_default();
                    l2(String::from_utf8_lossy(&line).trim_end());
                }
            })
        {
            kill_child(&mut child);
            return Err(RpcError::Spawn(e.to_string()));
        }

        let (p2, s2, a2) = (pending.clone(), stdin.clone(), alive.clone());
        if let Err(e) = std::thread::Builder::new()
            .name("plugin-stdout".into())
            .spawn(move || {
                let mut r = BufReader::new(stdout);
                loop {
                    match read_line(&mut r) {
                        Ok(Some(Ok(line))) => dispatch(&line, &p2, &s2, &handler, &log, &active_calls),
                        Ok(Some(Err(len))) => {
                            log(&format!("message of {len} bytes dropped (limit {MAX_MESSAGE})"))
                        }
                        Ok(None) | Err(_) => break,
                    }
                }
                a2.store(false, Ordering::SeqCst);
                *s2.lock() = None;
                for (_, tx) in p2.lock().drain() {
                    let _ = tx.send(Err(RpcError::Exited));
                }
            })
        {
            kill_child(&mut child);
            return Err(RpcError::Spawn(e.to_string()));
        }

        Ok(Self {
            child: Mutex::new(child),
            stdin,
            pending,
            next: AtomicU64::new(1),
            alive,
        })
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Sends a request and waits up to `timeout` for its answer. A late answer is dropped.
    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, RpcError> {
        if !self.is_alive() {
            return Err(RpcError::Exited);
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = bounded(1);
        self.pending.lock().insert(id, tx);
        let sent = write_line(
            &self.stdin,
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        );
        let res = sent.and_then(|()| rx.recv_timeout(timeout).unwrap_or(Err(RpcError::Timeout)));
        self.pending.lock().remove(&id);
        res
    }

    /// Sends a notification (no answer).
    pub fn notify(&self, method: &str, params: Value) -> Result<(), RpcError> {
        write_line(
            &self.stdin,
            &json!({"jsonrpc": "2.0", "method": method, "params": params}),
        )
    }

    /// `shutdown`, then the process is killed after `grace` if it is still running.
    pub fn shutdown(&self, grace: Duration) {
        let _ = self.request("shutdown", Value::Null, grace);
        let _ = self.notify("exit", Value::Null);
        *self.stdin.lock() = None;
        let deadline = std::time::Instant::now() + grace;
        let mut child = self.child.lock();
        while std::time::Instant::now() < deadline {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        kill_child(&mut child);
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let mut child = self.child.lock();
        if !matches!(child.try_wait(), Ok(Some(_))) {
            kill_child(&mut child);
        }
    }
}

struct CallGuard(Arc<AtomicUsize>);
impl Drop for CallGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn dispatch(
    line: &[u8],
    pending: &Pending,
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
    handler: &Handler,
    log: &Logger,
    active_calls: &Arc<AtomicUsize>,
) {
    if line.iter().all(u8::is_ascii_whitespace) {
        return;
    }
    let Ok(msg) = serde_json::from_slice::<Value>(line) else {
        log(&format!(
            "not JSON on stdout: {}",
            String::from_utf8_lossy(line).trim_end()
        ));
        return;
    };
    let id = msg.get("id").cloned();
    match msg.get("method").and_then(Value::as_str) {
        None => {
            // A response to one of our requests.
            let Some(id) = id.as_ref().and_then(Value::as_u64) else {
                return;
            };
            let Some(tx) = pending.lock().remove(&id) else {
                return;
            };
            let res = match msg.get("error") {
                Some(e) => Err(RpcError::remote(
                    e.get("code").and_then(Value::as_i64).unwrap_or(-32000),
                    e.get("message").and_then(Value::as_str).unwrap_or("error"),
                )),
                None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
            };
            let _ = tx.send(res);
        }
        Some(method) => {
            if active_calls.fetch_add(1, Ordering::SeqCst) >= MAX_HOST_CALLS {
                active_calls.fetch_sub(1, Ordering::SeqCst);
                log("too many concurrent host calls");
                if let Some(id) = id {
                    let reply = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {"code": -32000, "message": "too many concurrent host calls"}
                    });
                    let _ = write_line(stdin, &reply);
                }
                return;
            }
            let (method, params) = (
                method.to_owned(),
                msg.get("params").cloned().unwrap_or(Value::Null),
            );
            let (handler, stdin, active) = (handler.clone(), stdin.clone(), active_calls.clone());
            if std::thread::Builder::new()
                .name("plugin-host-call".into())
                .spawn(move || {
                    let _guard = CallGuard(active);
                    let res = handler(&method, params);
                    let Some(id) = id else { return };
                    let reply = match res {
                        Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
                        Err(e) => {
                            let code = match &e {
                                RpcError::Remote { code, .. } => *code,
                                _ => -32000,
                            };
                            json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": e.to_string()}})
                        }
                    };
                    let _ = write_line(&stdin, &reply);
                })
                .is_err()
            {
                active_calls.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
}
