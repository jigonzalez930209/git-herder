//! Phase 5 gate: PTY lifecycle (spawn, write, ANSI output, resize, clean termination).
#![cfg(unix)]
use std::time::Duration;

use term_pty::{Color, Terminal, TerminalConfig};

fn process_exists(pid: u32) -> bool {
    // A zombie still has /proc/<pid>; check its state too.
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(s) => !s.split(") ").nth(1).is_some_and(|rest| rest.starts_with('Z')),
        Err(_) => false,
    }
}

#[test]
fn spawn_write_read_resize_and_terminate() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = TerminalConfig::command("/bin/sh", &[], dir.path());
    cfg.env.push(("PS1".into(), "$ ".into()));
    let t = Terminal::spawn(cfg).unwrap();
    let pid = t.pid().unwrap();
    assert!(t.is_alive());
    t.write(b"printf '\\033[1;31mRED\\033[0m \\033[38;2;1;2;3mRGB\\033[0m\\n'; pwd\n")
        .unwrap();
    assert!(t.wait_for("RGB", Duration::from_secs(5)), "{}", t.contents());
    let canonical = std::fs::canonicalize(dir.path()).unwrap();
    assert!(
        t.wait_for(canonical.to_str().unwrap(), Duration::from_secs(5)),
        "cwd is the project root: {}",
        t.contents()
    );
    let snap = t.snapshot();
    let spans: Vec<_> = snap.rows.iter().flatten().collect();
    assert!(
        spans
            .iter()
            .any(|s| s.text.contains("RED") && s.bold && s.fg == Color::Indexed(1)),
        "{spans:?}"
    );
    assert!(
        spans
            .iter()
            .any(|s| s.text.contains("RGB") && s.fg == Color::Rgb(1, 2, 3))
    );
    t.resize(40, 120).unwrap();
    t.write(b"stty size\n").unwrap();
    assert!(t.wait_for("40 120", Duration::from_secs(5)), "{}", t.contents());
    // a long-running child of the shell
    t.write(b"sleep 1000 &\n").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    drop(t);
    std::thread::sleep(Duration::from_millis(100));
    assert!(!process_exists(pid), "shell {pid} still alive or zombie");
}

#[test]
fn exit_is_detected_and_many_sessions_leave_no_zombies() {
    let dir = tempfile::tempdir().unwrap();
    let mut pids = Vec::new();
    for _ in 0..10 {
        let t = Terminal::spawn(TerminalConfig::command(
            "/bin/sh",
            &["-c", "echo done; exit 3"],
            dir.path(),
        ))
        .unwrap();
        pids.push(t.pid().unwrap());
        assert!(t.wait_for("done", Duration::from_secs(5)));
        let start = std::time::Instant::now();
        while t.is_alive() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!t.is_alive());
        assert_eq!(t.exit_code(), Some(3));
    }
    for _ in 0..5 {
        let t = Terminal::spawn(TerminalConfig::command("/bin/sh", &[], dir.path())).unwrap();
        pids.push(t.pid().unwrap());
    }
    std::thread::sleep(Duration::from_millis(100));
    for p in pids {
        assert!(!process_exists(p), "{p} left behind");
    }
}

#[test]
fn bracketed_paste_and_scrollback() {
    let dir = tempfile::tempdir().unwrap();
    let t = Terminal::spawn(TerminalConfig::command("/bin/sh", &[], dir.path())).unwrap();
    t.write(b"i=0; while [ $i -lt 100 ]; do echo line$i; i=$((i+1)); done\n")
        .unwrap();
    assert!(t.wait_for("line99", Duration::from_secs(5)));
    t.set_scrollback(50);
    let snap = t.snapshot();
    assert!(snap.scrollback_offset > 0);
    assert!(!snap.text().contains("line99"));
    t.set_scrollback(0);
    t.paste("echo pasted\n").unwrap();
    assert!(t.wait_for("pasted", Duration::from_secs(5)));
}
