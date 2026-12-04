//! Random file histories for the diff readers: every commit changes the tree in ways
//! that exercise Git's diff rules — renames (exact, similar, same basename elsewhere),
//! identical copies, mode changes, symbolic links, type changes, a file replaced by a
//! directory, binary files, missing final newline, CRLF, empty files, names with
//! spaces / quotes / non-ASCII, and many function-like lines for the `@@` context.
//! The final state also has staged, unstaged and untracked changes.
use std::collections::BTreeMap;
use std::path::Path;

use super::random::{Rng, git};

const LINES: [&str; 16] = [
    "fn alpha() {",
    "fn beta(x: u32) -> u32 {",
    "    let y = x + 1;",
    "    y * 2",
    "}",
    "",
    "    if x > 3 {",
    "        return;",
    "    }",
    "class Thing:",
    "    def method(self):",
    "_private = 1",
    "$var = 2",
    "// comment",
    "\tindented with tab",
    "#[derive(Debug)]",
];

const NAMES: [&str; 14] = [
    "a.txt",
    "b.rs",
    "src/lib.rs",
    "src/main.rs",
    "docs/a.txt",
    "deep/er/x.py",
    "sp ace.txt",
    #[cfg(unix)]
    "q\"uote.txt",
    #[cfg(not(unix))]
    "q'uote.txt",
    "ünï.txt",
    "bin.dat",
    "empty",
    "script.sh",
    "lib.rs",
    "x/y/z.c",
];

#[derive(Clone)]
struct File {
    data: Vec<u8>,
    exec: bool,
    link: bool,
}

fn text(rng: &mut Rng, n: usize) -> Vec<u8> {
    let mut s = String::new();
    for _ in 0..n {
        if rng.below(6) == 0 {
            s.push_str(&format!("unique line {}\n", rng.below(100_000)));
        } else {
            s.push_str(LINES[rng.below(LINES.len())]);
            s.push('\n');
        }
    }
    let mut b = s.into_bytes();
    match rng.below(12) {
        0 => {
            b.pop(); // no final newline
        }
        1 => b = String::from_utf8(b).unwrap().replace('\n', "\r\n").into_bytes(),
        2 => b.extend_from_slice(&[0, 1, 2, 3, 0]), // binary
        _ => {}
    }
    b
}

/// Edits some lines: the result is usually similar enough to be a rename.
fn edit(rng: &mut Rng, data: &[u8], heavy: bool) -> Vec<u8> {
    let mut lines: Vec<Vec<u8>> = data
        .split_inclusive(|&b| b == b'\n')
        .map(<[u8]>::to_vec)
        .collect();
    let edits = if heavy { 1 + lines.len() } else { 1 + rng.below(3) };
    for _ in 0..edits {
        let at = rng.below(lines.len() + 1);
        match rng.below(4) {
            0 if at < lines.len() => {
                lines.remove(at);
            }
            3 if at < lines.len() => {
                // White space only: re-indent, trailing spaces, tabs, CRLF.
                let l = String::from_utf8_lossy(&lines[at]).into_owned();
                lines[at] = match rng.below(4) {
                    0 => format!("  {l}"),
                    1 => l.replacen('\n', "   \n", 1),
                    2 => l.replace("    ", "\t"),
                    _ => l.replacen('\n', "\r\n", 1),
                }
                .into_bytes();
            }
            1 => {
                let k = 1 + rng.below(3);
                let t = text(rng, k);
                lines.insert(at, t);
            }
            _ if at < lines.len() => {
                lines[at] = text(rng, 1);
            }
            _ => {}
        }
    }
    lines.concat()
}

fn name(rng: &mut Rng) -> String {
    let base = NAMES[rng.below(NAMES.len())];
    if rng.below(3) == 0 {
        format!("d{}/{base}", rng.below(3))
    } else {
        base.to_owned()
    }
}

/// Paths that cannot coexist with `p` (a file where a directory is, or the reverse).
fn clashes(files: &BTreeMap<String, File>, p: &str) -> bool {
    files
        .keys()
        .any(|k| k != p && (k.starts_with(&format!("{p}/")) || p.starts_with(&format!("{k}/"))))
}

