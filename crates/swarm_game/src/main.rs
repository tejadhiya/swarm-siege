//! Swarm Siege game binary. Placeholder until Phase 0 adds the Bevy app.

use swarm_sim::{Sim, TICK_HZ};

fn main() {
    let mut sim = Sim::new();
    for _ in 0..TICK_HZ {
        sim.tick();
    }
    println!(
        "swarm-siege {} (skeleton): ran {} sim ticks ({:.2} s). The Bevy app arrives in Phase 0.",
        env!("CARGO_PKG_VERSION"),
        sim.tick_count(),
        sim.time()
    );
}
