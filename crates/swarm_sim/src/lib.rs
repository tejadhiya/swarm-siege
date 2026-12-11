//! Swarm Siege simulation core (PLAN.md §3).
//!
//! Pure Rust, no Bevy. Units live in preallocated Structure-of-Arrays pools,
//! neighbour search goes through a counting-sort grid, and `tick()` never
//! allocates once a level is loaded. Same level + same inputs = same result.
//!
//! Coordinates: `Vec2::x` is lateral (−half_w..half_w), `Vec2::y` is the lane
//! axis (world Z, cannon at 0, enemy base at `lane_len`).

pub mod campaign;
pub mod combat;
pub mod events;
pub mod gates;
pub mod grid;
pub mod level;
pub mod scoring;
pub mod steer;
pub mod tuning;
pub mod units;
pub mod weapons;

use glam::Vec2;

pub use events::{EventBuf, SimEvent};
pub use gates::{Gate, GateMotion, GateOp};
pub use grid::Grid;
pub use level::{GateDef, LevelDef, WaveDef};
pub use scoring::Scoring;
pub use tuning::{KindDef, KindTable, Tuning, WeaponDef, Weapons};
pub use units::{Spawn, UnitKind, UnitPool};
pub use weapons::WeaponKind;

/// Simulation tick rate in Hz (PLAN.md §3.3).
pub const TICK_HZ: u32 = 60;

/// Fixed simulation timestep in seconds.
pub const DT: f32 = 1.0 / TICK_HZ as f32;

/// Most gates a level may have (one bit each in `UnitPool::gate_mask`).
pub const MAX_GATES: usize = 64;

/// Extra event slots on top of one per unit.
const EVENT_SLACK: usize = 1024;

/// Player input for the next tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Input {
    /// Where the cannon should slide to (world x). The sim smooths toward it.
    pub target_x: f32,
    pub fire: bool,
    /// Switch to this weapon at the start of the tick.
    pub weapon: Option<WeaponKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Outcome {
    #[default]
    Playing,
    Won,
    Lost,
}

#[derive(Debug, Clone)]
struct WaveState {
    def: WaveDef,
    spawned: u32,
    acc: f32,
}

#[derive(Debug, Clone)]
pub struct Sim {
    tuning: Tuning,
    weapons: Weapons,
    ally_kinds: [KindDef; UnitKind::COUNT],
    enemy_kinds: [KindDef; UnitKind::COUNT],
    ally_radius: [f32; UnitKind::COUNT],
    enemy_radius: [f32; UnitKind::COUNT],
    lane_len: f32,
    half_w: f32,

    allies: UnitPool,
    enemies: UnitPool,
    ally_grid: Grid,
    enemy_grid: Grid,
    ally_kill: Vec<u32>,
    enemy_kill: Vec<u32>,
    /// Separation scratch, one slot per unit of the bigger pool.
    push: Vec<Vec2>,
    /// Coarse per-team weight grids for seek steering.
    ally_seek: steer::SeekGrid,
    enemy_seek: steer::SeekGrid,

    gates: Vec<Gate>,
    waves: Vec<WaveState>,
    rng: fastrand::Rng,

    input: Input,
    cannon_x: f32,
    weapon: WeaponKind,
    fire_timer: f32,
    spawn_budget: u32,

    base_hp: u32,
    player_hp: u32,
    scoring: Scoring,
    outcome: Outcome,
    /// Soldiers that had no body and no unit to absorb them.
    lost_weight: u64,

    tick: u32,
    events: EventBuf,
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

impl Sim {
    /// An empty 60 × 12 lane with the built-in tuning, no gates, no waves.
    pub fn new() -> Self {
        Self::with_level(
            &LevelDef::empty(60.0, 6.0, 0),
            &Tuning::builtin(),
            &Weapons::builtin(),
        )
    }

