//! Automatic updates: the manifest (`latest.json`) of the newest GitHub release, a
//! download checked by its SHA-256, and a replacement of the running program that can be
//! undone. The same process as Ferret, with this application's packages.
mod download;
mod github;
mod install;
pub mod safety;
mod target;
pub mod ui;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use serde::{Deserialize, Serialize};

pub use download::{Progress, cached, download};
pub use github::{DEFAULT_MANIFEST_URL, fetch_manifest_for};
pub use install::{install, restart};
pub use target::{Kind, Target};

/// One package of a release.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// SHA-256 in hexadecimal (64 characters).
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

/// `latest.json`, published with each release once every package is there.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub assets: Vec<Asset>,
}

/// What to start once the window has closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// The updated program.
    Restart(Target),
    /// The Windows installer (it cannot replace a program in use).
    Installer(PathBuf),
}

/// Wakes the interface when a worker has news.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Runs `work` on its own thread; its result arrives through the channel.
pub fn spawn<T: Send + 'static>(waker: Waker, work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
        waker();
    });
    rx
}

/// The manifest at `url` when it offers something newer than `current`.
pub fn check(url: &str, current: &str) -> Result<Option<Manifest>, String> {
    let m = fetch_manifest_for(url, current)?;
    Ok(is_offered(&m.version, current).then_some(m))
}

/// The package that updates `target`.
pub fn select_asset(manifest: &Manifest, target: &Target) -> Option<Asset> {
    let suffix = target.kind.asset_suffix()?;
    manifest.assets.iter().find(|a| a.name.ends_with(suffix)).cloned()
}

type Version = (u64, u64, u64, Option<Vec<String>>);

/// Parse `1.2.3` / `1.0.0-rc.1` into a comparable tuple. Pre-releases sort before releases.
pub fn parse_version(v: &str) -> Option<Version> {
    let v = v.trim().trim_start_matches('v');
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p.split('.').map(str::to_owned).collect())),
        None => (v, None),
    };
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next()??, it.next()??, pre))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_version(candidate), parse_version(current)) else {
        return false;
    };
    if (a.0, a.1, a.2) != (b.0, b.1, b.2) {
        return (a.0, a.1, a.2) > (b.0, b.1, b.2);
    }
    match (&a.3, &b.3) {
        (None, Some(_)) => true,
        (Some(_), None) | (None, None) => false,
        (Some(x), Some(y)) => {
            for (p, q) in x.iter().zip(y) {
                let ord = match (p.parse::<u64>(), q.parse::<u64>()) {
                    (Ok(m), Ok(n)) => m.cmp(&n),
                    _ => p.cmp(q),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord == std::cmp::Ordering::Greater;
                }
            }
            x.len() > y.len()
        }
    }
}

fn is_prerelease(v: &str) -> bool {
    parse_version(v).is_some_and(|v| v.3.is_some())
}

/// Newer, and a pre-release only for who already runs one.
pub fn is_offered(offered: &str, current: &str) -> bool {
    is_newer(offered, current) && (is_prerelease(current) || !is_prerelease(offered))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering() {
        assert!(is_newer("1.0.0", "1.0.0-rc.1"));
        assert!(is_newer("1.0.0-rc.2", "1.0.0-rc.1"));
        assert!(is_newer("v1.0.0-rc.10", "1.0.0-rc.9"));
        assert!(!is_newer("0.9.0", "1.0.0-rc.1"));
        assert!(!is_newer("1.0.0-rc.1", "1.0.0-rc.1"));
        assert!(!is_newer("nonsense", "1.0.0"));
        assert!(is_offered("1.1.0", "1.0.0"));
        assert!(!is_offered("1.1.0-rc.1", "1.0.0"));
        assert!(is_offered("1.1.0-rc.2", "1.1.0-rc.1"));
    }

    /// The names the Release workflow gives the packages.
    #[test]
    fn each_installation_gets_its_own_package() {
        let names = [
            "git-herder-0.3.0-1.x86_64.rpm",
            "git-herder-v0.3.0-linux-x86_64.AppImage",
            "git-herder-v0.3.0-linux-x86_64.tar.gz",
            "git-herder-v0.3.0-macos-universal.dmg",
            "git-herder-v0.3.0-macos-universal.tar.gz",
            "git-herder-v0.3.0-windows-x86_64.exe",
            "git-herder-v0.3.0-windows-x86_64.msi",
            "git-herder_0.3.0-1_amd64.deb",
        ];
        let m = Manifest {
            version: "0.3.0".into(),
            notes: String::new(),
            assets: names
                .iter()
                .map(|n| Asset {
                    name: (*n).into(),
                    url: String::new(),
                    sha256: String::new(),
                    size: 0,
                })
                .collect(),
        };
        let pick = |kind| {
            let target = Target {
                kind,
                path: PathBuf::new(),
            };
            select_asset(&m, &target).map(|a| a.name)
        };
        assert_eq!(pick(Kind::AppImage).as_deref(), Some(names[1]));
        assert_eq!(pick(Kind::LinuxBinary).as_deref(), Some(names[2]));
        assert_eq!(pick(Kind::MacApp).as_deref(), Some(names[4]));
        assert_eq!(pick(Kind::WindowsBinary).as_deref(), Some(names[5]));
        assert_eq!(pick(Kind::WindowsInstalled).as_deref(), Some(names[6]));
        assert_eq!(pick(Kind::Unknown), None);
    }
}
