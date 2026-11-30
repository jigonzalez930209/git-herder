//! `git-graph`: lane assignment for a commit graph.
//!
//! Input commits must be in topological order with children before parents (what
//! `git log --date-order` produces). The layout is **incremental**: call
//! [`GraphLayout::extend`] with each page of commits and only the new rows are
//! computed. Rows describe line segments in two halves (top: previous row → this node,
//! bottom: this node → next row), which the renderer draws as straight lines or Bézier
//! curves.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub type Lane = u16;
pub type ColorId = u16;

/// One line segment inside a row half.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub from: Lane,
    pub to: Lane,
    pub color: ColorId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub lane: Lane,
    pub color: ColorId,
    /// Segments from the top of the row to its centre.
    pub top: Vec<Edge>,
    /// Segments from the centre of the row to its bottom.
    pub bottom: Vec<Edge>,
    pub is_merge: bool,
    /// Number of lanes in use for this row (for the graph column width).
    pub width: Lane,
}

#[derive(Clone, Debug)]
struct Slot {
    waiting_for: String,
    color: ColorId,
}

/// Incremental layout state.
#[derive(Clone, Debug, Default)]
pub struct GraphLayout {
    lanes: Vec<Option<Slot>>,
    rows: Vec<Row>,
    next_color: ColorId,
    max_width: Lane,
    index: HashMap<String, usize>,
    /// Optional fixed color per branch name (stable branch colors).
    pinned: HashMap<String, ColorId>,
}

/// What the layout needs from a commit.
pub trait GraphNode {
    fn id(&self) -> &str;
    fn parent_ids(&self) -> &[String];
    /// Branch names pointing at this commit (used for pinned colors).
    fn branch_names(&self) -> Vec<&str> {
        Vec::new()
    }
}

