//! Phase 2 gate: 20k-commit layout. First 500-commit block must be < 50 ms.
use criterion::{Criterion, criterion_group, criterion_main};
use git_graph::{GraphLayout, synthetic};

fn bench(c: &mut Criterion) {
    let nodes = synthetic(20_000);
    c.bench_function("layout first block (500)", |b| {
        b.iter(|| {
            let mut g = GraphLayout::new();
            g.extend(&nodes[..500]);
            g
        })
    });
    c.bench_function("layout full 20k", |b| {
        b.iter(|| {
            let mut g = GraphLayout::new();
            g.extend(&nodes);
            g
        })
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
