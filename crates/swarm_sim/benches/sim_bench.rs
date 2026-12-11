//! Criterion benchmarks for the simulation (PLAN.md §7).
//! Phase 1 adds tick_1k, tick_4k_vs_2k, grid_rebuild_6k and gate_burst_x10.

use criterion::{Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use swarm_sim::Sim;

fn tick_empty(c: &mut Criterion) {
    let mut sim = Sim::new();
    c.bench_function("tick_empty", |b| {
        b.iter(|| {
            sim.tick();
            black_box(sim.tick_count())
        })
    });
}

criterion_group!(benches, tick_empty);
criterion_main!(benches);
