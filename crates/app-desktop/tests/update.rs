//! An update from the manifest to the replaced program, against a server on this
//! computer and with the package each system gets.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use git_herder::update::{self, Kind, Next, Progress, Target};
use sha2::{Digest, Sha256};

/// Serves `files` (path, contents) until the test ends.
fn serve(files: Vec<(String, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0u8; 4096];
            let n = stream.read(&mut request).unwrap_or(0);
            let request = String::from_utf8_lossy(&request[..n]).into_owned();
            let path = request.split_whitespace().nth(1).unwrap_or("/");
            let (status, body) = match files.iter().find(|(p, _)| p == path) {
                Some((_, body)) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", &[][..]),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream
                .write_all(head.as_bytes())
                .and_then(|()| stream.write_all(body));
        }
    });
    base
}

struct Setup {
    dir: tempfile::TempDir,
    target: Target,
    package: Vec<u8>,
    name: &'static str,
}

const INSIDE: &str = "Contents/MacOS/git-herder";

/// An installation of an "old" program and the package of a "new" one.
fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: PathBuf, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let (installed, stage) = (dir.path().join("installed"), dir.path().join("stage"));
    let (kind, path, name) = if cfg!(target_os = "macos") {
        let app = installed.join("Git Herder.app");
        write(app.join(INSIDE), "old");
        write(stage.join("Git Herder.app").join(INSIDE), "new");
        (Kind::MacApp, app, "git-herder-v9.9.9-macos-universal.tar.gz")
    } else if cfg!(windows) {
        let exe = installed.join("git-herder.exe");
        write(exe.clone(), "old");
        write(stage.join("package"), "new");
        (Kind::WindowsBinary, exe, "git-herder-v9.9.9-windows-x86_64.exe")
    } else {
        let exe = installed.join("git-herder");
        write(exe.clone(), "old");
        write(stage.join("git-herder-v9.9.9-linux-x86_64/git-herder"), "new");
        (Kind::LinuxBinary, exe, "git-herder-v9.9.9-linux-x86_64.tar.gz")
    };
    let package = if cfg!(windows) {
        stage.join("package")
    } else {
        let archive = dir.path().join("package.tar.gz");
        let ok = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&stage)
            .arg(".")
            .status()
            .unwrap()
            .success();
        assert!(ok);
        archive
    };
    Setup {
        target: Target { kind, path },
        package: std::fs::read(package).unwrap(),
        name,
        dir,
    }
}

impl Setup {
    fn program(&self, root: &Path) -> String {
        let file = if self.target.kind == Kind::MacApp {
            root.join(INSIDE)
        } else {
            root.to_path_buf()
        };
        std::fs::read_to_string(file).unwrap()
    }

    /// The address of a manifest that promises `digest` for the package.
    fn publish(&self, digest: &str) -> String {
        let manifest = serde_json::json!({
            "version": "9.9.9",
            "assets": [{ "name": self.name, "url": self.name, "sha256": digest, "size": self.package.len() }],
        });
        let base = serve(vec![
            ("/latest.json".into(), manifest.to_string().into_bytes()),
            (format!("/{}", self.name), self.package.clone()),
        ]);
        format!("{base}/latest.json")
    }

    fn digest(&self) -> String {
        Sha256::digest(&self.package)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn fetch(&self, url: &str) -> (update::Asset, Result<PathBuf, String>) {
        let manifest = update::check(url, "0.1.0").unwrap().expect("something newer");
        assert_eq!(manifest.version, "9.9.9");
        let asset = update::select_asset(&manifest, &self.target).expect("a package for this system");
        let waker: update::Waker = Arc::new(|| {});
        let cache = self.dir.path().join("cache");
        let got = update::download(url, &asset, &cache, &Progress::default(), &waker);
        (asset, got)
    }
}

#[test]
fn an_update_replaces_the_program_and_can_be_undone() {
    let s = setup();
    let url = s.publish(&s.digest());
    assert!(
        update::check(&url, "9.9.9").unwrap().is_none(),
        "already up to date"
    );
    let (asset, package) = s.fetch(&url);
    let package = package.unwrap();
    assert_eq!(
        update::cached(package.parent().unwrap(), &asset).as_ref(),
        Some(&package)
    );

    // A program that does not run changes nothing.
    let refused = update::install(&package, &asset, &s.target, &|_| Err("broken".into()));
    assert_eq!(refused, Err("broken".into()));
    assert_eq!(s.program(&s.target.path), "old");

    let next = update::install(&package, &asset, &s.target, &|new| {
        assert_eq!(std::fs::read_to_string(new).unwrap(), "new");
        Ok(())
    });
    assert_eq!(next, Ok(Next::Restart(s.target.clone())));
    assert_eq!(s.program(&s.target.path), "new");
    assert_eq!(
        std::fs::read_dir(package.parent().unwrap()).unwrap().count(),
        0,
        "cache left clean"
    );

    update::safety::rollback(&s.target.path).unwrap();
    assert_eq!(s.program(&s.target.path), "old");
}

#[test]
fn a_package_that_is_not_the_published_one_is_refused() {
    let s = setup();
    let (asset, got) = s.fetch(&s.publish(&"0".repeat(64)));
    assert!(got.is_err());
    let cache = s.dir.path().join("cache");
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 0, "nothing is kept");

    // Changed in the cache after it was verified.
    let changed = cache.join(&asset.name);
    std::fs::write(&changed, "something else").unwrap();
    assert!(update::cached(&cache, &asset).is_none());
    assert!(update::install(&changed, &asset, &s.target, &|_| Ok(())).is_err());
    assert_eq!(s.program(&s.target.path), "old");
}

#[test]
fn a_missing_manifest_is_an_error_not_an_update() {
    let base = serve(Vec::new());
    assert!(update::check(&format!("{base}/latest.json"), "0.1.0").is_err());
}

/// The installer of Windows runs once the application has closed: nothing is replaced.
#[test]
fn an_installed_windows_program_is_left_to_the_installer() {
    let mut s = setup();
    let (asset, package) = s.fetch(&s.publish(&s.digest()));
    let package = package.unwrap();
    let before = s.target.kind;
    s.target.kind = Kind::WindowsInstalled;
    let next = update::install(&package, &asset, &s.target, &|_| Ok(()));
    assert_eq!(next, Ok(Next::Installer(package.clone())));
    assert!(package.exists());
    s.target.kind = before;
    assert_eq!(s.program(&s.target.path), "old");
}