    /// Build a sim for `level`. All allocation happens here.
    ///
    /// # Panics
    /// If the level has more than [`MAX_GATES`] gates.
    pub fn with_level(level: &LevelDef, tuning: &Tuning, weapons: &Weapons) -> Self {
        assert!(
            level.gates.len() <= MAX_GATES,
            "at most {MAX_GATES} gates per level"
        );
        let ally_kinds = tuning.ally_kinds.to_array();
        let enemy_kinds = tuning.enemy_kinds.to_array();
        let normal_r = ally_kinds[0].radius.max(enemy_kinds[0].radius);
        // Cell = 2 × normal radius (§3.4). Pad the grid a little past the lane.
        let cell = 2.0 * normal_r;
        let min = Vec2::new(-level.half_w - cell, -cell);
        let max = Vec2::new(level.half_w + cell, level.lane_len + cell);
        let (na, ne) = (tuning.max_allies, tuning.max_enemies);
        Self {
            ally_radius: ally_kinds.map(|k| k.radius),
            enemy_radius: enemy_kinds.map(|k| k.radius),
            ally_kinds,
            enemy_kinds,
            lane_len: level.lane_len,
            half_w: level.half_w,
            allies: UnitPool::with_capacity(na),
            enemies: UnitPool::with_capacity(ne),
            ally_grid: Grid::new(min, max, cell, na),
            enemy_grid: Grid::new(min, max, cell, ne),
            ally_kill: Vec::with_capacity(na),
            enemy_kill: Vec::with_capacity(ne),
            push: vec![Vec2::ZERO; na.max(ne)],
            ally_seek: steer::SeekGrid::new(
                level.half_w,
                level.lane_len,
                tuning.seek_cell_x,
                tuning.seek_cell_z,
                na,
            ),
            enemy_seek: steer::SeekGrid::new(
                level.half_w,
                level.lane_len,
                tuning.seek_cell_x,
                tuning.seek_cell_z,
                ne,
            ),
            gates: level
                .gates
                .iter()
                .enumerate()
                .map(|(i, d)| Gate::from_def(i as u8, d))
                .collect(),
            waves: level
                .waves
                .iter()
                .map(|w| WaveState {
                    def: w.clone(),
                    spawned: 0,
                    acc: 1.0,
                })
                .collect(),
            rng: fastrand::Rng::with_seed(level.seed),
            input: Input::default(),
            cannon_x: 0.0,
            weapon: WeaponKind::default(),
            fire_timer: 0.0,
            spawn_budget: 0,
            base_hp: level.base_hp,
            player_hp: level.player_hp,
            scoring: Scoring::default(),
            outcome: Outcome::Playing,
            lost_weight: 0,
            tick: 0,
            events: EventBuf::with_capacity(na + ne + EVENT_SLACK),
            tuning: tuning.clone(),
            weapons: weapons.clone(),
        }
    }

    /// Set the input used by the following ticks.
    pub fn set_input(&mut self, input: Input) {
        self.input = input;
    }

    /// Advance one fixed step of [`DT`] seconds (PLAN.md §3.3). Never allocates.
    pub fn tick(&mut self) {
        self.events.clear();
        if self.outcome != Outcome::Playing {
            return;
        }
        self.tick = self.tick.wrapping_add(1);
        self.spawn_budget = self.tuning.gate_spawns_per_tick;

        // 1. prev_pos ← pos.
        self.allies.prev_pos.copy_from_slice(&self.allies.pos);
        self.enemies.prev_pos.copy_from_slice(&self.enemies.pos);

        // 2. Input.
        if let Some(w) = self.input.weapon.take()
            && w != self.weapon
        {
            self.weapon = w;
            self.fire_timer = 0.0;
        }
        let k = (self.tuning.cannon_smoothing * DT).min(1.0);
        let tx = self.input.target_x.clamp(-self.half_w, self.half_w);
        self.cannon_x += (tx - self.cannon_x) * k;

        // 3. Weapons. 4. Enemy spawners.
        self.step_weapons();
        self.step_spawners();

        // 5a. Seek: each team drifts toward the other team's crowd ahead.
        self.ally_seek.build(&self.allies);
        self.enemy_seek.build(&self.enemies);
        let (rows, cols) = (self.tuning.seek_rows, self.tuning.seek_cols);
        self.enemy_seek.steer(
            &self.ally_seek,
            &mut self.allies,
            1,
            rows,
            cols,
            self.tuning.ally_seek * DT,
        );
        self.ally_seek.steer(
            &self.enemy_seek,
            &mut self.enemies,
            -1,
            rows,
            cols,
            self.tuning.enemy_seek * DT,
        );

        // 5b. Movement.
        let damp = (1.0 - self.tuning.lateral_damping * DT).max(0.0);
        move_pool(&mut self.allies, &self.ally_kinds, 1.0, damp, self.half_w);
        move_pool(
            &mut self.enemies,
            &self.enemy_kinds,
            -1.0,
            damp,
            self.half_w,
        );

        // 6. Grids, then same-team separation using the fresh grids.
        self.ally_grid
            .build(&self.allies.pos, &self.allies.kind, &self.ally_radius);
        self.enemy_grid
            .build(&self.enemies.pos, &self.enemies.kind, &self.enemy_radius);
        let sep = self.tuning.separation * DT;
        separate(&mut self.allies, &self.ally_grid, &mut self.push, sep);
        separate(&mut self.enemies, &self.enemy_grid, &mut self.push, sep);

        // 7. Gates. 8. Combat. 10. Base damage.
        self.step_gates();
        self.step_combat();
        self.step_base();

        // Hit-flash countdown.
        for f in self
            .allies
            .flash
            .iter_mut()
            .chain(self.enemies.flash.iter_mut())
        {
            *f = f.saturating_sub(1);
        }

        // 12. Compact.
        self.allies.compact(&mut self.ally_kill);
        self.enemies.compact(&mut self.enemy_kill);
    }

