//! Bridge between Bevy and `swarm_sim` (PLAN.md §1.4, §3.3, §6.1).
//!
//! * Input (mouse drag/hold, A/D + Space) becomes a `swarm_sim::Input`.
//! * The sim runs on a fixed 60 Hz tick from an accumulator fed by virtual
//!   time (so pausing freezes it), with at most [`MAX_CATCH_UP`] ticks per
//!   frame so a slow frame can't spiral.
//! * Each frame the unit pools are interpolated between `prev_pos` and `pos`
//!   by `alpha` into the preallocated instance lists the renderer uploads.

use bevy::{prelude::*, window::PrimaryWindow};
use swarm_sim::{
    DT, Input, LevelDef, MAX_GATES, Outcome, Sim, SimEvent, Tuning, UnitKind, UnitPool, Weapons,
    campaign,
};

use crate::{
    app_state::{AppState, InGame},
    juice::{FrameFx, MAX_CLASH_SAMPLES, MAX_PARTICLES},
    render::instancing::{Batch, UnitInstance, UnitInstances},
};

/// Most sim ticks run in one frame before we drop time instead.
const MAX_CATCH_UP: u32 = 4;
/// Keyboard cannon speed, world units per second.
const KEY_SLIDE_SPEED: f32 = 10.0;
/// Seconds between the base falling (or the last life lost) and the results screen.
const RESULTS_DELAY: f32 = 1.2;

/// The running level.
#[derive(Resource)]
pub struct Game {
    pub sim: Sim,
    pub level: LevelDef,
    pub level_idx: usize,
    tuning: Tuning,
    weapons: Weapons,
    /// Bumped every time a level is (re)loaded so the scene can rebuild.
    pub generation: u32,
    acc: f32,
    /// Render interpolation factor between the last two ticks.
    pub alpha: f32,
    /// Real seconds since the sim reached an outcome.
    end_timer: f32,
    /// 1.0 right after a gate is passed, decays to 0 (label pulse).
    pub gate_pulse: [f32; MAX_GATES],
    pub base_flash: f32,
    pub recoil: f32,
    pub peak_army: u64,
}

impl Game {
    fn new(level_idx: usize, tuning: Tuning, weapons: Weapons) -> Self {
        let level = campaign::level(level_idx);
        Self {
            sim: Sim::with_level(&level, &tuning, &weapons),
            level,
            level_idx,
            tuning,
            weapons,
            generation: 0,
            acc: 0.0,
            alpha: 0.0,
            end_timer: 0.0,
            gate_pulse: [0.0; MAX_GATES],
            base_flash: 0.0,
            recoil: 0.0,
            peak_army: 0,
        }
    }

    /// (Re)start campaign level `idx`. Allocates; only called between runs.
    pub fn load(&mut self, idx: usize) {
        self.level_idx = idx.min(campaign::len() - 1);
        self.level = campaign::level(self.level_idx);
        self.sim = Sim::with_level(&self.level, &self.tuning, &self.weapons);
        self.generation = self.generation.wrapping_add(1);
        self.acc = 0.0;
        self.alpha = 0.0;
        self.end_timer = 0.0;
        self.gate_pulse = [0.0; MAX_GATES];
        self.base_flash = 0.0;
        self.recoil = 0.0;
        self.peak_army = 0;
    }
}

/// Campaign progress for this session (the save file arrives in Phase 6).
#[derive(Resource)]
pub struct Progress {
    /// Highest level index the player may pick. All tutorial levels start
    /// unlocked so any of them can be tried straight away.
    pub unlocked: usize,
    /// Level the menu will start.
    pub selected: usize,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            unlocked: campaign::len() - 1,
            selected: 0,
        }
    }
}

/// This frame's player intent.
#[derive(Resource, Default)]
pub struct PlayerInput {
    pub target_x: f32,
    pub fire: bool,
}

pub struct SimBridgePlugin;

