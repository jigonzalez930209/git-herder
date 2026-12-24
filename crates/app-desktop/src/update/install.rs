//! Puts a verified package in place of this installation, keeping the previous one.
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Asset, Kind, Next, Target, safety};
use crate::i18n::{t, tf};

/// Tries a new program before it replaces the old one.
pub type Check<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

/// Installs `package` over `target`; the running program is not affected until it starts
/// again. `check` runs the new program first: nothing is replaced if it does not work.
pub fn install(package: &Path, asset: &Asset, target: &Target, check: Check<'_>) -> Result<Next, String> {
    // Downloaded earlier, maybe by another run: it must still be what was verified.
    if !super::download::matches(package, asset) {
        return Err(t("update.checksum").to_owned());
    }
    if target.kind == Kind::WindowsInstalled {
        return Ok(Next::Installer(package.to_path_buf()));
    }
    // macOS runs an app that was never moved out of the downloads from a read-only copy.
    if target
        .path
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        return Err(t("update.move_app").to_owned());
    }
    let folder = package.parent().unwrap_or(Path::new("."));
    let stage = tempfile::Builder::new()
        .prefix("stage-")
        .tempdir_in(folder)
        .map_err(|e| tf("update.disk", &[&e]))?;
    let new = match target.kind {
        Kind::LinuxBinary | Kind::MacApp => {
            unpack(package, stage.path())?;
            let name = if target.kind == Kind::MacApp {
                "Git Herder.app"
            } else {
                "git-herder"
            };
            find(stage.path(), name).ok_or_else(|| tf("update.bad_manifest", &[&asset.name]))?
        }
        Kind::AppImage | Kind::WindowsBinary => {
            // A copy with its own name: Windows only runs `.exe`, and the package in the
            // cache stays as it was downloaded.
            let copy = stage.path().join(&asset.name);
            fs::copy(package, &copy).map_err(|e| tf("update.disk", &[&e]))?;
            make_executable(&copy);
            copy
        }
        Kind::WindowsInstalled | Kind::Unknown => return Err(t("update.no_package").to_owned()),
    };
    check(&target.program(&new))?;
    match replace(&target.path, &new) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::PermissionDenied && target.kind == Kind::LinuxBinary => {
            as_administrator(&target.path, &new)?;
        }
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            return Err(tf("update.denied", &[&target.path.display()]));
        }
        Err(e) => return Err(tf("update.disk", &[&e])),
    }
    let _ = fs::remove_file(package);
    Ok(Next::Restart(target.clone()))
}

fn unpack(archive: &Path, to: &Path) -> Result<(), String> {
    let out = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(to)
        .output()
        .map_err(|e| tf("update.disk", &[&e]))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(tf("update.disk", &[&String::from_utf8_lossy(&out.stderr).trim()]))
    }
}

/// `name` in `dir` or in one of its folders.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.exists() {
        return Some(direct);
    }
    let folders = fs::read_dir(dir).ok()?.flatten().map(|e| e.path());
    folders.map(|f| f.join(name)).find(|p| p.exists())
}

fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Copies `new` next to `path` and swaps them with two renames, so an interrupted copy
/// never leaves half a program. The old one stays as [`safety::backup_of`].
fn replace(path: &Path, new: &Path) -> std::io::Result<()> {
    let aside = path.with_extension("new");
    let backup = safety::backup_of(path);
    let copied = if new.is_dir() {
        safety::remove(&aside).and_then(|()| copy_app(new, &aside))
    } else {
        fs::copy(new, &aside).map(|_| make_executable(&aside))
    };
    let swapped = copied
        .and_then(|()| safety::remove(&backup))
        .and_then(|()| fs::rename(path, &backup))
        .and_then(|()| {
            fs::rename(&aside, path).inspect_err(|_| {
                let _ = fs::rename(&backup, path);
            })
        });
    if swapped.is_err() {
        let _ = safety::remove(&aside);
    }
    swapped
}

/// `cp -R` keeps the links, permissions and signature of a macOS app.
fn copy_app(from: &Path, to: &Path) -> std::io::Result<()> {
    // `cp` only reports text: find out here whether the folder can be written.
    fs::create_dir(to)?;
    fs::remove_dir(to)?;
    let out = Command::new("cp").arg("-R").arg(from).arg(to).output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ))
    }
}

