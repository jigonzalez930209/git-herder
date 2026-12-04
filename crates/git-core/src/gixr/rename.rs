//! Rename detection as `git diff --find-renames` does it (`diffcore-rename.c`,
//! `diffcore-delta.c`, Git 2.56): exact renames, then same-basename pairs, then the
//! similarity matrix; similarity counted on chunks hashed like Git's `spanhash`.
use std::collections::{BTreeMap, HashMap};

use super::patch::{S_IFMT, Spec, is_binary};

pub(super) const MAX_SCORE: u64 = 60000;
const DEFAULT_SCORE: u64 = 30000;
const CANDIDATES: usize = 4;
const S_IFREG: u32 = 0o100000;

/// A queued pair; `one` or `two` may be absent (`mode == 0`).
pub(super) struct Pair {
    pub one: Spec,
    pub two: Spec,
    /// Rename score once paired.
    pub score: Option<u64>,
}

fn is_reg(m: u32) -> bool {
    m & S_IFMT == S_IFREG
}

/// `hash_chars`: chunks ending at LF or 64 bytes (CR of CRLF skipped in text), hashed,
/// counted by hash value.
fn hash_chars(data: &[u8]) -> BTreeMap<u32, u64> {
    let text = !is_binary(data);
    let mut map = BTreeMap::new();
    let (mut a1, mut a2, mut n) = (0u32, 0u32, 0u64);
    let mut i = 0;
    while i < data.len() {
        let c = data[i] as u32;
        i += 1;
        if text && c == b'\r' as u32 && i < data.len() && data[i] == b'\n' {
            continue;
        }
        let old1 = a1;
        a1 = (a1 << 7) ^ (a2 >> 25);
        a2 = (a2 << 7) ^ (old1 >> 25);
        a1 = a1.wrapping_add(c);
        n += 1;
        if n < 64 && c != b'\n' as u32 {
            continue;
        }
        let h = a1.wrapping_add(a2.wrapping_mul(0x61)) % 107_927;
        *map.entry(h).or_insert(0) += n;
        n = 0;
        a1 = 0;
        a2 = 0;
    }
    if n > 0 {
        let h = a1.wrapping_add(a2.wrapping_mul(0x61)) % 107_927;
        *map.entry(h).or_insert(0) += n;
    }
    map
}

/// `diffcore_count_changes`: bytes of `src` found in `dst`.
fn copied(src: &BTreeMap<u32, u64>, dst: &BTreeMap<u32, u64>) -> u64 {
    src.iter()
        .map(|(h, &s)| s.min(dst.get(h).copied().unwrap_or(0)))
        .sum()
}

struct Similarity {
    counts: HashMap<(bool, usize), BTreeMap<u32, u64>>,
}

impl Similarity {
    /// `estimate_similarity`.
    fn estimate(&mut self, src: (usize, &Spec), dst: (usize, &Spec), minimum: u64) -> u64 {
        let (s, d) = (src.1, dst.1);
        if !is_reg(s.mode) || !is_reg(d.mode) {
            return 0;
        }
        let (ss, ds) = (s.data.len() as u64, d.data.len() as u64);
        let max = ss.max(ds);
        let delta = max - ss.min(ds);
        if max * (MAX_SCORE - minimum) < delta * MAX_SCORE {
            return 0;
        }
        if ds == 0 {
            return 0;
        }
        self.counts
            .entry((false, src.0))
            .or_insert_with(|| hash_chars(&s.data));
        self.counts
            .entry((true, dst.0))
            .or_insert_with(|| hash_chars(&d.data));
        copied(&self.counts[&(false, src.0)], &self.counts[&(true, dst.0)]) * MAX_SCORE / max
    }
}

/// `basename_same`.
fn basename_same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (a.len(), b.len());
    while i > 0 && j > 0 {
        i -= 1;
        j -= 1;
        if a[i] != b[j] {
            return false;
        }
        if a[i] == b'/' {
            return true;
        }
    }
    (i == 0 || a[i - 1] == b'/') && (j == 0 || b[j - 1] == b'/')
}