    fn step_spawners(&mut self) {
        let t = self.time();
        let z = self.lane_len - self.tuning.base_depth - 0.5;
        for w in 0..self.waves.len() {
            if t < self.waves[w].def.at || self.waves[w].spawned >= self.waves[w].def.count {
                continue;
            }
            let wave = &mut self.waves[w];
            wave.acc += wave.def.rate * DT;
            let kind = wave.def.kind;
            let spread = wave.def.x_spread;
            while self.waves[w].acc >= 1.0 && self.waves[w].spawned < self.waves[w].def.count {
                self.waves[w].acc -= 1.0;
                self.waves[w].spawned += 1;
                let x = (self.rng.f32() - 0.5) * spread;
                self.spawn_enemy(kind, Vec2::new(x, z));
            }
        }
    }

    fn unit_spawn(
        &self,
        kinds: &[KindDef; UnitKind::COUNT],
        kind: UnitKind,
        pos: Vec2,
        dir: f32,
    ) -> Spawn {
        let d = kinds[kind as usize];
        Spawn {
            pos: Vec2::new(
                pos.x.clamp(-self.half_w + d.radius, self.half_w - d.radius),
                pos.y,
            ),
            vel: Vec2::new(0.0, d.speed * dir),
            hp: d.hp,
            weight: 1,
            kind,
            gate_mask: 0,
            tick: self.tick,
        }
    }

    /// Add one ally. When the pool is full its soldier is absorbed into the
    /// nearest Normal ally. Returns false only if it was lost entirely.
    pub fn spawn_ally(&mut self, kind: UnitKind, pos: Vec2) -> bool {
        let s = self.unit_spawn(&self.ally_kinds, kind, pos, 1.0);
        if self.allies.push(s).is_some() {
            if kind == UnitKind::Champion {
                self.events.push(SimEvent::ChampionLaunched { x: s.pos.x });
            }
            return true;
        }
        let ok = gates::absorb(&mut self.allies, None, s.pos, 1);
        if !ok {
            self.lost_weight += 1;
        }
        ok
    }

    /// Add one enemy, absorbing into the nearest Normal enemy at the cap.
    pub fn spawn_enemy(&mut self, kind: UnitKind, pos: Vec2) -> bool {
        let s = self.unit_spawn(&self.enemy_kinds, kind, pos, -1.0);
        if self.enemies.push(s).is_some() {
            return true;
        }
        gates::absorb(&mut self.enemies, None, s.pos, 1)
    }

    pub fn allies(&self) -> &UnitPool {
        &self.allies
    }

    pub fn enemies(&self) -> &UnitPool {
        &self.enemies
    }

    /// Mutable pool access for tests, tools and editor setups.
    pub fn allies_mut(&mut self) -> &mut UnitPool {
        &mut self.allies
    }

    pub fn enemies_mut(&mut self) -> &mut UnitPool {
        &mut self.enemies
    }

    pub fn gates(&self) -> &[Gate] {
        &self.gates
    }

    pub fn ally_grid(&self) -> &Grid {
        &self.ally_grid
    }

    /// Events produced by the last tick.
    pub fn events(&self) -> &[SimEvent] {
        self.events.as_slice()
    }

    pub fn events_dropped(&self) -> u32 {
        self.events.dropped()
    }

    pub fn cannon_x(&self) -> f32 {
        self.cannon_x
    }

    pub fn weapon(&self) -> WeaponKind {
        self.weapon
    }

    pub fn base_hp(&self) -> u32 {
        self.base_hp
    }

    pub fn player_hp(&self) -> u32 {
        self.player_hp
    }

    pub fn score(&self) -> u64 {
        self.scoring.score
    }

