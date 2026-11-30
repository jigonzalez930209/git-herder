use super::*;

fn layout(nodes: &[SimpleNode]) -> GraphLayout {
    let mut g = GraphLayout::new();
    g.extend(nodes);
    g.check_collisions().unwrap();
    g
}

#[test]
fn linear() {
    let g = layout(&[
        SimpleNode::new("c", &["b"]),
        SimpleNode::new("b", &["a"]),
        SimpleNode::new("a", &[]),
    ]);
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
    assert_eq!(
        g.rows()[3].bottom,
        vec![Edge {
            from: 1,
            to: 0,
            color: 0
        }]
    );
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
