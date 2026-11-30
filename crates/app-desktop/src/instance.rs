//! Single-instance behaviour: `git-herder [path]` forwards the path to a running
//! instance over a local socket and exits; otherwise this process becomes the server.
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

use crossbeam_channel::{Receiver, Sender, unbounded};
use interprocess::local_socket::traits::{ListenerExt as _, Stream as _};
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Stream, ToNsName};

/// Messages from other invocations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remote {
    /// Focus the window and (optionally) add/activate a repository.
    Open(Option<PathBuf>),
}

fn socket_name() -> String {
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default();
    let suffix = std::env::var("GIT_HERDER_INSTANCE").unwrap_or_default();
    format!("git-herder-{user}{suffix}.sock")
}

/// Try to hand `path` to a running instance. Returns true when it was delivered.
pub fn forward(path: Option<&PathBuf>) -> bool {
    let Ok(name) = socket_name().to_ns_name::<GenericNamespaced>() else {
        return false;
    };
    let Ok(mut stream) = Stream::connect(name) else {
        return false;
    };
    let line = match path {
        Some(p) => format!("open\t{}\n", p.display()),
        None => "focus\n".to_owned(),
    };
    stream.write_all(line.as_bytes()).is_ok()
}

/// Become the primary instance. Returns a receiver of remote requests.
pub fn serve() -> Option<Receiver<Remote>> {
    let name = socket_name().to_ns_name::<GenericNamespaced>().ok()?;
    let listener = ListenerOptions::new().name(name).create_sync().ok()?;
    let (tx, rx): (Sender<Remote>, Receiver<Remote>) = unbounded();
    std::thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                let mut reader = BufReader::new(conn);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok() {
                    let msg = match line.trim_end().split_once('\t') {
                        Some(("open", p)) => Remote::Open(Some(PathBuf::from(p))),
                        _ => Remote::Open(None),
                    };
                    if tx.send(msg).is_err() {
                        break;
                    }
                }
            }
        })
        .ok()?;
    Some(rx)
}