/// Installed by a system package: the desktop asks for the administrator's password.
fn as_administrator(path: &Path, new: &Path) -> Result<(), String> {
    let status = Command::new("pkexec")
        .args(["install", "-m", "0755", "--"])
        .arg(new)
        .arg(path)
        .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        // Closed the password window.
        Ok(s) if s.code() == Some(126) => Err(t("update.cancelled").to_owned()),
        _ => Err(tf("update.denied", &[&path.display()])),
    }
}

const CLOSE_INHERITED: &str = r#"exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-; exec "$0" "$@""#;

/// Starts what [`install`] left ready. Call it when the window has closed.
pub fn restart(next: &Next) -> Result<(), String> {
    let mut cmd = match next {
        Next::Installer(msi) => {
            let mut c = Command::new("msiexec");
            c.arg("/i").arg(msi).arg("/passive");
            c
        }
        Next::Restart(target) if target.kind == Kind::MacApp => {
            let mut c = Command::new("open");
            c.arg("-n")
                .arg(&target.path)
                .args(["--args", crate::instance::RESTARTED]);
            c
        }
        // An AppImage stays mounted while anyone holds the pipe that this program got from
        // it. Close what was inherited, or the old one lives as long as the new one.
        Next::Restart(target) if target.kind == Kind::AppImage => {
            let mut c = Command::new("sh");
            c.args(["-c", CLOSE_INHERITED])
                .arg(&target.path)
                .arg(crate::instance::RESTARTED);
            c
        }
        Next::Restart(target) => {
            let mut c = Command::new(&target.path);
            c.arg(crate::instance::RESTARTED);
            c
        }
    };
    cmd.spawn()
        .map(drop)
        .map_err(|e| tf("update.restart_failed", &[&e]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_program_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (exe, new) = (dir.path().join("git-herder"), dir.path().join("fresh"));
        fs::write(&exe, "old").unwrap();
        fs::write(&new, "new").unwrap();
        // Twice: the backup of the first time does not get in the way.
        for old in ["old", "new"] {
            replace(&exe, &new).unwrap();
            assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
            assert_eq!(fs::read_to_string(safety::backup_of(&exe)).unwrap(), old);
        }
        assert!(!exe.with_extension("new").exists());
    }

    #[test]
    fn a_failed_copy_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("git-herder");
        fs::write(&exe, "old").unwrap();
        assert!(replace(&exe, &dir.path().join("missing")).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn an_app_folder_is_replaced_whole() {
        let dir = tempfile::tempdir().unwrap();
        let app = |root: &Path, text: &str, extra: bool| {
            fs::create_dir_all(root).unwrap();
            fs::write(root.join("program"), text).unwrap();
            if extra {
                fs::write(root.join("leftover"), "").unwrap();
            }
        };
        let (old, new) = (
            dir.path().join("Git Herder.app"),
            dir.path().join("x/Git Herder.app"),
        );
        app(&old, "old", true);
        app(&new, "new", false);
        replace(&old, &new).unwrap();
        assert_eq!(fs::read_to_string(old.join("program")).unwrap(), "new");
        assert!(!old.join("leftover").exists());
        assert!(dir.path().join("Git Herder.old/leftover").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_restarted_appimage_inherits_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (image, seen) = (dir.path().join("git herder.AppImage"), dir.path().join("seen"));
        // Writes down its argument and whether the pipe of the old one is still open.
        let script =
            "#!/bin/sh\n[ -e /proc/$$/fd/7 ] && s=open || s=closed\necho \"$1 $s\" > \"${0%/*}/seen\"\n";
        fs::write(&image, script).unwrap();
        make_executable(&image);
        let run = |code: &str| {
            let status = Command::new("sh")
                .args(["-c", r#"exec 7>/dev/null; exec sh -c "$0" "$@""#, code])
                .arg(&image)
                .arg(crate::instance::RESTARTED)
                .status();
            assert!(status.unwrap().success());
            fs::read_to_string(&seen).unwrap().trim().to_owned()
        };
        assert_eq!(run(r#"exec "$0" "$@""#), "--restarted open");
        assert_eq!(run(CLOSE_INHERITED), "--restarted closed");
    }
}
