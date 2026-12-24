//! Single-instance behaviour: `git-herder [path]` forwards the path to a running
//! instance over a local socket and exits; otherwise this process becomes the server.
//!
//! Only the same user may talk to the instance. On Unix the socket is a file in a
//! folder only the user can enter (`$XDG_RUNTIME_DIR`, or a private folder under the
//! config directory): an abstract socket has no permissions, so any local user could
//! open repositories in someone else's window or take the name first. On Windows the
//! named pipe's default security already denies write access to other users.
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;

use crossbeam_channel::{Receiver, Sender, unbounded};
use interprocess::local_socket::traits::{ListenerExt as _, Stream as _};
use interprocess::local_socket::{ListenerOptions, Name, Stream};

/// Messages from other invocations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remote {
    /// Focus the window and (optionally) add/activate a repository.
    Open(Option<PathBuf>),
}

/// Argument of the program an update starts: the old window may still be closing.
pub const RESTARTED: &str = "--restarted";

/// Waits until no instance answers (at most ten seconds).
pub fn wait_until_free() {
    for _ in 0..100 {
        if name().is_none_or(|n| Stream::connect(n).is_err()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Longest request accepted (a path plus the verb).
const MAX_LINE: u64 = 8 * 1024;

fn suffix() -> String {
    std::env::var("GIT_HERDER_INSTANCE").unwrap_or_default()
}

#[cfg(unix)]
fn socket_path() -> Option<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    // XDG_RUNTIME_DIR is per user and mode 0700 by specification.
    let dir = match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        Some(d) if d.is_dir() => d.join("git-herder"),
        _ => repo_store::config_dir().join("run"),
    };
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .ok()?;
    // Refuse a folder others can enter (created earlier with other permissions).
    let meta = std::fs::metadata(&dir).ok()?;
    if meta.permissions().mode() & 0o077 != 0 {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    Some(dir.join(format!("instance{}.sock", suffix())))
}

#[cfg(unix)]
fn name() -> Option<Name<'static>> {
    use interprocess::local_socket::{GenericFilePath, ToFsName};
    socket_path()?.to_fs_name::<GenericFilePath>().ok()
}

#[cfg(windows)]
fn name() -> Option<Name<'static>> {
    use interprocess::local_socket::{GenericNamespaced, ToNsName};
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!("git-herder-{user}{}.sock", suffix())
        .to_ns_name::<GenericNamespaced>()
        .ok()
}

/// Try to hand `path` to a running instance. Returns true when it was delivered.
pub fn forward(path: Option<&PathBuf>) -> bool {
    let Some(name) = name() else { return false };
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
    let name = name()?;
    // A socket file left by a crashed instance: nobody answers on it, so replace it.
    #[cfg(unix)]
    if let Some(p) = socket_path()
        && p.exists()
        && Stream::connect(name.clone()).is_err()
    {
        let _ = std::fs::remove_file(&p);
    }
    let listener = ListenerOptions::new().name(name).create_sync().ok()?;
    let (tx, rx): (Sender<Remote>, Receiver<Remote>) = unbounded();
    std::thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                let mut reader = BufReader::new(conn.take(MAX_LINE));
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok()
                    && let Some(msg) = parse(&line)
                    && tx.send(msg).is_err()
                {
                    break;
                }
            }
        })
        .ok()?;
    Some(rx)
}

/// `open\t<path>` or `focus`; anything else is ignored.
fn parse(line: &str) -> Option<Remote> {
    match line.trim_end_matches(['\n', '\r']).split_once('\t') {
        Some(("open", p)) if !p.is_empty() => Some(Remote::Open(Some(PathBuf::from(p)))),
        None if line.trim() == "focus" => Some(Remote::Open(None)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_requests_are_accepted() {
        assert_eq!(parse("focus\n"), Some(Remote::Open(None)));
        assert_eq!(parse("open\t/a b\n"), Some(Remote::Open(Some("/a b".into()))));
        assert_eq!(parse("open\t\n"), None);
        assert_eq!(parse("rm -rf /\n"), None);
    }

    #[test]
    fn a_second_launch_reaches_the_first() {
        // A private instance name for this test run.
        #[allow(unsafe_code)]
        unsafe {
            std::env::set_var("GIT_HERDER_INSTANCE", format!("-test-{}", std::process::id()))
        };
        let rx = serve().expect("serve");
        let path = PathBuf::from("/some/repo");
        assert!(forward(Some(&path)));
        let got = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("delivered");
        assert_eq!(got, Remote::Open(Some(path)));
    }

    #[cfg(unix)]
    #[test]
    fn socket_folder_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let p = socket_path().expect("socket path");
        let mode = std::fs::metadata(p.parent().unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "folder mode {mode:o}");
    }
}
