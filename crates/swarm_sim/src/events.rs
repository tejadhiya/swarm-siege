//! Events the sim emits each tick for the presentation layer (PLAN.md §3.8).

use crate::weapons::WeaponKind;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SimEvent {
    Fired {
        weapon: WeaponKind,
        x: f32,
    },
    GatePassed {
        gate: u8,
        x: f32,
        z: f32,
        spawned: u16,
    },
    Clash {
        x: f32,
        z: f32,
        weight: u16,
    },
    ChampionLaunched {
        x: f32,
    },
    ChampionDied {
        x: f32,
        z: f32,
    },
    BaseHit {
        dmg: u32,
        base_hp_left: u32,
    },
    BaseDestroyed,
    PlayerHit {
        dmg: u32,
    },
    StreakUp {
        level: u8,
    },
    FrenzyReady,
    FrenzyStart,
    FrenzyEnd,
    Overheat,
    LevelWon {
        score: u64,
    },
    LevelLost,
}

/// Fixed-capacity event list. Cleared each tick, never grows: once full,
/// further events are counted in `dropped` instead of allocating.
#[derive(Debug, Clone)]
pub struct EventBuf {
    events: Vec<SimEvent>,
    dropped: u32,
}

impl EventBuf {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            events: Vec::with_capacity(cap),
            dropped: 0,
        }
    }

    #[inline]
    pub fn push(&mut self, e: SimEvent) {
        if self.events.len() < self.events.capacity() {
            self.events.push(e);
        } else {
            self.dropped += 1;
        }
    }

    pub fn clear(&mut self) {
        self.events.clear();
        self.dropped = 0;
    }

    pub fn as_slice(&self) -> &[SimEvent] {
        &self.events
    }

    /// Events lost this tick because the buffer was full.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }
}
