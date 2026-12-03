//! Every line drawn is continuous: what leaves a row's bottom enters the next row's top
//! (same lane, same color), and inside a row every line reaching the middle either ends
//! in the node or goes on down. Random histories (several roots, octopus merges, parents
//! shared by many branches), laid out whole and in pages.
use git_graph::{GraphLayout, Row, SimpleNode};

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

/// Commits newest first (children before parents): commit i has parents among j > i.
fn history(rng: &mut Rng) -> Vec<SimpleNode> {
    let n = 2 + rng.below(60);
    (0..n)
        .map(|i| {
            let later = n - i - 1;
            let mut ps: Vec<String> = Vec::new();
            if later > 0 && rng.below(10) != 0 {
                let k = match rng.below(10) {
                    0 => 3,
                    1 | 2 => 2,
                    _ => 1,
                };
                for _ in 0..k {
                    let span = later.min(1 + rng.below(8));
                    let p = format!("c{}", i + 1 + rng.below(span));
                    if !ps.contains(&p) {
                        ps.push(p);
                    }
                }
            }
            SimpleNode {
                id: format!("c{i}"),
                parents: ps,
                branches: Vec::new(),
            }
        })
        .collect()
}

fn check(rows: &[Row]) -> Result<(), String> {
    for (r, row) in rows.iter().enumerate() {
        for e in &row.top {
            let ends_in_node = e.to == row.lane;
            let goes_on = row.bottom.iter().any(|b| b.from == e.to && b.color == e.color);
            if !ends_in_node && !goes_on {
                return Err(format!("row {r}: line {e:?} stops in the middle"));
            }
        }
        for b in &row.bottom {
            let from_node = b.from == row.lane;
            let from_above = row.top.iter().any(|e| e.to == b.from && e.color == b.color);
            if !from_node && !from_above {
                return Err(format!("row {r}: line {b:?} starts from nothing"));
            }
        }
        if let Some(next) = rows.get(r + 1) {
            let mut down: Vec<_> = row.bottom.iter().map(|e| (e.to, e.color)).collect();
            let mut up: Vec<_> = next.top.iter().map(|e| (e.from, e.color)).collect();
            down.sort_unstable();
            down.dedup();
            up.sort_unstable();
            up.dedup();
            if down != up {
                return Err(format!("rows {r}->{}: bottom {down:?} != next top {up:?}", r + 1));
            }
        }
    }
    Ok(())
}

#[test]
fn lines_are_continuous_on_random_histories() {
    for seed in 1..=3000u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let h = history(&mut rng);
        let mut whole = GraphLayout::new();
        whole.extend(&h);
        if let Err(e) = check(whole.rows()) {
            panic!("seed {seed}: {e}\n{h:#?}");
        }
        // Pages (as the app loads them) give the same layout.
        let mut paged = GraphLayout::new();
        let mut at = 0;
        while at < h.len() {
            let n = (1 + rng.below(7)).min(h.len() - at);
            paged.extend(&h[at..at + n]);
            at += n;
        }
        assert_eq!(paged.rows(), whole.rows(), "seed {seed}: pages differ");
    }
}

/// The reported case: several branches open at once and merged across each other, so
/// merge lines cross lanes that keep running (they were cut at the merge's height).
#[test]
fn crossing_merges_keep_every_lane_whole() {
    let n = |id: &str, ps: &[&str]| SimpleNode::new(id, ps);
    let h = [
        n("m3", &["m2", "c2"]),
        n("m2", &["m1", "a2"]),
        n("c2", &["c1"]),
        n("m1", &["base", "b2"]),
        n("a2", &["a1"]),
        n("b2", &["b1"]),
        n("c1", &["base"]),
        n("a1", &["base"]),
        n("b1", &["base"]),
        n("orphan", &[]),
        n("base", &[]),
    ];
    let mut g = GraphLayout::new();
    g.extend(&h);
    check(g.rows()).unwrap();
    g.check_collisions().unwrap();
}