fn basename(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// Pairs deletions with additions in `queue` (sorted by path); returns the queue Git
/// prints: renamed pairs at the destination's place, their sources removed.
pub(super) fn detect(queue: Vec<Pair>, rename_limit: usize) -> Vec<Pair> {
    let dsts: Vec<usize> = (0..queue.len())
        .filter(|&i| !queue[i].one.valid() && queue[i].two.valid())
        .collect();
    let mut srcs: Vec<usize> = (0..queue.len())
        .filter(|&i| queue[i].one.valid() && !queue[i].two.valid())
        .collect();
    // rename_dst[i] -> source index into `queue`, and score.
    let mut matched: Vec<Option<(usize, u64)>> = vec![None; dsts.len()];
    let mut used = vec![false; queue.len()];
    if !dsts.is_empty() && !srcs.is_empty() {
        // Exact renames: same blob (same mode unless both regular); unused sources first,
        // then a same basename; sources in order.
        for (di, &d) in dsts.iter().enumerate() {
            let t = &queue[d].two;
            let mut best: Option<(usize, i32)> = None;
            let mut alternatives = 100;
            for &s in &srcs {
                let o = &queue[s].one;
                if o.oid != t.oid || ((!is_reg(o.mode) || !is_reg(t.mode)) && o.mode != t.mode) || used[s] {
                    continue;
                }
                let score = 1 + basename_same(&o.path, &t.path) as i32;
                if best.is_none_or(|(_, b)| score > b) {
                    best = Some((s, score));
                    if score == 2 {
                        break;
                    }
                }
                // Too many identical alternatives: pick one.
                alternatives -= 1;
                if alternatives == 0 {
                    break;
                }
            }
            if let Some((s, _)) = best {
                used[s] = true;
                matched[di] = Some((s, MAX_SCORE));
            }
        }
        srcs.retain(|&s| !used[s]);
        let minimum = DEFAULT_SCORE;
        let mut sim = Similarity {
            counts: HashMap::new(),
        };
        // Same basename, unique among the remaining sources and destinations.
        let min_base = minimum + (0.5 * (MAX_SCORE - minimum) as f64) as u64;
        let mut src_base: HashMap<&str, Option<usize>> = HashMap::new();
        for &s in &srcs {
            let b = basename(&queue[s].one.path);
            src_base.entry(b).and_modify(|v| *v = None).or_insert(Some(s));
        }
        let mut dst_base: HashMap<&str, Option<usize>> = HashMap::new();
        for (di, &d) in dsts.iter().enumerate() {
            if matched[di].is_some() {
                continue;
            }
            let b = basename(&queue[d].two.path);
            dst_base.entry(b).and_modify(|v| *v = None).or_insert(Some(di));
        }
        for &s in &srcs.clone() {
            let b = basename(&queue[s].one.path);
            let (Some(Some(_)), Some(&Some(di))) = (src_base.get(b), dst_base.get(b)) else {
                continue;
            };
            if matched[di].is_some() {
                continue;
            }
            let score = sim.estimate((s, &queue[s].one), (di, &queue[dsts[di]].two), min_base);
            if score >= min_base {
                used[s] = true;
                matched[di] = Some((s, score));
            }
        }
        srcs.retain(|&s| !used[s]);
        // The matrix.
        let left: Vec<usize> = (0..dsts.len()).filter(|&di| matched[di].is_none()).collect();
        if !left.is_empty()
            && !srcs.is_empty()
            && (rename_limit == 0 || left.len() * srcs.len() <= rename_limit * rename_limit)
        {
            // (dst, src, score, name_score); dst = usize::MAX for an empty slot.
            let mut mx: Vec<(usize, usize, u64, bool)> = Vec::new();
            for &di in &left {
                let mut m: Vec<(usize, usize, u64, bool)> = vec![(usize::MAX, 0, 0, false); CANDIDATES];
                for (sj, &s) in srcs.iter().enumerate() {
                    let score = sim.estimate((s, &queue[s].one), (di, &queue[dsts[di]].two), minimum);
                    let o = (
                        di,
                        sj,
                        score,
                        basename_same(&queue[s].one.path, &queue[dsts[di]].two.path),
                    );
                    // record_if_better: replace the worst if `o` is better.
                    let mut worst = 0;
                    for k in 1..CANDIDATES {
                        if cmp(&m[k], &m[worst]) == std::cmp::Ordering::Greater {
                            worst = k;
                        }
                    }
                    if cmp(&m[worst], &o) == std::cmp::Ordering::Greater {
                        m[worst] = o;
                    }
                }
                mx.extend(m);
            }
            mx.sort_by(cmp); // stable, like STABLE_QSORT
            for &(di, sj, score, _) in &mx {
                if di == usize::MAX || score < minimum {
                    break;
                }
                let s = srcs[sj];
                if matched[di].is_some() || used[s] {
                    continue;
                }
                used[s] = true;
                matched[di] = Some((s, score));
            }
        }
    }
    // Write back: sources that were used disappear, destinations take their source.
    let mut by_dst: HashMap<usize, (usize, u64)> = HashMap::new();
    for (di, m) in matched.iter().enumerate() {
        if let Some(m) = m {
            by_dst.insert(dsts[di], *m);
        }
    }
    let mut ones: Vec<Option<Spec>> = queue.iter().map(|p| Some(p.one.clone())).collect();
    let mut out = Vec::new();
    for (i, mut p) in queue.into_iter().enumerate() {
        if used[i] {
            continue;
        }
        if let Some(&(s, score)) = by_dst.get(&i) {
            p.one = ones[s].take().expect("a source is used once");
            p.score = Some(score);
        }
        out.push(p);
    }
    out
}

/// `score_compare`: empty slots last, higher score first, then same basename first.
fn cmp(a: &(usize, usize, u64, bool), b: &(usize, usize, u64, bool)) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a.0 == usize::MAX, b.0 == usize::MAX) {
        (true, true) => Equal,
        (true, false) => Greater,
        (false, true) => Less,
        _ if a.2 == b.2 => b.3.cmp(&a.3),
        _ => b.2.cmp(&a.2),
    }
}
