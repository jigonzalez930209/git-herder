//! Selective file watching with debounce. Events inside heavy folders are ignored;
//! `.git/HEAD`, `.git/refs`, `.git/index` changes request a full refresh. When the OS
//! watcher cannot be created (e.g. inotify limits), the repo falls back to polling.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, unbounded};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use repo_store::ProjectId;

const IGNORED: &[&str] = &[
    "/.git/objects/",
    "/.git/logs/",
    "/node_modules/",
    "/target/",
    "/.venv/",
    "/__pycache__/",
    "/dist/",
    "/build/",
    "/.gradle/",
    "/.next/",
    "/.cache/",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Only working-tree files changed: refresh status.
    WorkTree,
    /// Refs, HEAD or index changed (external Git activity): refresh everything.
    Git,
}

pub struct RepoWatcher {
    watcher: Option<RecommendedWatcher>,
    rx: Receiver<PathBuf>,
    roots: Vec<(ProjectId, PathBuf)>,
    pending: HashMap<ProjectId, (Change, Instant)>,
    polling: Vec<ProjectId>,
    pub debounce: Duration,
}

/// Classify a changed path relative to its repository root.
pub fn classify(root: &Path, path: &Path) -> Option<Change> {
    let rel = path.strip_prefix(root).ok()?;
    let s = format!("/{}", rel.to_string_lossy().replace('\\', "/"));
    if s.starts_with("/.git/") || s == "/.git" {
        let interesting = s == "/.git/HEAD"
            || s.starts_with("/.git/refs/")
            || s == "/.git/index"
            || s == "/.git/packed-refs"
            || s == "/.git/MERGE_HEAD"
            || s.starts_with("/.git/rebase-")
            || s == "/.git/FETCH_HEAD"
            || s == "/.git/CHERRY_PICK_HEAD";
        return interesting.then_some(Change::Git);
    }
    if IGNORED.iter().any(|i| s.contains(i)) || s.ends_with(".lock") {
        return None;
    }
    Some(Change::WorkTree)
}

impl RepoWatcher {
    pub fn new(debounce: Duration) -> Self {
        let (tx, rx) = unbounded();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            // Reads (open / close-without-write) are reported as `Access` on Linux; our own
            // read-only Git commands would otherwise re-trigger refreshes forever.
            if let Ok(ev) = res
                && !matches!(ev.kind, notify::EventKind::Access(_))
            {
                for p in ev.paths {
                    let _ = tx.send(p);
                }
            }
        })
        .ok();
        Self {
            watcher,
            rx,
            roots: Vec::new(),
            pending: HashMap::new(),
            polling: Vec::new(),
            debounce,
        }
    }

    /// Start watching (idempotent). Returns false when falling back to polling.
    pub fn watch(&mut self, id: ProjectId, root: &Path) -> bool {
        if self.roots.iter().any(|(i, _)| *i == id) {
            return !self.polling.contains(&id);
        }
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        self.roots.push((id, root.clone()));
        let ok = self
            .watcher
            .as_mut()
            .is_some_and(|w| w.watch(&root, RecursiveMode::Recursive).is_ok());
        if !ok {
            tracing::warn!(root = %root.display(), "file watcher unavailable; polling instead");
            self.polling.push(id);
        }
        ok
    }

    pub fn unwatch(&mut self, id: ProjectId) {
        if let Some(pos) = self.roots.iter().position(|(i, _)| *i == id) {
            let (_, root) = self.roots.remove(pos);
            if let Some(w) = self.watcher.as_mut() {
                let _ = w.unwatch(&root);
            }
        }
        self.polling.retain(|p| *p != id);
        self.pending.remove(&id);
    }

    pub fn polling(&self) -> &[ProjectId] {
        &self.polling
    }

    /// Drain events and return the repositories whose debounce window elapsed.
    pub fn poll(&mut self) -> Vec<(ProjectId, Change)> {
        let now = Instant::now();
        for path in self.rx.try_iter().take(100_000) {
            let Some((id, root)) = self
                .roots
                .iter()
                .filter(|(_, r)| path.starts_with(r))
                .max_by_key(|(_, r)| r.as_os_str().len())
            else {
                continue;
            };
            if let Some(change) = classify(root, &path) {
                let e = self.pending.entry(*id).or_insert((change, now));
                if change == Change::Git {
                    e.0 = Change::Git;
                }
                e.1 = now;
            }
        }
        let ready: Vec<(ProjectId, Change)> = self
            .pending
            .iter()
            .filter(|(_, (_, t))| now.duration_since(*t) >= self.debounce)
            .map(|(id, (c, _))| (*id, *c))
            .collect();
        for (id, _) in &ready {
            self.pending.remove(id);
        }
        ready
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classification() {
        let r = Path::new("/r");
        assert_eq!(classify(r, Path::new("/r/src/a.rs")), Some(Change::WorkTree));
        assert_eq!(classify(r, Path::new("/r/.git/HEAD")), Some(Change::Git));
        assert_eq!(
            classify(r, Path::new("/r/.git/refs/heads/main")),
            Some(Change::Git)
        );
        assert_eq!(classify(r, Path::new("/r/.git/objects/ab/cd")), None);
        assert_eq!(classify(r, Path::new("/r/target/debug/x")), None);
        assert_eq!(classify(r, Path::new("/r/web/node_modules/x/y.js")), None);
        assert_eq!(classify(r, Path::new("/r/.git/index.lock")), None);
    }

    #[test]
    fn debounces_bursts_into_one_refresh() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git/refs")).unwrap();
        let mut w = RepoWatcher::new(Duration::from_millis(150));
        assert!(w.watch(1, dir.path()));
        for i in 0..200 {
            std::fs::write(dir.path().join(format!("f{i}.txt")), "x").unwrap();
        }
        let start = Instant::now();
        let mut got = Vec::new();
        while start.elapsed() < Duration::from_secs(3) && got.is_empty() {
            got = w.poll();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(got, vec![(1, Change::WorkTree)]);
        std::fs::write(dir.path().join(".git/HEAD"), "ref: refs/heads/x").unwrap();
        let start = Instant::now();
        got.clear();
        while start.elapsed() < Duration::from_secs(3) && got.is_empty() {
            got = w.poll();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(got, vec![(1, Change::Git)]);
    }
}
