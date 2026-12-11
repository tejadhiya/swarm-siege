//! Structure-of-Arrays unit storage (PLAN.md §3.2).
//!
//! Every `Vec` is allocated once with the pool's capacity. Adding a unit is a
//! `push` below capacity and removing one is a `swap_remove`, so neither
//! allocates. `len()` is the live count.

use glam::Vec2;
use serde::{Deserialize, Serialize};

/// What a unit is. Stored as a `u8`; behaviour branches on it, no trait objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum UnitKind {
    Normal = 0,
    Champion = 1,
    Heavy = 2,
    Big = 3,
    Rusher = 4,
}

impl UnitKind {
    pub const COUNT: usize = 5;
    pub const ALL: [UnitKind; Self::COUNT] = [
        UnitKind::Normal,
        UnitKind::Champion,
        UnitKind::Heavy,
        UnitKind::Big,
        UnitKind::Rusher,
    ];
}

/// One team's units. Hot fields (`pos`, `vel`) are separate arrays from cold ones.
#[derive(Debug, Clone)]
pub struct UnitPool {
    pub pos: Vec<Vec2>,
    pub prev_pos: Vec<Vec2>,
    pub vel: Vec<Vec2>,
    /// Hit points per body. Units with `weight > 1` are always `Normal` with hp 1.
    pub hp: Vec<u16>,
    /// How many soldiers this body stands for (LOD, §3.6). `u32` so absorption never saturates.
    pub weight: Vec<u32>,
    pub kind: Vec<UnitKind>,
    /// Bit `i` set = already passed gate `i`.
    pub gate_mask: Vec<u64>,
    pub spawn_tick: Vec<u32>,
    pub flash: Vec<u8>,
    capacity: usize,
}

/// Everything needed to add one unit.
#[derive(Debug, Clone, Copy)]
pub struct Spawn {
    pub pos: Vec2,
    pub vel: Vec2,
    pub hp: u16,
    pub weight: u32,
    pub kind: UnitKind,
    pub gate_mask: u64,
    pub tick: u32,
}

impl UnitPool {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            pos: Vec::with_capacity(capacity),
            prev_pos: Vec::with_capacity(capacity),
            vel: Vec::with_capacity(capacity),
            hp: Vec::with_capacity(capacity),
            weight: Vec::with_capacity(capacity),
            kind: Vec::with_capacity(capacity),
            gate_mask: Vec::with_capacity(capacity),
            spawn_tick: Vec::with_capacity(capacity),
            flash: Vec::with_capacity(capacity),
            capacity,
        }
    }

    /// Live unit count.
    #[inline]
    pub fn len(&self) -> usize {
        self.pos.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.pos.is_empty()
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    #[inline]
    pub fn is_full(&self) -> bool {
        self.len() >= self.capacity
    }

    pub fn clear(&mut self) {
        self.pos.clear();
        self.prev_pos.clear();
        self.vel.clear();
        self.hp.clear();
        self.weight.clear();
        self.kind.clear();
        self.gate_mask.clear();
        self.spawn_tick.clear();
        self.flash.clear();
    }

    /// Add a unit. Returns its index, or `None` when the pool is at capacity
    /// (the caller then turns the spawn into weight).
    #[inline]
    pub fn push(&mut self, s: Spawn) -> Option<usize> {
        if self.is_full() {
            return None;
        }
        let i = self.len();
        self.pos.push(s.pos);
        self.prev_pos.push(s.pos);
        self.vel.push(s.vel);
        self.hp.push(s.hp);
        self.weight.push(s.weight);
        self.kind.push(s.kind);
        self.gate_mask.push(s.gate_mask);
        self.spawn_tick.push(s.tick);
        self.flash.push(0);
        Some(i)
    }

    /// Remove unit `i` by moving the last unit into its slot.
    #[inline]
    pub fn swap_remove(&mut self, i: usize) {
        self.pos.swap_remove(i);
        self.prev_pos.swap_remove(i);
        self.vel.swap_remove(i);
        self.hp.swap_remove(i);
        self.weight.swap_remove(i);
        self.kind.swap_remove(i);
        self.gate_mask.swap_remove(i);
        self.spawn_tick.swap_remove(i);
        self.flash.swap_remove(i);
    }

    /// Combat strength: soldiers for weighted units, hit points otherwise.
    #[inline]
    pub fn strength(&self, i: usize) -> u32 {
        if self.weight[i] > 1 {
            self.weight[i]
        } else {
            self.hp[i] as u32 * self.weight[i]
        }
    }

    /// Take `amount` strength off unit `i`. Returns true if it died.
    #[inline]
    pub fn damage(&mut self, i: usize, amount: u32) -> bool {
        if self.weight[i] > 1 {
            self.weight[i] = self.weight[i].saturating_sub(amount);
            if self.weight[i] == 0 {
                self.hp[i] = 0;
            }
        } else {
            let hp = (self.hp[i] as u32).saturating_sub(amount);
            self.hp[i] = hp as u16;
            if hp == 0 {
                self.weight[i] = 0;
            }
        }
        self.flash[i] = 6;
        self.is_dead(i)
    }

    /// Mark unit `i` dead without touching anything else (removed at compaction).
    #[inline]
    pub fn kill(&mut self, i: usize) {
        self.hp[i] = 0;
        self.weight[i] = 0;
    }

    #[inline]
    pub fn is_dead(&self, i: usize) -> bool {
        self.hp[i] == 0 || self.weight[i] == 0
    }

    /// Total soldiers represented by the live bodies (what the HUD shows).
    pub fn total_weight(&self) -> u64 {
        self.weight.iter().map(|&w| w as u64).sum()
    }

    /// Index of the nearest live `Normal` unit to `p`, if any. O(n); only used
    /// on the rare path where a non-normal unit's overflow needs a home.
    pub fn nearest_normal(&self, p: Vec2) -> Option<usize> {
        let mut best = None;
        let mut best_d = f32::INFINITY;
        for i in 0..self.len() {
            if self.kind[i] != UnitKind::Normal || self.is_dead(i) {
                continue;
            }
            let d = self.pos[i].distance_squared(p);
            if d < best_d {
                best_d = d;
                best = Some(i);
            }
        }
        best
    }

    /// Remove every index in `kill_list`. Sorts it descending and dedups in
    /// place (no allocation) so swap-remove never moves a dead unit into a slot
    /// that is still to be processed.
    pub fn compact(&mut self, kill_list: &mut Vec<u32>) {
        if kill_list.is_empty() {
            return;
        }
        kill_list.sort_unstable_by(|a, b| b.cmp(a));
        kill_list.dedup();
        for &i in kill_list.iter() {
            self.swap_remove(i as usize);
        }
        kill_list.clear();
    }
}
