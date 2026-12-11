//! Presentation layer driven by sim events (PLAN.md §5): particles, screen
//! shake and popup requests. All numbers come from `data/juice.ron`.
//!
//! The sim emits hundreds of `Clash` events per tick, so the bridge first
//! boils a frame's events down into [`FrameFx`] (counts plus a few sampled
//! positions) and this module reacts to that, never to raw events.

use bevy::prelude::*;
use serde::Deserialize;
use swarm_sim::MAX_GATES;

use crate::{
    app_state::{AppState, InGame},
    render::instancing::{Batch, UnitInstance, UnitInstances},
    sim_bridge::Game,
};

pub const JUICE_RON: &str = include_str!("../../../data/juice.ron");

#[derive(Resource, Deserialize, Clone, Debug)]
pub struct Juice {
    pub shake_decay: f32,
    pub shake_offset: f32,
    pub shake_roll: f32,
    pub shake_fire: f32,
    pub shake_gate: f32,
    pub shake_base_hit: f32,
    pub shake_player_hit: f32,
    pub shake_wave: f32,
    pub shake_win: f32,
    pub shake_lose: f32,
    pub clash_samples: usize,
    pub clash_sparks: usize,
    pub shake_per_clash: f32,
    pub shake_clash_cap: f32,
    pub gate_sparks: usize,
    pub muzzle_sparks: usize,
    pub base_hit_chunks: usize,
    pub win_sparks: usize,
    pub win_confetti: usize,
    pub lose_sparks: usize,
    pub gravity: f32,
    pub popup_life: f32,
    pub popup_rise: f32,
    pub popup_gate_cooldown: f32,
    pub counter_rate: f32,
    pub counter_pulse: f32,
}

impl Juice {
    pub fn builtin() -> Self {
        ron::from_str(JUICE_RON).expect("data/juice.ron must parse")
    }
}

/// Max clash positions kept per frame.
pub const MAX_CLASH_SAMPLES: usize = 64;

#[derive(Clone, Copy, Default)]
pub struct GateFx {
    pub hits: u32,
    pub spawned: u32,
    pub x: f32,
    pub z: f32,
}

/// What happened in the sim this frame, boiled down. Filled by the bridge,
/// consumed (and cleared) by [`react_to_fx`].
#[derive(Resource)]
pub struct FrameFx {
    pub clashes: Vec<[f32; 2]>,
    pub clash_count: u32,
    pub gates: [GateFx; MAX_GATES],
    pub fired: u32,
    pub fired_x: f32,
    pub base_hits: u32,
    pub base_dmg: u32,
    pub player_hits: u32,
    pub player_dmg: u32,
    pub wave_started: bool,
    pub won: bool,
    pub lost: bool,
}

impl Default for FrameFx {
    fn default() -> Self {
        Self {
            clashes: Vec::with_capacity(MAX_CLASH_SAMPLES),
            clash_count: 0,
            gates: [GateFx::default(); MAX_GATES],
            fired: 0,
            fired_x: 0.0,
            base_hits: 0,
            base_dmg: 0,
            player_hits: 0,
            player_dmg: 0,
            wave_started: false,
            won: false,
            lost: false,
        }
    }
}

impl FrameFx {
    fn clear(&mut self) {
        self.clashes.clear();
        self.clash_count = 0;
        for g in &mut self.gates {
            *g = GateFx::default();
        }
        self.fired = 0;
        self.base_hits = 0;
        self.base_dmg = 0;
        self.player_hits = 0;
        self.player_dmg = 0;
        self.wave_started = false;
        self.won = false;
        self.lost = false;
    }
}

/// Camera shake: `trauma` in 0..1, offset ∝ trauma².
#[derive(Resource, Default)]
pub struct Shake {
    pub trauma: f32,
}

impl Shake {
    pub fn add(&mut self, t: f32) {
        self.trauma = (self.trauma + t).min(1.0);
    }
}

#[derive(Clone, Copy)]
pub enum PopupKind {
    /// "+N" (gate added soldiers).
    Plus(u32),
    /// "-N" (base damage).
    Minus(u32),
    Wave,
    LifeLost,
}

#[derive(Clone, Copy)]
pub struct PopupReq {
    pub world: Vec3,
    pub kind: PopupKind,
    pub color: Color,
    pub size: f32,
}

#[derive(Resource)]
pub struct PopupQueue(pub Vec<PopupReq>);

impl Default for PopupQueue {
    fn default() -> Self {
        Self(Vec::with_capacity(64))
    }
}

pub const MAX_PARTICLES: usize = 4096;

