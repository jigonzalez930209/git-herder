//! Downloads a package to the cache folder; it only gets its name once its SHA-256 matches.
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::github::{USER_AGENT, http_error, http_status, validate_url};
use super::{Asset, Waker};
use crate::i18n::{t, tf};

const MAX_BYTES: u64 = 256 * 1024 * 1024;

/// How far a download is, readable from the interface.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    /// Set when the dialog no longer wants it.
    pub cancelled: AtomicBool,
}

impl Progress {
    /// (bytes received, total or 0 when unknown).
    pub fn get(&self) -> (u64, u64) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn valid_digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `path` is the package the manifest describes.
pub(super) fn matches(path: &Path, asset: &Asset) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let (mut hasher, mut buf) = (Sha256::new(), vec![0u8; 64 * 1024]);
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    valid_digest(&asset.sha256) && hex(&hasher.finalize()).eq_ignore_ascii_case(&asset.sha256)
}

/// Its place in the cache; the name comes from the network, so only its last part counts.
fn place(cache: &Path, asset: &Asset) -> Result<PathBuf, String> {
    Path::new(&asset.name)
        .file_name()
        .filter(|n| Path::new(n) == Path::new(&asset.name))
        .map(|n| cache.join(n))
        .ok_or_else(|| tf("update.bad_manifest", &[&asset.name]))
}

/// The package, if an earlier run already downloaded it.
pub fn cached(cache: &Path, asset: &Asset) -> Option<PathBuf> {
    place(cache, asset).ok().filter(|p| matches(p, asset))
}

/// Downloads `asset` into `cache` (or returns the copy already there).
pub fn download(
    manifest_url: &str,
    asset: &Asset,
    cache: &Path,
    progress: &Progress,
    waker: &Waker,
) -> Result<PathBuf, String> {
    let path = place(cache, asset)?;
    if !valid_digest(&asset.sha256) {
        return Err(tf("update.bad_manifest", &[&"sha256"]));
    }
    if matches(&path, asset) {
        return Ok(path);
    }
    let url = absolute(manifest_url, &asset.url);
    validate_url(&url)?;
    let agent = ureq::config::Config::builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let response = agent
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| http_error(&e))?;
    http_status(response.status().as_u16())?;
    let body = response.into_body();
    progress
        .total
        .store(body.content_length().unwrap_or(asset.size), Ordering::Relaxed);

    let disk = |e: std::io::Error| tf("update.disk", &[&e]);
    fs::create_dir_all(cache).map_err(disk)?;
    // A temporary file that removes itself on every way out.
    let mut part = tempfile::Builder::new()
        .prefix("download-")
        .tempfile_in(cache)
        .map_err(disk)?;
    let mut reader = body.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let (mut done, mut woke) = (0u64, Instant::now());
    loop {
        if progress.cancelled.load(Ordering::Relaxed) {
            return Err(t("update.cancelled").to_owned());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|_| t("update.interrupted").to_owned())?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > MAX_BYTES {
            return Err(tf("update.bad_manifest", &[&asset.name]));
        }
        part.write_all(&buf[..n]).map_err(disk)?;
        hasher.update(&buf[..n]);
        progress.done.store(done, Ordering::Relaxed);
        if woke.elapsed() >= Duration::from_millis(50) {
            waker();
            woke = Instant::now();
        }
    }
    part.flush().map_err(disk)?;
    if !hex(&hasher.finalize()).eq_ignore_ascii_case(&asset.sha256) {
        return Err(t("update.checksum").to_owned());
    }
    part.persist(&path).map_err(|e| disk(e.error))?;
    Ok(path)
}

fn absolute(manifest_url: &str, url: &str) -> String {
    if url.contains("://") {
        return url.to_owned();
    }
    let base = manifest_url.rsplit_once('/').map_or(manifest_url, |(b, _)| b);
    format!("{base}/{}", url.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_leave_the_cache() {
        let asset = |name: &str| Asset {
            name: name.into(),
            url: String::new(),
            sha256: String::new(),
            size: 0,
        };
        let cache = Path::new("cache");
        assert_eq!(place(cache, &asset("a.tar.gz")).unwrap(), cache.join("a.tar.gz"));
        for bad in ["../a", "/etc/a", "x/a", "..", ""] {
            assert!(place(cache, &asset(bad)).is_err(), "{bad}");
        }
    }
}
