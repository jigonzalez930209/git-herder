//! Opening repository files and folders with the system, safely.
//!
//! Repository content is untrusted: a "default app" for `.exe`, `.bat`, `.lnk`, `.desktop`,
//! scripts or an executable file is the program itself. Reveal never opens the file, and
//! opening refuses anything that would run, showing it in its folder instead.
use std::path::Path;

/// Extensions the system would execute (or that launch something) when "opened".
const LAUNCHABLE: &[&str] = &[
    // Windows
    "exe",
    "com",
    "bat",
    "cmd",
    "msi",
    "msp",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "scr",
    "lnk",
    "url",
    "hta",
    "cpl",
    "msc",
    "reg",
    "inf",
    "pif",
    "scf",
    "jar",
    "appref-ms",
    "application",
    "gadget",
    "settingcontent-ms",
    // Linux
    "desktop",
    "appimage",
    "run",
    "bin",
    "sh",
    "bash",
    "zsh",
    "fish",
    "csh",
    "ksh",
    // macOS
    "app",
    "command",
    "tool",
    "terminal",
    "workflow",
    "pkg",
    "mpkg",
    "scpt",
    "applescript",
    // Interpreters registered as openers on many systems
    "py",
    "pyw",
    "pl",
    "rb",
    "php",
];

fn has_launchable_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    LAUNCHABLE.contains(&ext.as_str())
}

/// Spawns `cmd` and reaps it on a background thread so Unix never keeps a zombie.
pub fn spawn_detached(mut cmd: std::process::Command) -> std::io::Result<()> {
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Whether opening `path` with the system's default action could run a program.
pub fn is_launchable(path: &Path) -> bool {
    if has_launchable_ext(path) {
        return true;
    }
    if let Ok(real) = std::fs::canonicalize(path)
        && has_launchable_ext(&real)
    {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = std::fs::metadata(path)
            && m.is_file()
            && m.permissions().mode() & 0o111 != 0
        {
            return true;
        }
    }
    false
}

/// Show `path` in the file manager without opening it: the folder itself, or the file
/// selected in its folder (Windows, macOS) / its folder (Linux).
pub fn reveal(path: &Path) -> std::io::Result<()> {
    if path.is_dir() && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) {
        return open::that_detached(path);
    }
    #[cfg(target_os = "windows")]
    {
        // explorer parses `/select,"<path>"` itself; standard argument quoting breaks it.
        // Windows paths cannot contain `"`.
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("explorer");
        cmd.raw_arg(format!("/select,\"{}\"", path.display()));
        return spawn_detached(cmd);
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg("-R").arg(path);
        return spawn_detached(cmd);
    }
    #[allow(unreachable_code)]
    match path.parent() {
        Some(dir) => open::that_detached(dir),
        None => Ok(()),
    }
}

/// What [`open_file`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    WithDefaultApp,
    /// The file could run a program: shown in its folder instead.
    RevealedInstead,
}

/// Open `path` with its default app, unless that would run it (then reveal it).
pub fn open_file(path: &Path) -> std::io::Result<Opened> {
    if is_launchable(path) {
        reveal(path)?;
        return Ok(Opened::RevealedInstead);
    }
    open::that_detached(path)?;
    Ok(Opened::WithDefaultApp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executables_and_launchers_are_not_opened() {
        for f in [
            "setup.EXE",
            "run.bat",
            "x.lnk",
            "a.desktop",
            "tool.ps1",
            "App.app",
            "s.sh",
            "i.AppImage",
        ] {
            assert!(is_launchable(Path::new(f)), "{f}");
        }
        for f in ["README.md", "main.rs", "logo.png", "notes.txt", "Makefile"] {
            assert!(!is_launchable(Path::new(f)), "{f}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn executable_bit_counts() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("innocent-name");
        std::fs::write(&f, "#!/bin/sh\n").unwrap();
        assert!(!is_launchable(&f));
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_launchable(&f));
    }
}