/// Fixed-capacity particle pool (SoA, no allocation after startup).
#[derive(Resource)]
pub struct Particles {
    pos: Vec<Vec3>,
    vel: Vec<Vec3>,
    life: Vec<f32>,
    max_life: Vec<f32>,
    size: Vec<f32>,
    color: Vec<[f32; 4]>,
    grav: Vec<f32>,
    rng: u32,
}

impl Default for Particles {
    fn default() -> Self {
        let n = MAX_PARTICLES;
        Self {
            pos: Vec::with_capacity(n),
            vel: Vec::with_capacity(n),
            life: Vec::with_capacity(n),
            max_life: Vec::with_capacity(n),
            size: Vec::with_capacity(n),
            color: Vec::with_capacity(n),
            grav: Vec::with_capacity(n),
            rng: 0x1234_5678,
        }
    }
}

impl Particles {
    pub fn len(&self) -> usize {
        self.pos.len()
    }

    pub fn clear(&mut self) {
        self.pos.clear();
        self.vel.clear();
        self.life.clear();
        self.max_life.clear();
        self.size.clear();
        self.color.clear();
        self.grav.clear();
    }

    /// Uniform random in 0..1 (xorshift32).
    fn rnd(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    fn rnd_signed(&mut self) -> f32 {
        self.rnd() * 2.0 - 1.0
    }

    pub fn emit(&mut self, pos: Vec3, vel: Vec3, life: f32, size: f32, color: [f32; 4], grav: f32) {
        if self.pos.len() >= MAX_PARTICLES {
            return;
        }
        self.pos.push(pos);
        self.vel.push(vel);
        self.life.push(life);
        self.max_life.push(life);
        self.size.push(size);
        self.color.push(color);
        self.grav.push(grav);
    }

    /// A spray of `n` particles from `at`: random direction in a cone around
    /// +Y of half-width `spread`, speed in `speed.0..speed.1`.
    #[allow(clippy::too_many_arguments)]
    pub fn burst(
        &mut self,
        at: Vec3,
        n: usize,
        speed: (f32, f32),
        up: f32,
        spread: f32,
        life: (f32, f32),
        size: (f32, f32),
        colors: &[[f32; 4]],
        grav: f32,
    ) {
        for _ in 0..n {
            let (dx, dz) = (self.rnd_signed(), self.rnd_signed());
            let sp = speed.0 + (speed.1 - speed.0) * self.rnd();
            let vel = Vec3::new(dx * spread, up * (0.5 + self.rnd()), dz * spread)
                .normalize_or_zero()
                * sp;
            let l = life.0 + (life.1 - life.0) * self.rnd();
            let sz = size.0 + (size.1 - size.0) * self.rnd();
            let c = colors[(self.rnd() * colors.len() as f32) as usize % colors.len()];
            self.emit(at, vel, l, sz, c, grav);
        }
    }

    fn update(&mut self, dt: f32) {
        let mut i = 0;
        while i < self.pos.len() {
            self.life[i] -= dt;
            if self.life[i] <= 0.0 {
                self.pos.swap_remove(i);
                self.vel.swap_remove(i);
                self.life.swap_remove(i);
                self.max_life.swap_remove(i);
                self.size.swap_remove(i);
                self.color.swap_remove(i);
                self.grav.swap_remove(i);
                continue;
            }
            let g = self.grav[i];
            self.vel[i].y -= g * dt;
            let drag = (1.0 - 1.6 * dt).max(0.0);
            self.vel[i].x *= drag;
            self.vel[i].z *= drag;
            let v = self.vel[i];
            self.pos[i] += v * dt;
            if self.pos[i].y < 0.06 && self.vel[i].y < 0.0 {
                self.pos[i].y = 0.06;
                self.vel[i].y *= -0.3;
                self.vel[i].x *= 0.6;
                self.vel[i].z *= 0.6;
            }
            i += 1;
        }
    }
}

pub const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const GOLD: [f32; 4] = [1.0, 0.85, 0.25, 1.0];
const ALLY_SPARK: [f32; 4] = [0.35, 0.75, 1.0, 1.0];
const ENEMY_SPARK: [f32; 4] = [1.0, 0.35, 0.2, 1.0];
const GOOD_GATE: [f32; 4] = [0.4, 0.85, 1.0, 1.0];
const BAD_GATE: [f32; 4] = [1.0, 0.3, 0.35, 1.0];
const STONE: [f32; 4] = [0.75, 0.7, 0.65, 1.0];
const CONFETTI: [[f32; 4]; 6] = [
    [1.0, 0.3, 0.4, 1.0],
    [0.3, 0.8, 1.0, 1.0],
    [1.0, 0.85, 0.2, 1.0],
    [0.5, 1.0, 0.45, 1.0],
    [0.85, 0.5, 1.0, 1.0],
    [1.0, 1.0, 1.0, 1.0],
];

pub struct JuicePlugin;

impl Plugin for JuicePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Juice::builtin())
            .init_resource::<FrameFx>()
            .init_resource::<Shake>()
            .init_resource::<PopupQueue>()
            .init_resource::<Particles>()
            .add_systems(OnEnter(AppState::Playing), clear_on_new_level)
            .add_systems(
                Update,
                (react_to_fx, update_particles)
                    .chain()
                    .after(crate::sim_bridge::step_sim)
                    .run_if(in_state(InGame)),
            );
    }
}

