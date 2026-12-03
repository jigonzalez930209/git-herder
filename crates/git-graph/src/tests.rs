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
    // b1 keeps its own lane down to base; both lines converge into base (Git Graph).
    assert_eq!(
        g.rows()[4].top,
        vec![
            Edge {
                from: 0,
                to: 0,
                color: 0
            },
            Edge {
                from: 1,
                to: 0,
                color: 1
            }
        ]
    );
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
    // Every parent keeps its lane until they all converge into r.
    assert_eq!(g.ascii(), "*\n* | |\n| * |\n| | *\n*\n");
    assert_eq!(g.rows()[4].top.len(), 3);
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
    insta_like(&g, "*\n| *\n* |\n| | *\n| * |\n| | *\n| * |\n*\n");
}

#[test]
fn main_line_keeps_its_lane_and_color() {
    // The demo history: feature/ui forks from c4, main goes on to c5..c11, then merges it.
    // Git Graph keeps main straight in lane 0 all the way down; feature/ui lives in lane 1
    // and curves back into c4.
    let mut nodes = vec![
        SimpleNode::new("merge", &["c11", "ui"]),
        SimpleNode::new("ui", &["c4"]),
    ];
    for i in (5..=11).rev() {
        nodes.push(SimpleNode::new(&format!("c{i}"), &[&format!("c{}", i - 1)]));
    }
    for i in (1..=4).rev() {
        nodes.push(SimpleNode::new(&format!("c{i}"), &[&format!("c{}", i - 1)]));
    }
    nodes.push(SimpleNode::new("c0", &[]));
    let g = layout(&nodes);
    let main_color = g.rows()[0].color;
    for (i, r) in g.rows().iter().enumerate() {
        if i == 1 {
            assert_eq!(r.lane, 1);
            continue;
        }
        assert_eq!(r.lane, 0, "row {i}");
        assert_eq!(r.color, main_color, "row {i}");
    }
    // feature/ui's line arrives in c4 from lane 1.
    let c4 = g.row_of("c4").unwrap();
    assert!(g.rows()[c4].top.iter().any(|e| e.from == 1 && e.to == 0));
    assert!(g.rows()[c4 + 1].top.iter().all(|e| e.from == 0));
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
