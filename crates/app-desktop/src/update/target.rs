//! What has to be replaced to update this installation.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The program itself: portable, or installed by the `.deb` / `.rpm`.
    LinuxBinary,
    /// The AppImage file: the program inside it runs from a read-only mount.
    AppImage,
    /// The whole `.app` folder: its signature covers every file.
    MacApp,
    WindowsBinary,
    /// In a folder that needs an administrator: the installer does it.
    WindowsInstalled,
    /// No package of ours fits (another processor, a build from source on macOS…).
    Unknown,
}

impl Kind {
    pub(super) fn asset_suffix(self) -> Option<&'static str> {
        Some(match self {
            Self::LinuxBinary => "linux-x86_64.tar.gz",
            Self::AppImage => "linux-x86_64.AppImage",
            Self::MacApp => "macos-universal.tar.gz",
            Self::WindowsBinary => "windows-x86_64.exe",
            Self::WindowsInstalled => "windows-x86_64.msi",
            Self::Unknown => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    /// The file or `.app` folder that is replaced.
    pub path: PathBuf,
}

impl Target {
    /// This installation. Decided once, at the start: on Linux the path of the running
    /// program follows it when an update moves it aside.
    pub fn current() -> &'static Self {
        static CURRENT: OnceLock<Target> = OnceLock::new();
        CURRENT.get_or_init(|| {
            let exe = std::env::current_exe().unwrap_or_default();
            let image = std::env::var_os("APPIMAGE").map(PathBuf::from);
            let mount = std::env::var_os("APPDIR").map(PathBuf::from);
            Self::of(&exe, image.as_deref(), mount.as_deref())
        })
    }

    fn of(exe: &Path, image: Option<&Path>, mount: Option<&Path>) -> Self {
        let (kind, path) = if cfg!(target_os = "macos") {
            match exe
                .ancestors()
                .find(|p| p.extension().is_some_and(|e| e == "app"))
            {
                Some(app) => (Kind::MacApp, app),
                None => (Kind::Unknown, exe),
            }
        } else if !cfg!(target_arch = "x86_64") {
            (Kind::Unknown, exe)
        } else if cfg!(windows) {
            let kind = match exe.parent() {
                Some(dir) if !writable(dir) => Kind::WindowsInstalled,
                _ => Kind::WindowsBinary,
            };
            (kind, exe)
        } else {
            match (image, mount) {
                // Both variables are inherited: a program started from another AppImage
                // is not that AppImage.
                (Some(image), Some(mount)) if exe.starts_with(mount) => (Kind::AppImage, image),
                _ => (Kind::LinuxBinary, exe),
            }
        };
        Self {
            kind,
            path: path.to_path_buf(),
        }
    }

    /// The program inside (`path` itself except on macOS).
    pub(super) fn program(&self, root: &Path) -> PathBuf {
        match self.kind {
            Kind::MacApp => root.join("Contents/MacOS/git-herder"),
            _ => root.to_path_buf(),
        }
    }
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".git-herder-write-test-{}", std::process::id()));
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe);
    let ok = made.is_ok();
    drop(made);
    if ok {
        let _ = std::fs::remove_file(&probe);
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn an_appimage_is_replaced_as_a_file() {
        let (image, mount) = (Path::new("/home/u/gh.AppImage"), Path::new("/tmp/.mount_x"));
        let inside = Target::of(&mount.join("usr/bin/git-herder"), Some(image), Some(mount));
        assert_eq!((inside.kind, inside.path.as_path()), (Kind::AppImage, image));
        let other = Target::of(Path::new("/usr/bin/git-herder"), Some(image), Some(mount));
        assert_eq!(other.kind, Kind::LinuxBinary);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_app_is_replaced_whole() {
        let t = Target::of(
            Path::new("/Applications/Git Herder.app/Contents/MacOS/git-herder"),
            None,
            None,
        );
        assert_eq!(t.kind, Kind::MacApp);
        assert_eq!(t.path, Path::new("/Applications/Git Herder.app"));
        assert_eq!(
            Target::of(Path::new("/usr/local/bin/git-herder"), None, None).kind,
            Kind::Unknown
        );
    }

    #[test]
    fn a_missing_folder_is_not_writable() {
        let dir = tempfile::tempdir().unwrap();
        assert!(writable(dir.path()));
        assert!(!writable(&dir.path().join("missing")));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