    pub fn scoring(&self) -> &Scoring {
        &self.scoring
    }

    pub fn outcome(&self) -> Outcome {
        self.outcome
    }

    pub fn lost_weight(&self) -> u64 {
        self.lost_weight
    }

    pub fn lane_len(&self) -> f32 {
        self.lane_len
    }

    pub fn half_w(&self) -> f32 {
        self.half_w
    }

    /// Number of ticks run so far.
    pub fn tick_count(&self) -> u32 {
        self.tick
    }

    /// Simulated time in seconds.
    pub fn time(&self) -> f32 {
        self.tick as f32 * DT
    }

    /// FNV-1a hash of the gameplay state, for determinism and replay tests.
    pub fn state_hash(&self) -> u64 {
        let mut h = Fnv(0xcbf2_9ce4_8422_2325);
        h.u64(self.tick as u64);
        h.u64(self.base_hp as u64);
        h.u64(self.player_hp as u64);
        h.u64(self.scoring.score);
        h.u64(self.cannon_x.to_bits() as u64);
        for pool in [&self.allies, &self.enemies] {
            h.u64(pool.len() as u64);
            for i in 0..pool.len() {
                h.u64(pool.pos[i].x.to_bits() as u64 | (pool.pos[i].y.to_bits() as u64) << 32);
                h.u64(
                    pool.weight[i] as u64 | (pool.hp[i] as u64) << 32 | (pool.kind[i] as u64) << 48,
                );
                h.u64(pool.gate_mask[i]);
            }
        }
        h.0
    }
}

struct Fnv(u64);

impl Fnv {
    fn u64(&mut self, v: u64) {
        for b in v.to_le_bytes() {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

/// Step 5: forward at the kind's speed, lateral velocity damped, lane walls clamp.
fn move_pool(
    pool: &mut UnitPool,
    kinds: &[KindDef; UnitKind::COUNT],
    dir: f32,
    damp: f32,
    half_w: f32,
) {
    for i in 0..pool.len() {
        let d = kinds[pool.kind[i] as usize];
        let v = &mut pool.vel[i];
        v.x *= damp;
        v.y = d.speed * dir;
        let p = &mut pool.pos[i];
        *p += *v * DT;
        let lim = half_w - d.radius;
        if p.x < -lim {
            p.x = -lim;
            v.x = v.x.max(0.0);
        } else if p.x > lim {
            p.x = lim;
            v.x = v.x.min(0.0);
        }
    }
}

/// Fixed-radius same-team push: overlap → lateral velocity kick plus a small
/// positional correction along the lane. Reads positions, writes into a
/// scratch buffer, then applies, so the result doesn't depend on order.
fn separate(pool: &mut UnitPool, grid: &Grid, push: &mut [Vec2], strength: f32) {
    let n = pool.len();
    let max_r = grid.max_radius();
    // Walk units in cell order so consecutive queries touch the same memory.
    let (items, item_pos, item_r) = grid.items(n);
    for k in 0..n {
        let i = items[k] as usize;
        let pi = item_pos[k];
        let ri = item_r[k];
        let mut acc = Vec2::ZERO;
        let mut stacked = 0.0f32;
        grid.query_with(pi, ri + max_r, |j, pj, rj| {
            // Branch-free: whether two units overlap is a coin flip in a
            // crowd, so a branch here mispredicts constantly.
            let rr = ri + rj;
            let d = pi - pj;
            let d2 = d.length_squared();
            let dist = d2.sqrt();
            let w = (rr - dist).max(0.0) / dist.max(1e-6);
            acc += d * w;
            // Exactly stacked units (d = 0) get no push above; split them
            // deterministically by index. Rare, so this branch predicts well.
            if d2 == 0.0 && j != i {
                stacked += if i < j { -rr } else { rr };
            }
        });
        acc.x += stacked;
        push[i] = acc;
    }
    for ((v, p), q) in pool.vel.iter_mut().zip(pool.pos.iter_mut()).zip(&push[..n]) {
        v.x += q.x * strength;
        p.y += q.y * 0.25;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixty_ticks_is_one_second() {
        let level = LevelDef::empty(60.0, 6.0, 1);
        let mut sim = Sim::with_level(&level, &Tuning::builtin(), &Weapons::builtin());
        for _ in 0..TICK_HZ {
            sim.tick();
        }
        assert_eq!(sim.tick_count(), TICK_HZ);
        assert!((sim.time() - 1.0).abs() < 1e-4);
    }
}
