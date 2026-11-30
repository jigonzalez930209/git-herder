use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use git_core::{CancelToken, GitCommand, Repo};
use serde::{Deserialize, Serialize};

use crate::AnalyticsError;

/// File name patterns considered "temporary".
pub const TEMP_PATTERNS: &[&str] = &[
    ".tmp",
    ".temp",
    ".log",
    ".swp",
    ".swo",
    ".bak",
    ".orig",
    ".rej",
    "~",
    ".cache",
    ".DS_Store",
    "Thumbs.db",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDbUsage {
    pub packs: u64,
    pub loose: u64,
    pub lfs: u64,
    /// Everything else in `.git` (index, refs, logs, hooks, worktrees, modules...).
    pub other: u64,
    pub loose_count: u64,
    pub pack_count: u64,
}

impl GitDbUsage {
    pub fn total(&self) -> u64 {
        self.packs + self.loose + self.lfs + self.other
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskUsage {
    pub tracked: u64,
    pub tracked_files: u64,
    pub git: GitDbUsage,
    pub ignored: u64,
    pub ignored_files: u64,
    pub untracked: u64,
    pub temporary: u64,
    pub untracked_files: u64,
    /// Heaviest ignored entries (top-level ignored dirs/files), largest first.
    pub top_ignored: Vec<(String, u64)>,
    /// Largest tracked files.
    pub largest_tracked: Vec<(String, u64)>,
    /// Sum of every file walked (must equal the sum of the categories).
    pub total: u64,
}

impl DiskUsage {
    pub fn categories_sum(&self) -> u64 {
        self.tracked + self.git.total() + self.ignored + self.untracked + self.temporary
    }
}

fn is_temp(name: &str) -> bool {
    TEMP_PATTERNS.iter().any(|p| name.ends_with(p)) || name.starts_with(".#")
}

fn ls_files(repo: &Repo, args: &[&str], cancel: &CancelToken) -> Result<Vec<String>, AnalyticsError> {
    let out = repo
        .git
        .run(
            &GitCommand::read(&repo.root).args(["ls-files", "-z"]).args(args),
            cancel,
        )
        .map_err(AnalyticsError::from_git)?;
    Ok(out
        .stdout
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect())
}

/// Size a `.git` directory (or a worktree's common dir).
pub fn analyze_git_dir(dir: &Path, cancel: &CancelToken) -> Result<GitDbUsage, AnalyticsError> {
    let mut u = GitDbUsage::default();
    for (n, entry) in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .enumerate()
    {
        if n % 512 == 0 && cancel.is_cancelled() {
            return Err(AnalyticsError::Cancelled);
        }
        if !entry.file_type().is_file() && !entry.file_type().is_symlink() {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let rel = entry.path().strip_prefix(dir).unwrap_or(entry.path());
        let mut comps = rel.components().map(|c| c.as_os_str().to_string_lossy());
        let first = comps.next().unwrap_or_default();
        let second = comps.next().unwrap_or_default();
        if first == "objects" && second == "pack" {
            u.packs += len;
            if rel.extension().is_some_and(|e| e == "pack") {
                u.pack_count += 1;
            }
        } else if first == "objects" && second.len() == 2 && second.chars().all(|c| c.is_ascii_hexdigit()) {
            u.loose += len;
            u.loose_count += 1;
        } else if first == "lfs" && second == "objects" {
            u.lfs += len;
        } else {
            u.other += len;
        }
    }
    Ok(u)
}

/// Exact disk breakdown of a working tree. Symlinks are never followed.
pub fn analyze_disk(repo: &Repo, cancel: &CancelToken) -> Result<DiskUsage, AnalyticsError> {
    let root = repo.root.clone();
    let tracked: HashSet<String> = ls_files(repo, &["--cached"], cancel)?.into_iter().collect();
    // Submodules / nested gitlinks: everything below them counts as tracked.
    let staged = repo
        .git
        .run(&GitCommand::read(&root).args(["ls-files", "-s", "-z"]), cancel)
        .map_err(AnalyticsError::from_git)?;
    let gitlinks: Vec<String> = staged
        .stdout
        .split(|b| *b == 0)
        .filter_map(|r| {
            let r = String::from_utf8_lossy(r);
            r.starts_with("160000 ")
                .then(|| r.split_once('\t').map(|(_, p)| p.to_owned()))
                .flatten()
        })
        .collect();
    let ignored_entries = ls_files(
        repo,
        &["--others", "--ignored", "--exclude-standard", "--directory"],
        cancel,
    )?;
    let ignored_dirs: HashSet<String> = ignored_entries
        .iter()
        .filter(|e| e.ends_with('/'))
        .map(|e| e.trim_end_matches('/').to_owned())
        .collect();
    let ignored_files: HashSet<String> = ignored_entries
        .iter()
        .filter(|e| !e.ends_with('/'))
        .cloned()
        .collect();

    let mut u = DiskUsage::default();
    let mut ignored_top: HashMap<String, u64> = HashMap::new();
    let mut largest: Vec<(String, u64)> = Vec::new();
    let git_entry = root.join(".git");
    let mut walker = walkdir::WalkDir::new(&root).follow_links(false).into_iter();
    let mut n = 0u64;
    while let Some(entry) = walker.next() {
        n += 1;
        if n.is_multiple_of(512) && cancel.is_cancelled() {
            return Err(AnalyticsError::Cancelled);
        }
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if path == git_entry {
            if entry.file_type().is_dir() {
                walker.skip_current_dir();
                u.git = analyze_git_dir(path, cancel)?;
                u.total += u.git.total();
            } else {
                // worktree / submodule `.git` file: count the file itself as metadata
                let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                u.git.other += len;
                u.total += len;
            }
            continue;
        }
        let rel = rel_path(&root, path);
        if entry.file_type().is_dir() {
            if rel.is_empty() {
                continue;
            }
            if ignored_dirs.contains(&rel) {
                walker.skip_current_dir();
                let (size, files) = dir_size(path, cancel)?;
                u.ignored += size;
                u.ignored_files += files;
                u.total += size;
                *ignored_top.entry(format!("{rel}/")).or_default() += size;
                continue;
            }
            if gitlinks.contains(&rel) {
                walker.skip_current_dir();
                let (size, files) = dir_size(path, cancel)?;
                u.tracked += size;
                u.tracked_files += files;
                u.total += size;
                continue;
            }
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        u.total += len;
        if tracked.contains(&rel) {
            u.tracked += len;
            u.tracked_files += 1;
            largest.push((rel, len));
        } else if ignored_files.contains(&rel) {
            u.ignored += len;
            u.ignored_files += 1;
            *ignored_top.entry(rel).or_default() += len;
        } else {
            u.untracked_files += 1;
            if is_temp(&entry.file_name().to_string_lossy()) {
                u.temporary += len;
            } else {
                u.untracked += len;
            }
        }
    }
    let mut top: Vec<(String, u64)> = ignored_top.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    top.truncate(5);
    u.top_ignored = top;
    largest.sort_by_key(|a| std::cmp::Reverse(a.1));
    largest.truncate(10);
    u.largest_tracked = largest;
    Ok(u)
}

fn rel_path(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let mut s = String::new();
    for (i, c) in rel.components().enumerate() {
        if i > 0 {
            s.push('/');
        }
        s.push_str(&c.as_os_str().to_string_lossy());
    }
    s
}

/// Total size and file count of a directory, never following symlinks.
pub fn dir_size(dir: &Path, cancel: &CancelToken) -> Result<(u64, u64), AnalyticsError> {
    let mut size = 0;
    let mut files = 0;
    for (n, e) in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .enumerate()
    {
        if n % 512 == 0 && cancel.is_cancelled() {
            return Err(AnalyticsError::Cancelled);
        }
        if !e.file_type().is_dir() {
            size += e.metadata().map(|m| m.len()).unwrap_or(0);
            files += 1;
        }
    }
    Ok((size, files))
}

/// Find directories containing `.git` below `root` (for "scan a root directory").
pub fn find_repositories(root: &Path, max_depth: usize, cancel: &CancelToken) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut walker = walkdir::WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter();
    while let Some(Ok(e)) = walker.next() {
        if cancel.is_cancelled() {
            break;
        }
        if !e.file_type().is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy();
        if name == "node_modules" || name == "target" || (name.starts_with('.') && e.depth() > 0) {
            walker.skip_current_dir();
            continue;
        }
        let p = e.path();
        let is_repo = p.join(".git").exists();
        let is_bare = p.join("HEAD").is_file() && p.join("objects").is_dir() && p.join("refs").is_dir();
        if is_repo || is_bare {
            found.push(p.to_path_buf());
            walker.skip_current_dir();
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temp_patterns() {
        assert!(is_temp("a.log") && is_temp("x.swp") && is_temp("file~") && is_temp(".#lock"));
        assert!(!is_temp("main.rs"));
    }
}
