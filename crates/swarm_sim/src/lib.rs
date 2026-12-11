//! Swarm Siege simulation core.
//!
//! Pure Rust, no Bevy. Phase 1 of PLAN.md fills this in (SoA unit pools,
//! spatial grid, gates, combat, scoring, events). For now it only holds the
//! fixed-timestep clock so the workspace, tests and benches have something real.

/// Simulation tick rate in Hz (PLAN.md §3.3).
pub const TICK_HZ: u32 = 60;

/// Fixed simulation timestep in seconds.
pub const DT: f32 = 1.0 / TICK_HZ as f32;

/// The simulation. Placeholder until Phase 1.
#[derive(Debug, Default, Clone)]
pub struct Sim {
    tick: u32,
}

impl Sim {
    /// Create an empty simulation.
    pub fn new() -> Self {
        Self::default()
    }

    /// Advance the simulation by one fixed step of [`DT`] seconds.
    pub fn tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
    }

    /// Number of ticks run so far.
    pub fn tick_count(&self) -> u32 {
        self.tick
    }

    /// Simulated time in seconds.
    pub fn time(&self) -> f32 {
        self.tick as f32 * DT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixty_ticks_is_one_second() {
        let mut sim = Sim::new();
        for _ in 0..TICK_HZ {
            sim.tick();
        }
        assert_eq!(sim.tick_count(), TICK_HZ);
        assert!((sim.time() - 1.0).abs() < 1e-4);
    }
}