fn step(rng: &mut Rng, files: &mut BTreeMap<String, File>) {
    let keys: Vec<String> = files.keys().cloned().collect();
    let pick = |rng: &mut Rng| keys.get(rng.below(keys.len().max(1))).cloned();
    match rng.below(11) {
        0 | 1 => {
            let p = name(rng);
            if !clashes(files, &p) {
                let n = rng.below(30);
                let data = if p.ends_with("empty") {
                    Vec::new()
                } else {
                    text(rng, n)
                };
                files.insert(
                    p,
                    File {
                        data,
                        exec: false,
                        link: false,
                    },
                );
            }
        }
        2 | 3 => {
            if let Some(k) = pick(rng) {
                let f = files.get_mut(&k).unwrap();
                if !f.link {
                    let heavy = rng.below(4) == 0;
                    f.data = edit(rng, &f.data, heavy);
                }
            }
        }
        4 => {
            if let Some(k) = pick(rng) {
                files.remove(&k);
            }
        }
        5 | 6 => {
            // Rename, sometimes with edits; sometimes the same basename elsewhere.
            if let Some(k) = pick(rng) {
                let base = k.rsplit('/').next().unwrap().to_owned();
                let to = if rng.below(2) == 0 {
                    format!("moved{}/{base}", rng.below(2))
                } else {
                    name(rng)
                };
                if to != k && !files.contains_key(&to) && !clashes(files, &to) {
                    let mut f = files.remove(&k).unwrap();
                    if !f.link && rng.below(2) == 0 {
                        let heavy = rng.below(5) == 0;
                        f.data = edit(rng, &f.data, heavy);
                    }
                    files.insert(to, f);
                }
            }
        }
        7 => {
            // An identical copy.
            if let Some(k) = pick(rng) {
                let to = name(rng);
                if !files.contains_key(&to) && !clashes(files, &to) {
                    let f = files[&k].clone();
                    files.insert(to, f);
                }
            }
        }
        8 => {
            if let Some(k) = pick(rng) {
                let f = files.get_mut(&k).unwrap();
                f.exec = !f.exec && !f.link;
            }
        }
        9 => {
            // A symbolic link, or a file turned into one (type change).
            let p = pick(rng).unwrap_or_else(|| name(rng));
            if !clashes(files, &p) {
                let target = format!("target-{}", rng.below(4));
                files.insert(
                    p,
                    File {
                        data: target.into_bytes(),
                        exec: false,
                        link: true,
                    },
                );
            }
        }
        _ => {
            // A file replaced by a directory with a file inside.
            if let Some(k) = pick(rng) {
                let f = files.remove(&k).unwrap();
                files.insert(format!("{k}/inner.txt"), File { link: false, ..f });
            }
        }
    }
}

fn write(dir: &Path, files: &BTreeMap<String, File>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        if e.file_name() != ".git" {
            let p = e.path();
            if p.is_dir() && !p.is_symlink() {
                std::fs::remove_dir_all(p).unwrap();
            } else {
                std::fs::remove_file(p).unwrap();
            }
        }
    }
    for (k, f) in files {
        let p = dir.join(k);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        if f.link {
            #[cfg(unix)]
            std::os::unix::fs::symlink(String::from_utf8_lossy(&f.data).as_ref(), &p).unwrap();
        } else {
            std::fs::write(&p, &f.data).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if f.exec { 0o755 } else { 0o644 };
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
            }
        }
    }
}

/// Builds a repository in `dir`: `commits` commits, then staged, unstaged and untracked
/// changes on top.
pub fn build(dir: &Path, rng: &mut Rng, commits: usize) {
    git(dir, &["init", "-q", "-b", "main"]);
    let mut files: BTreeMap<String, File> = BTreeMap::new();
    for i in 0..commits {
        for _ in 0..1 + rng.below(5) {
            step(rng, &mut files);
        }
        write(dir, &files);
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "--allow-empty", "-m", &format!("c{i}")]);
    }
    // Staged changes, then more changes on top in the work tree.
    for _ in 0..1 + rng.below(4) {
        step(rng, &mut files);
    }
    write(dir, &files);
    git(dir, &["add", "-A"]);
    for _ in 0..1 + rng.below(4) {
        step(rng, &mut files);
    }
    write(dir, &files);
    if rng.below(3) == 0 {
        // An intent-to-add file.
        std::fs::write(dir.join("ita.txt"), b"intent\n").unwrap();
        git(dir, &["add", "-N", "ita.txt"]);
    }
}