impl Plugin for SimBridgePlugin {
    fn build(&self, app: &mut App) {
        let tuning = Tuning::builtin();
        let weapons = Weapons::builtin();
        app.insert_resource(UnitInstances::new(
            tuning.max_allies,
            tuning.max_enemies,
            MAX_PARTICLES,
        ))
        .insert_resource(Game::new(0, tuning, weapons))
        .init_resource::<Progress>()
        .init_resource::<PlayerInput>()
        .add_systems(OnEnter(InGame), reset_input)
        .add_systems(
            Update,
            (
                (gather_input, step_sim)
                    .chain()
                    .run_if(in_state(AppState::Playing)),
                fill_instances.after(step_sim).run_if(in_state(InGame)),
            ),
        );
    }
}

fn reset_input(mut input: ResMut<PlayerInput>, game: Res<Game>) {
    input.target_x = game.sim.cannon_x();
    input.fire = false;
}

/// Mouse: hold the left button to fire, and the cannon follows the cursor
/// while it is held. Keyboard: A/D or arrows slide, Space fires.
fn gather_input(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    game: Res<Game>,
    mut input: ResMut<PlayerInput>,
) {
    let hw = game.sim.half_w();
    let dt = time.delta_secs().min(0.1);
    let mut dir = 0.0;
    if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
        dir -= 1.0;
    }
    if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
        dir += 1.0;
    }
    if dir != 0.0 {
        input.target_x = (input.target_x + dir * KEY_SLIDE_SPEED * dt).clamp(-hw, hw);
    }

    let held = mouse.pressed(MouseButton::Left);
    if held
        && let Ok(win) = window.single()
        && let Some(cursor) = win.cursor_position()
        && let Ok((cam, cam_tf)) = camera.single()
        && let Ok(ray) = cam.viewport_to_world(cam_tf, cursor)
        && ray.direction.y.abs() > 1e-4
    {
        let t = -ray.origin.y / ray.direction.y;
        if t > 0.0 {
            input.target_x = (ray.origin.x + ray.direction.x * t).clamp(-hw, hw);
        }
    }
    input.fire = held || keys.pressed(KeyCode::Space);
}

pub fn step_sim(
    time: Res<Time<Virtual>>,
    real: Res<Time<Real>>,
    input: Res<PlayerInput>,
    mut game: ResMut<Game>,
    mut progress: ResMut<Progress>,
    mut fx: ResMut<FrameFx>,
    mut next: ResMut<NextState<AppState>>,
) {
    let game = &mut *game;
    let rdt = real.delta_secs().min(0.1);
    // Presentation decays run on real time.
    for p in &mut game.gate_pulse {
        *p = (*p - rdt * 3.0).max(0.0);
    }
    game.base_flash = (game.base_flash - rdt * 4.0).max(0.0);
    game.recoil = (game.recoil - rdt * 8.0).max(0.0);

    if game.sim.outcome() != Outcome::Playing {
        game.alpha = 1.0;
        game.end_timer += rdt;
        if game.end_timer >= RESULTS_DELAY {
            if game.sim.outcome() == Outcome::Won {
                progress.unlocked = progress
                    .unlocked
                    .max((game.level_idx + 1).min(campaign::len() - 1));
            }
            next.set(AppState::Results);
        }
        return;
    }

    game.acc += time.delta_secs();
    let mut ticks = 0;
    while game.acc >= DT && ticks < MAX_CATCH_UP {
        game.acc -= DT;
        ticks += 1;
        game.sim.set_input(Input {
            target_x: input.target_x,
            fire: input.fire,
            weapon: None,
        });
        let t0 = game.sim.time();
        game.sim.tick();
        let t1 = game.sim.time();
        if game.level.waves.iter().any(|w| w.at > t0 && w.at <= t1) {
            fx.wave_started = true;
        }
        for e in game.sim.events() {
            match *e {
                SimEvent::GatePassed {
                    gate,
                    x,
                    z,
                    spawned,
                } => {
                    game.gate_pulse[gate as usize] = 1.0;
                    let g = &mut fx.gates[gate as usize];
                    g.hits += 1;
                    g.spawned += spawned as u32;
                    g.x = x;
                    g.z = z;
                }
                SimEvent::BaseHit { dmg, .. } => {
                    game.base_flash = 1.0;
                    fx.base_hits += 1;
                    fx.base_dmg += dmg;
                }
                SimEvent::Fired { x, .. } => {
                    game.recoil = 1.0;
                    fx.fired += 1;
                    fx.fired_x = x;
                }
                SimEvent::Clash { x, z, .. } => {
                    fx.clash_count += 1;
                    if fx.clashes.len() < MAX_CLASH_SAMPLES {
                        fx.clashes.push([x, z]);
                    }
                }
                SimEvent::PlayerHit { dmg } => {
                    fx.player_hits += 1;
                    fx.player_dmg += dmg;
                }
                SimEvent::BaseDestroyed => fx.won = true,
                SimEvent::LevelLost => fx.lost = true,
                _ => {}
            }
        }
        game.peak_army = game.peak_army.max(game.sim.allies().total_weight());
        if game.sim.outcome() != Outcome::Playing {
            break;
        }
    }
    if ticks == MAX_CATCH_UP {
        // Too far behind: drop the backlog instead of spiralling.
        game.acc = game.acc.min(DT);
    }
    game.alpha = (game.acc / DT).clamp(0.0, 1.0);
}

