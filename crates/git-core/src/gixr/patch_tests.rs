//! `hunks` against `git diff --no-index` on adversarial inputs: few distinct lines (many
//! ways to place each change), blank runs, indentation, white-space-only edits, files
//! without a final newline, large rewrites — with and without `-w`.
use std::process::Command;

use super::patch::hunks_for_test as hunks;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const L: [&str; 14] = [
    "",
    "{",
    "}",
    "\tfoo();",
    "    bar();",
    "fn x() {",
    "a",
    "b",
    "        deep",
    "  two",
    "a  ",
    " a",
    "\t\tt",
    "   ",
];

fn text(rng: &mut Rng, n: usize) -> String {
    (0..n)
        .map(|_| {
            if rng.below(6) == 0 {
                format!("u{}\n", rng.below(300))
            } else {
                format!("{}\n", L[rng.below(L.len())])
            }
        })
        .collect()
}

fn mutate(rng: &mut Rng, s: &str) -> String {
    let mut lines: Vec<String> = s.split_inclusive('\n').map(str::to_owned).collect();
    let edits = if rng.below(4) == 0 {
        1 + rng.below(lines.len().max(1) * 2)
    } else {
        1 + rng.below(6)
    };
    for _ in 0..edits {
        let at = rng.below(lines.len() + 1);
        match rng.below(4) {
            0 if at < lines.len() => {
                lines.remove(at);
            }
            1 => {
                let k = 1 + rng.below(4);
                let t = text(rng, k);
                lines.insert(at, t);
            }
            2 if at < lines.len() => lines[at] = format!(" {}", lines[at]),
            _ if at < lines.len() => lines[at] = text(rng, 1),
            _ => {}
        }
    }
    let mut out = lines.concat();
    if rng.below(8) == 0 {
        out.pop();
    }
    out
}

fn git_hunks(dir: &std::path::Path, a: &str, b: &str, ws: bool) -> String {
    std::fs::write(dir.join("a"), a).unwrap();
    std::fs::write(dir.join("b"), b).unwrap();
    let mut args = vec![
        "-c",
        "core.quotepath=false",
        "diff",
        "--no-index",
        "--no-color",
        "--no-ext-diff",
    ];
    if ws {
        args.push("-w");
    }
    args.extend(["a", "b"]);
    let o = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .args(&args)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    // Hunks only: from the first `@@`.
    out.find("\n@@")
        .map(|i| out[i + 1..].to_owned())
        .unwrap_or_default()
}

#[test]
fn hunks_equal_git_diff_no_index() {
    let dir = tempfile::tempdir().unwrap();
    let rounds: u64 = std::env::var("GIX_HUNK_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    for seed in 1..=1500 * rounds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let n = if seed % 10 == 0 {
            300 + rng.below(1500)
        } else {
            1 + rng.below(60)
        };
        let a = text(&mut rng, n);
        let b = if seed % 7 == 0 {
            let m = rng.below(n * 2 + 1);
            text(&mut rng, m)
        } else {
            mutate(&mut rng, &a)
        };
        for ws in [false, true] {
            let theirs = git_hunks(dir.path(), &a, &b, ws);
            let ours = hunks(a.as_bytes(), b.as_bytes(), 3, ws);
            assert!(
                ours == theirs,
                "seed {seed} ws {ws}\n--- git\n{theirs}\n--- ours\n{ours}\n--- a\n{a:?}\n--- b\n{b:?}"
            );
        }
    }
}