impl GraphLayout {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pin a color for commits on lanes started by this branch name.
    pub fn pin_color(&mut self, branch: impl Into<String>, color: ColorId) {
        self.pinned.insert(branch.into(), color);
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn max_width(&self) -> Lane {
        self.max_width
    }

    pub fn row_of(&self, oid: &str) -> Option<usize> {
        self.index.get(oid).copied()
    }

    fn alloc(&mut self, slot: Slot) -> Lane {
        if let Some(i) = self.lanes.iter().position(Option::is_none) {
            self.lanes[i] = Some(slot);
            i as Lane
        } else {
            self.lanes.push(Some(slot));
            (self.lanes.len() - 1) as Lane
        }
    }

    fn new_color(&mut self) -> ColorId {
        let c = self.next_color;
        self.next_color = self.next_color.wrapping_add(1);
        c
    }

    /// Append commits (children before parents).
    pub fn extend<N: GraphNode>(&mut self, commits: &[N]) {
        self.rows.reserve(commits.len());
        for c in commits {
            self.push(c);
        }
    }

    fn push<N: GraphNode>(&mut self, c: &N) {
        let id = c.id();
        // Lanes already waiting for this commit.
        let waiting: Vec<Lane> = self
            .lanes
            .iter()
            .enumerate()
            .filter(|(_, s)| s.as_ref().is_some_and(|s| s.waiting_for == id))
            .map(|(i, _)| i as Lane)
            .collect();
        let pinned = c.branch_names().iter().find_map(|b| self.pinned.get(*b).copied());
        let (lane, color) = match waiting.first() {
            Some(&l) => (l, self.lanes[l as usize].as_ref().map(|s| s.color).unwrap_or(0)),
            None => {
                let color = pinned.unwrap_or_else(|| self.new_color());
                let l = self.alloc(Slot { waiting_for: id.to_owned(), color });
                (l, color)
            }
        };
        let mut top = Vec::new();
        for (i, s) in self.lanes.iter().enumerate() {
            let Some(s) = s else { continue };
            let i = i as Lane;
            if waiting.contains(&i) {
                top.push(Edge { from: i, to: lane, color: s.color });
            } else if i != lane {
                top.push(Edge { from: i, to: i, color: s.color });
            }
        }
        // Free every lane that converged into this node.
        for &l in &waiting {
            self.lanes[l as usize] = None;
        }
        let parents = c.parent_ids();
        let mut bottom = Vec::new();
        if let Some(first) = parents.first() {
            // First parent continues in the node's lane unless another lane already waits for it.
            let existing = self.lanes.iter().position(|s| s.as_ref().is_some_and(|s| &s.waiting_for == first));
            match existing {
                Some(e) if e as Lane != lane => {
                    let col = self.lanes[e].as_ref().map(|s| s.color).unwrap_or(color);
                    // Join the existing lane instead of opening a duplicate one.
                    bottom.push(Edge { from: lane, to: e as Lane, color: col });
                }
                _ => {
                    self.lanes[lane as usize] = Some(Slot { waiting_for: first.clone(), color });
                    bottom.push(Edge { from: lane, to: lane, color });
                }
            }
        }
        for p in parents.iter().skip(1) {
            let existing = self.lanes.iter().position(|s| s.as_ref().is_some_and(|s| &s.waiting_for == p));
            let (target, col) = match existing {
                Some(e) => (e as Lane, self.lanes[e].as_ref().map(|s| s.color).unwrap_or(0)),
                None => {
                    let col = self.new_color();
                    (self.alloc(Slot { waiting_for: p.clone(), color: col }), col)
                }
            };
            bottom.push(Edge { from: lane, to: target, color: col });
        }
        // Pass-through lanes continue to the next row.
        for (i, s) in self.lanes.iter().enumerate() {
            let Some(s) = s else { continue };
            let i = i as Lane;
            if i != lane && !bottom.iter().any(|e| e.to == i) {
                bottom.push(Edge { from: i, to: i, color: s.color });
            }
        }
        while matches!(self.lanes.last(), Some(None)) {
            self.lanes.pop();
        }
        let width = self
            .lanes
            .len()
            .max(lane as usize + 1)
            .max(top.iter().map(|e| e.from.max(e.to) as usize + 1).max().unwrap_or(0)) as Lane;
        self.max_width = self.max_width.max(width);
        self.index.insert(id.to_owned(), self.rows.len());
        self.rows.push(Row { lane, color, top, bottom, is_merge: parents.len() > 1, width });
    }

    /// Debug/snapshot rendering: one line per row, `*` for the node, `|` for lanes.
    pub fn ascii(&self) -> String {
        let mut out = String::new();
        for r in &self.rows {
            let w = r.width as usize;
            let mut line = vec![' '; w * 2];
            for e in &r.top {
                if e.from == e.to {
                    line[e.from as usize * 2] = '|';
                }
            }
            line[r.lane as usize * 2] = '*';
            let s: String = line.into_iter().collect();
            out.push_str(s.trim_end());
            out.push('\n');
        }
        out
    }

    /// Verify invariants: no two different lines end on the same lane at a row boundary
    /// unless they converge into the node. Returns a description of the first violation.
    pub fn check_collisions(&self) -> Result<(), String> {
        for (i, r) in self.rows.iter().enumerate() {
            let mut seen: HashMap<Lane, Lane> = HashMap::new();
            for e in &r.bottom {
                if e.to == e.from || e.from == r.lane {
                    if let Some(prev) = seen.insert(e.to, e.from)
                        && prev != e.from
                        && e.from != r.lane
                        && prev != r.lane
                    {
                        return Err(format!("row {i}: lanes {prev} and {} collide on {}", e.from, e.to));
                    }
                }
            }
            if let Some(next) = self.rows.get(i + 1) {
                let mut below: Vec<Lane> = r.bottom.iter().map(|e| e.to).collect();
                below.sort_unstable();
                below.dedup();
                let mut above: Vec<Lane> = next.top.iter().map(|e| e.from).collect();
                above.sort_unstable();
                above.dedup();
                // Lines leaving row i must arrive at row i+1 (except a brand-new node lane).
                for l in &below {
                    if !above.contains(l) && *l != next.lane {
                        return Err(format!("row {i}: line on lane {l} is dropped"));
                    }
                }
            }
        }
        Ok(())
    }
}

/// A minimal node type (tests, benches, virtual rows).
#[derive(Clone, Debug)]
pub struct SimpleNode {
    pub id: String,
    pub parents: Vec<String>,
    pub branches: Vec<String>,
}

impl SimpleNode {
    pub fn new(id: &str, parents: &[&str]) -> Self {
        Self { id: id.into(), parents: parents.iter().map(|p| (*p).to_owned()).collect(), branches: Vec::new() }
    }
}

impl GraphNode for SimpleNode {
    fn id(&self) -> &str {
        &self.id
    }
    fn parent_ids(&self) -> &[String] {
        &self.parents
    }
    fn branch_names(&self) -> Vec<&str> {
        self.branches.iter().map(String::as_str).collect()
    }
}

/// Color palette readable on light and dark backgrounds (sRGB).
pub const PALETTE_DARK: [[u8; 3]; 10] = [
    [0x4f, 0xa3, 0xf7],
    [0x3f, 0xb9, 0x50],
    [0xf0, 0x88, 0x3e],
    [0xd2, 0x6a, 0xe0],
    [0xe5, 0xc0, 0x4b],
    [0x2c, 0xc4, 0xc4],
    [0xf7, 0x6e, 0x8a],
    [0x9e, 0x8c, 0xf7],
    [0xa3, 0xc9, 0x4f],
    [0xc4, 0x9a, 0x6c],
];
pub const PALETTE_LIGHT: [[u8; 3]; 10] = [
    [0x09, 0x69, 0xda],
    [0x1a, 0x7f, 0x37],
    [0xbc, 0x4c, 0x00],
    [0x82, 0x50, 0xdf],
    [0x9a, 0x67, 0x00],
    [0x0e, 0x7c, 0x86],
    [0xcf, 0x22, 0x2e],
    [0x57, 0x4a, 0xb8],
    [0x4d, 0x7c, 0x0f],
    [0x8a, 0x5a, 0x2b],
];

pub fn color_rgb(color: ColorId, dark: bool) -> [u8; 3] {
    let p = if dark { &PALETTE_DARK } else { &PALETTE_LIGHT };
    p[color as usize % p.len()]
}

/// Stable color for a branch name (FNV-1a hash into the palette).
pub fn stable_color(name: &str) -> ColorId {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    (h % PALETTE_DARK.len() as u32) as ColorId
}

/// Synthetic history for tests and benchmarks: a main line with periodic feature
/// branches that merge back.
pub fn synthetic(n: usize) -> Vec<SimpleNode> {
    // Build parents-first then reverse to children-first.
    let mut nodes: Vec<SimpleNode> = Vec::with_capacity(n);
    let mut main: Option<String> = None;
    let mut i = 0;
    while nodes.len() < n {
        if i % 10 == 9 {
            if let Some(m) = main.clone() {
                let b1 = format!("b{i}a");
                let b2 = format!("b{i}b");
                nodes.push(SimpleNode::new(&b1, &[&m]));
                nodes.push(SimpleNode::new(&b2, &[&b1]));
                let id = format!("m{i}");
                nodes.push(SimpleNode::new(&id, &[&m, &b2]));
                main = Some(id);
                i += 1;
                continue;
            }
        }
        let id = format!("c{i}");
        let parents: Vec<&str> = main.iter().map(String::as_str).collect();
        nodes.push(SimpleNode::new(&id, &parents));
        main = Some(id);
        i += 1;
    }
    nodes.truncate(n);
    nodes.reverse();
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(nodes: &[SimpleNode]) -> GraphLayout {
        let mut g = GraphLayout::new();
        g.extend(nodes);
        g.check_collisions().unwrap();
        g
    }

    #[test]
    fn linear() {
        let g = layout(&[SimpleNode::new("c", &["b"]), SimpleNode::new("b", &["a"]), SimpleNode::new("a", &[])]);
        assert_eq!(g.ascii(), "*\n*\n*\n");
        assert_eq!(g.max_width(), 1);
    }

    #[test]
    fn simple_merge() {
        // m merges b2 (branch) into a1
        let g = layout(&[
            SimpleNode::new("m", &["a1", "b2"]),
            SimpleNode::new("b2", &["b1"]),
            SimpleNode::new("a1", &["base"]),
            SimpleNode::new("b1", &["base"]),
            SimpleNode::new("base", &[]),
        ]);
        assert_eq!(g.ascii(), "*\n| *\n* |\n| *\n*\n");
        assert!(g.rows()[0].is_merge);
        // b1 joins lane 0 (already waiting for base) instead of opening a duplicate lane.
        assert_eq!(g.rows()[3].bottom, vec![Edge { from: 1, to: 0, color: 0 }]);
        assert_eq!(g.rows()[4].top.len(), 1);
        assert_eq!(g.max_width(), 2);
    }

    #[test]
    fn octopus_merge() {
        let g = layout(&[
            SimpleNode::new("o", &["a", "b", "c"]),
            SimpleNode::new("a", &["r"]),
            SimpleNode::new("b", &["r"]),
            SimpleNode::new("c", &["r"]),
            SimpleNode::new("r", &[]),
        ]);
        assert_eq!(g.rows()[0].bottom.len(), 3);
        assert_eq!(g.max_width(), 3);
        // b joins a's lane as soon as both wait for r, freeing lane 1 early.
        assert_eq!(g.ascii(), "*\n* | |\n| * |\n|   *\n*\n");
    }

    #[test]
    fn orphan_branches_and_lane_reuse() {
        let g = layout(&[
            SimpleNode::new("x2", &["x1"]),
            SimpleNode::new("x1", &[]),
            SimpleNode::new("y2", &["y1"]),
            SimpleNode::new("y1", &[]),
        ]);
        // second root reuses lane 0 after the first history ends
        assert!(g.rows().iter().all(|r| r.lane == 0));
        assert_ne!(g.rows()[0].color, g.rows()[2].color);
    }

    #[test]
    fn crossing_branches() {
        // Two branches interleaved in date order, both merged at the top.
        let g = layout(&[
            SimpleNode::new("m2", &["m1", "f3"]),
            SimpleNode::new("f3", &["f2"]),
            SimpleNode::new("m1", &["m0", "g2"]),
            SimpleNode::new("g2", &["g1"]),
            SimpleNode::new("f2", &["f1"]),
            SimpleNode::new("g1", &["m0"]),
            SimpleNode::new("f1", &["m0"]),
            SimpleNode::new("m0", &[]),
        ]);
        assert_eq!(g.rows()[7].lane, 0);
        assert_eq!(g.max_width(), 3);
        insta_like(&g, "*\n| *\n* |\n| | *\n| * |\n| | *\n| *\n*\n");
    }

    #[test]
    fn incremental_equals_batch() {
        let nodes = synthetic(5_000);
        let mut a = GraphLayout::new();
        a.extend(&nodes);
        let mut b = GraphLayout::new();
        for chunk in nodes.chunks(500) {
            b.extend(chunk);
        }
        assert_eq!(a.rows(), b.rows());
        a.check_collisions().unwrap();
        assert!(a.max_width() <= 3);
    }

    #[test]
    fn pinned_colors_and_palette() {
        let mut g = GraphLayout::new();
        g.pin_color("main", 7);
        let mut n = SimpleNode::new("a", &[]);
        n.branches.push("main".into());
        g.extend(&[n]);
        assert_eq!(g.rows()[0].color, 7);
        assert_eq!(stable_color("main"), stable_color("main"));
        assert_ne!(color_rgb(0, true), color_rgb(0, false));
    }

    fn insta_like(g: &GraphLayout, expected: &str) {
        assert_eq!(g.ascii(), expected, "\n{}", g.ascii());
    }
}