fn clear_on_new_level(
    game: Res<Game>,
    mut seen: Local<Option<u32>>,
    mut particles: ResMut<Particles>,
    mut shake: ResMut<Shake>,
    mut fx: ResMut<FrameFx>,
) {
    // Resuming from pause re-enters Playing: only reset on a freshly loaded level.
    if *seen != Some(game.generation) {
        *seen = Some(game.generation);
        particles.clear();
        shake.trauma = 0.0;
        fx.clear();
    }
}

/// Per-gate popup throttle: spawned soldiers accumulate and show as one "+N".
struct GatePopups {
    pending: [u32; MAX_GATES],
    cooldown: [f32; MAX_GATES],
    at: [Vec2; MAX_GATES],
    base_pending: u32,
    base_cooldown: f32,
}

impl Default for GatePopups {
    fn default() -> Self {
        Self {
            pending: [0; MAX_GATES],
            cooldown: [0.0; MAX_GATES],
            at: [Vec2::ZERO; MAX_GATES],
            base_pending: 0,
            base_cooldown: 0.0,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn react_to_fx(
    time: Res<Time<Virtual>>,
    mut gp: Local<GatePopups>,
    game: Res<Game>,
    j: Res<Juice>,
    mut fx: ResMut<FrameFx>,
    mut particles: ResMut<Particles>,
    mut shake: ResMut<Shake>,
    mut popups: ResMut<PopupQueue>,
) {
    let sim = &game.sim;
    let lane = sim.lane_len();

    if fx.fired > 0 {
        let at = Vec3::new(fx.fired_x, 0.9, 0.6);
        let n = j.muzzle_sparks.min(fx.fired as usize * j.muzzle_sparks);
        particles.burst(
            at,
            n,
            (3.0, 6.0),
            0.3,
            1.0,
            (0.12, 0.25),
            (0.06, 0.1),
            &[GOLD, WHITE],
            4.0,
        );
        shake.add(j.shake_fire);
    }

    for (id, g) in fx.gates.iter().enumerate() {
        if g.hits == 0 {
            continue;
        }
        let good = sim
            .gates()
            .get(id)
            .map(|gate| gate.op.is_good())
            .unwrap_or(true);
        let col = if good { GOOD_GATE } else { BAD_GATE };
        let at = Vec3::new(g.x, 1.0, g.z);
        let n = (j.gate_sparks as u32 * g.hits.min(4)) as usize;
        particles.burst(
            at,
            n,
            (2.5, 6.5),
            1.2,
            1.0,
            (0.3, 0.6),
            (0.08, 0.16),
            &[col, WHITE],
            j.gravity * 0.5,
        );
        shake.add(j.shake_gate * g.hits.min(3) as f32);
        gp.pending[id] += g.spawned;
        gp.at[id] = Vec2::new(g.x, g.z);
    }
    let dt = time.delta_secs().min(0.1);
    for id in 0..MAX_GATES {
        gp.cooldown[id] -= dt;
        if gp.pending[id] > 0 && gp.cooldown[id] <= 0.0 {
            let n = gp.pending[id];
            gp.pending[id] = 0;
            gp.cooldown[id] = j.popup_gate_cooldown;
            popups.0.push(PopupReq {
                world: Vec3::new(gp.at[id].x, 2.8, gp.at[id].y),
                kind: PopupKind::Plus(n),
                color: Color::srgb(0.65, 1.0, 0.75),
                size: 1.0 + (n as f32).log10().max(0.0) * 0.3,
            });
        }
    }

    if fx.clash_count > 0 {
        let n = fx.clashes.len().min(j.clash_samples);
        for &[x, z] in &fx.clashes[..n] {
            let at = Vec3::new(x, 0.6, z);
            particles.burst(
                at,
                j.clash_sparks,
                (1.5, 4.5),
                1.0,
                1.0,
                (0.2, 0.45),
                (0.06, 0.13),
                &[ENEMY_SPARK, ALLY_SPARK, WHITE],
                j.gravity,
            );
        }
        shake.add((j.shake_per_clash * fx.clash_count as f32).min(j.shake_clash_cap));
    }

    if fx.base_hits > 0 {
        let at = Vec3::new(0.0, 1.8, lane - 1.4);
        particles.burst(
            at,
            j.base_hit_chunks * fx.base_hits.min(3) as usize,
            (3.0, 8.0),
            1.0,
            1.6,
            (0.5, 0.9),
            (0.12, 0.26),
            &[STONE, [0.55, 0.5, 0.48, 1.0], GOLD],
            j.gravity,
        );
        shake.add(j.shake_base_hit);
        gp.base_pending += fx.base_dmg;
    }
    gp.base_cooldown -= dt;
    if gp.base_pending > 0 && gp.base_cooldown <= 0.0 {
        popups.0.push(PopupReq {
            world: Vec3::new(0.0, 5.5, lane - 1.0),
            kind: PopupKind::Minus(gp.base_pending),
            color: Color::srgb(1.0, 0.85, 0.3),
            size: 1.1,
        });
        gp.base_pending = 0;
        gp.base_cooldown = j.popup_gate_cooldown;
    }

    if fx.player_hits > 0 {
        shake.add(j.shake_player_hit);
        popups.0.push(PopupReq {
            world: Vec3::new(sim.cannon_x(), 2.6, 0.0),
            kind: PopupKind::LifeLost,
            color: Color::srgb(1.0, 0.3, 0.3),
            size: 1.2,
        });
        particles.burst(
            Vec3::new(sim.cannon_x(), 0.8, 0.0),
            30,
            (3.0, 8.0),
            1.0,
            1.6,
            (0.3, 0.6),
            (0.1, 0.2),
            &[BAD_GATE, WHITE],
            j.gravity,
        );
    }

    if fx.wave_started {
        shake.add(j.shake_wave);
        popups.0.push(PopupReq {
            world: Vec3::new(0.0, 3.0, lane * 0.62),
            kind: PopupKind::Wave,
            color: Color::srgb(1.0, 0.35, 0.3),
            size: 1.0,
        });
    }

    if fx.won {
        shake.add(j.shake_win);
        let at = Vec3::new(0.0, 2.5, lane - 1.4);
        particles.burst(
            at,
            j.win_sparks,
            (5.0, 15.0),
            1.0,
            2.0,
            (0.7, 1.4),
            (0.14, 0.34),
            &[STONE, GOLD, ENEMY_SPARK, WHITE],
            j.gravity,
        );
        for k in 0..2 {
            let x = if k == 0 { -1.0 } else { 1.0 } * sim.half_w() * 0.6;
            particles.burst(
                Vec3::new(x, 3.0, lane * 0.55),
                j.win_confetti / 2,
                (4.0, 11.0),
                2.0,
                1.2,
                (1.2, 2.2),
                (0.1, 0.2),
                &CONFETTI,
                7.0,
            );
        }
    }
    if fx.lost {
        shake.add(j.shake_lose);
        particles.burst(
            Vec3::new(sim.cannon_x(), 1.0, 0.0),
            j.lose_sparks,
            (4.0, 11.0),
            1.0,
            1.5,
            (0.5, 1.0),
            (0.12, 0.28),
            &[BAD_GATE, [0.3, 0.3, 0.3, 1.0], WHITE],
            j.gravity,
        );
    }
    fx.clear();
}

fn update_particles(
    time: Res<Time<Virtual>>,
    mut particles: ResMut<Particles>,
    mut out: ResMut<UnitInstances>,
) {
    let dt = time.delta_secs().min(0.05);
    particles.update(dt);
    let list = &mut out.lists[Batch::Particles as usize];
    list.clear();
    let n = particles.len().min(list.capacity());
    for i in 0..n {
        let fade = (particles.life[i] / particles.max_life[i]).clamp(0.0, 1.0);
        // Hold full size for the first half of life, then shrink away.
        let s = particles.size[i] * (fade * 2.0).min(1.0);
        let p = particles.pos[i];
        list.push(UnitInstance {
            pos_yaw: [p.x, p.y, p.z, 0.0],
            scale_flash: [s, 0.0, 99.0, -1000.0],
            color: particles.color[i],
        });
    }
}
