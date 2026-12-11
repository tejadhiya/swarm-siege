//! Criterion benchmarks for the simulation (PLAN.md §7).

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use glam::Vec2;
use std::hint::black_box;
use swarm_sim::*;

fn new_sim(level: &LevelDef) -> Sim {
    Sim::with_level(level, &Tuning::builtin(), &Weapons::builtin())
}

/// Fill the lane: `allies` packed over z 2..38, `enemies` over z 34..56, so
/// the fronts overlap and every tick has movement, separation and clashes.
fn crowded(allies: usize, enemies: usize, seed: u64) -> Sim {
    let mut level = LevelDef::empty(60.0, 6.0, seed);
    level.gates = vec![
        GateDef {
            z: 12.0,
            x_min: -6.0,
            x_max: -0.5,
            op: GateOp::Mul(2),
            motion: GateMotion::Static,
        },
        GateDef {
            z: 12.0,
            x_min: 0.5,
            x_max: 6.0,
            op: GateOp::Add(5),
            motion: GateMotion::Static,
        },
        GateDef {
            z: 24.0,
            x_min: -3.0,
            x_max: 3.0,
            op: GateOp::Mul(3),
            motion: GateMotion::Slide {
                amp: 2.5,
                speed: 0.8,
                phase: 0.0,
            },
        },
    ];
    let mut sim = new_sim(&level);
    let mut rng = fastrand::Rng::with_seed(seed);
    for _ in 0..allies {
        sim.spawn_ally(
            UnitKind::Normal,
            Vec2::new(rng.f32() * 11.5 - 5.75, 2.0 + rng.f32() * 36.0),
        );
    }
    for _ in 0..enemies {
        sim.spawn_enemy(
            UnitKind::Normal,
            Vec2::new(rng.f32() * 11.5 - 5.75, 34.0 + rng.f32() * 22.0),
        );
    }
    sim.set_input(Input {
        target_x: 1.0,
        fire: true,
        weapon: None,
    });
    sim
}

fn bench_tick(c: &mut Criterion, name: &str, sim: Sim) {
    c.bench_function(name, |b| {
        b.iter_batched_ref(
            || sim.clone(),
            |s| {
                s.tick();
                black_box(s.events().len())
            },
            BatchSize::SmallInput,
        )
    });
}

fn tick_empty(c: &mut Criterion) {
    let mut sim = new_sim(&LevelDef::empty(60.0, 6.0, 1));
    c.bench_function("tick_empty", |b| {
        b.iter(|| {
            sim.tick();
            black_box(sim.tick_count())
        })
    });
}

fn tick_1k(c: &mut Criterion) {
    bench_tick(c, "tick_1k", crowded(1000, 0, 1));
}

fn tick_4k_vs_2k(c: &mut Criterion) {
    let sim = crowded(4096, 2048, 2);
    assert_eq!(sim.allies().len(), 4096);
    assert_eq!(sim.enemies().len(), 2048);
    bench_tick(c, "tick_4k_vs_2k", sim);
}

fn grid_rebuild_6k(c: &mut Criterion) {
    let mut rng = fastrand::Rng::with_seed(3);
    let pos: Vec<Vec2> = (0..6144)
        .map(|_| Vec2::new(rng.f32() * 12.0 - 6.0, rng.f32() * 60.0))
        .collect();
    let kinds = vec![UnitKind::Normal; pos.len()];
    let mut grid = Grid::new(Vec2::new(-6.5, -0.5), Vec2::new(6.5, 60.5), 0.5, pos.len());
    c.bench_function("grid_rebuild_6k", |b| {
        b.iter(|| {
            grid.build(black_box(&pos), &kinds, &[0.25; UnitKind::COUNT]);
        })
    });
}

/// 1,000 allies all crossing a ×10 gate in the same tick: 256 new bodies,
/// the rest of the 9,000 clones become weight.
fn gate_burst_x10(c: &mut Criterion) {
    let mut level = LevelDef::empty(60.0, 6.0, 4);
    level.gates = vec![GateDef {
        z: 10.0,
        x_min: -6.0,
        x_max: 6.0,
        op: GateOp::Mul(10),
        motion: GateMotion::Static,
    }];
    let mut sim = new_sim(&level);
    let mut rng = fastrand::Rng::with_seed(4);
    for _ in 0..1000 {
        sim.spawn_ally(
            UnitKind::Normal,
            Vec2::new(rng.f32() * 11.5 - 5.75, 9.9 + rng.f32() * 0.08),
        );
    }
    bench_tick(c, "gate_burst_x10", sim);
}

criterion_group!(
    benches,
    tick_empty,
    tick_1k,
    tick_4k_vs_2k,
    grid_rebuild_6k,
    gate_burst_x10
);
criterion_main!(benches);
