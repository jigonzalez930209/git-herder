//! What keeps an update from leaving anyone without Git Herder: the signature of the
//! manifest, a trial run of the new program before it replaces the old one, and the way
//! back when the new one does not start.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::i18n::{t, tf};

/// Ed25519 public key of the releases, in hexadecimal. Anything else = releases are not
/// signed yet. Made by `scripts/update-key.sh`.
const RELEASE_KEY: &str = include_str!("../../../../packaging/update-key.pub");

const MARKER: &str = "update-pending";
/// Starts that may fail before going back.
const TRIES: u32 = 2;

/// The key the manifest must be signed with, if releases are signed.
pub(super) fn release_key() -> Option<Vec<u8>> {
    from_hex(RELEASE_KEY).filter(|k| k.len() == 32)
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// Checks the signature (hexadecimal) of a manifest.
pub(super) fn verify_signature(manifest: &str, signature: &str, key: &[u8]) -> Result<(), String> {
    let bad = || t("update.unsigned").to_owned();
    let signature = from_hex(signature).ok_or_else(bad)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(manifest.as_bytes(), &signature)
        .map_err(|_| bad())
}

/// Runs a new program with `--version`: a broken download or one for another system
/// fails here, before anything is replaced.
pub fn probe(program: &Path) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = match proc_tree::Tree::spawn(&mut cmd) {
        Ok(child) => child,
        // Folders where nothing may run (`noexec`): it cannot be tried there.
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Ok(()),
        Err(e) => return Err(tf("update.does_not_run", &[&e])),
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(s)) => return Err(tf("update.does_not_run", &[&s])),
            Ok(None) if start.elapsed() < Duration::from_secs(20) => {
                std::thread::sleep(Duration::from_millis(30));
            }
            _ => {
                child.kill_all();
                return Err(tf("update.does_not_run", &[&"20 s"]));
            }
        }
    }
}

/// Where the replaced program is kept.
pub fn backup_of(path: &Path) -> PathBuf {
    path.with_extension("old")
}

/// Removes a file or folder; nothing there is fine.
pub(super) fn remove(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Puts the previous program back; the current one takes its place as the backup.
pub fn rollback(path: &Path) -> Result<(), String> {
    let (backup, aside) = (backup_of(path), path.with_extension("new"));
    if !backup.exists() {
        return Err(t("update.no_backup").to_owned());
    }
    let swap = || {
        remove(&aside)?;
        fs::rename(path, &aside)?;
        fs::rename(&backup, path).inspect_err(|_| {
            let _ = fs::rename(&aside, path);
        })?;
        fs::rename(&aside, &backup)
    };
    swap().map_err(|e| tf("update.rollback_failed", &[&e]))
}

/// Notes in the settings folder that a new version has not started yet.
pub fn note_installed(dir: &Path) {
    if let Err(e) = fs::write(dir.join(MARKER), "0") {
        tracing::warn!("update: cannot note the installation: {e}");
    }
}

/// Counts a start after an update. True when the new version failed to start before and
/// the previous one was put back: start that instead.
pub fn on_start(dir: &Path, path: &Path) -> bool {
    let marker = dir.join(MARKER);
    let Ok(text) = fs::read_to_string(&marker) else {
        return false;
    };
    let failed: u32 = text.trim().parse().unwrap_or(0);
    if failed < TRIES {
        let _ = fs::write(&marker, (failed + 1).to_string());
        return false;
    }
    let _ = fs::remove_file(&marker);
    rollback(path)
        .inspect_err(|e| tracing::error!("update: {e}"))
        .is_ok()
}

/// The window is up, or was closed as usual: the new version works.
pub fn started_well(dir: &Path) {
    let _ = fs::remove_file(dir.join(MARKER));
}

#[cfg(test)]
mod tests {
    use ring::signature::KeyPair as _;

    use super::*;

    #[test]
    fn only_the_right_key_signs() {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let signature: String = pair
            .sign(b"{}")
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let key = pair.public_key().as_ref();
        assert!(verify_signature("{}", &signature, key).is_ok());
        assert!(verify_signature("{ }", &signature, key).is_err());
        assert!(verify_signature("{}", &signature, &[1; 32]).is_err());
        assert!(verify_signature("{}", "", key).is_err());
        assert!(from_hex("zz").is_none() && from_hex("añb").is_none());
        // Either no key yet, or a real one: a damaged file would switch signatures off.
        assert!(RELEASE_KEY.trim() == "unsigned" || release_key().is_some());
    }

    #[test]
    fn goes_back_after_failed_starts() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("git-herder");
        fs::write(&exe, "new").unwrap();
        fs::write(backup_of(&exe), "previous").unwrap();
        assert!(!on_start(dir.path(), &exe), "no update pending");
        note_installed(dir.path());
        assert!(!on_start(dir.path(), &exe));
        assert!(!on_start(dir.path(), &exe));
        assert!(on_start(dir.path(), &exe));
        assert_eq!(fs::read_to_string(&exe).unwrap(), "previous");
        assert_eq!(fs::read_to_string(backup_of(&exe)).unwrap(), "new");
        assert!(!on_start(dir.path(), &exe), "only once");
        note_installed(dir.path());
        started_well(dir.path());
        assert!(!on_start(dir.path(), &exe));
        fs::remove_file(backup_of(&exe)).unwrap();
        assert!(rollback(&exe).is_err());
        assert!(exe.is_file());
    }

    #[test]
    fn a_program_that_does_not_run_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join(if cfg!(windows) { "bad.exe" } else { "bad" });
        fs::write(&bad, [0u8; 64]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&bad, fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(probe(&bad).is_err());
        assert!(probe(&dir.path().join("missing")).is_err());
    }
}