const ALLY_COLOR: [f32; 4] = [0.08, 0.45, 1.0, 1.0];
const ALLY_WEIGHT_COLOR: [f32; 4] = [0.35, 0.85, 1.0, 1.0];
const CHAMPION_COLOR: [f32; 4] = [1.0, 0.75, 0.1, 1.0];
const ENEMY_COLOR: [f32; 4] = [1.0, 0.18, 0.08, 1.0];
const ENEMY_BIG_COLOR: [f32; 4] = [0.6, 0.05, 0.12, 1.0];
const ENEMY_RUSHER_COLOR: [f32; 4] = [1.0, 0.5, 0.05, 1.0];

/// Mesh scale per unit of sim radius (the unit mesh is ~1 wide at scale 1).
const MESH_SCALE_PER_RADIUS: f32 = 3.0;

/// Interpolate both pools into the instance lists. No allocation: the lists
/// were created with the pool capacities.
fn fill_instances(game: Res<Game>, mut out: ResMut<UnitInstances>) {
    let sim = &game.sim;
    let alpha = game.alpha;
    let tick = sim.tick_count();
    let tuning = &game.tuning;
    let ally_r = tuning.ally_kinds.to_array().map(|k| k.radius);
    let enemy_r = tuning.enemy_kinds.to_array().map(|k| k.radius);
    let out = &mut *out;
    fill(
        &mut out.lists[Batch::Allies as usize],
        sim.allies(),
        &ally_r,
        alpha,
        tick,
        0.0,
        |kind, weight| match kind {
            UnitKind::Champion => CHAMPION_COLOR,
            _ if weight > 1 => ALLY_WEIGHT_COLOR,
            _ => ALLY_COLOR,
        },
    );
    fill(
        &mut out.lists[Batch::Enemies as usize],
        sim.enemies(),
        &enemy_r,
        alpha,
        tick,
        std::f32::consts::PI,
        |kind, _| match kind {
            UnitKind::Big | UnitKind::Heavy | UnitKind::Champion => ENEMY_BIG_COLOR,
            UnitKind::Rusher => ENEMY_RUSHER_COLOR,
            UnitKind::Normal => ENEMY_COLOR,
        },
    );
}

fn fill(
    list: &mut Vec<UnitInstance>,
    pool: &UnitPool,
    radius: &[f32; UnitKind::COUNT],
    alpha: f32,
    tick: u32,
    yaw: f32,
    color: impl Fn(UnitKind, u32) -> [f32; 4],
) {
    list.clear();
    let n = pool.len().min(list.capacity());
    for i in 0..n {
        let p = pool.prev_pos[i].lerp(pool.pos[i], alpha);
        let kind = pool.kind[i];
        let w = pool.weight[i];
        let lod = 1.0 + 0.15 * (w.max(1) as f32).log2();
        let scale = radius[kind as usize] * MESH_SCALE_PER_RADIUS * lod;
        let st = pool.spawn_tick[i];
        let age = (tick.wrapping_sub(st) as f32 + alpha) * DT;
        // Phase from spawn time and a little from x so gate clones don't bob in lockstep.
        let phase = (st as f32) * 0.37 + p.x * 2.3;
        list.push(UnitInstance {
            pos_yaw: [p.x, 0.0, p.y, yaw],
            scale_flash: [scale, pool.flash[i] as f32 / 6.0, age, phase],
            color: color(kind, w),
        });
    }
}
