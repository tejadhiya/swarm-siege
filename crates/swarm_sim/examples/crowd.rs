//! Headless crowd run for profiling: `cargo run --release -p swarm_sim --example crowd`.
//! Prints the mean tick time for 4,096 allies vs 2,048 enemies.

use glam::Vec2;
use std::time::Instant;
use swarm_sim::*;

fn main() {
    let ticks: u32 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(200);
    let level = LevelDef::empty(60.0, 6.0, 2);
    let base = {
        let mut s = Sim::with_level(&level, &Tuning::builtin(), &Weapons::builtin());
        let mut rng = fastrand::Rng::with_seed(2);
        for _ in 0..4096 {
            s.spawn_ally(
                UnitKind::Normal,
                Vec2::new(rng.f32() * 11.5 - 5.75, 2.0 + rng.f32() * 36.0),
            );
        }
        for _ in 0..2048 {
            s.spawn_enemy(
                UnitKind::Normal,
                Vec2::new(rng.f32() * 11.5 - 5.75, 34.0 + rng.f32() * 22.0),
            );
        }
        s
    };
    let mut total = std::time::Duration::ZERO;
    for _ in 0..ticks {
        let mut s = base.clone();
        let t0 = Instant::now();
        s.tick();
        total += t0.elapsed();
        std::hint::black_box(s.events().len());
    }
    println!(
        "mean tick: {:.3} ms over {ticks} fresh ticks",
        total.as_secs_f64() * 1e3 / ticks as f64
    );
}
