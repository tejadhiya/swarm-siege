//! `cargo run -p level_check --release`
//!
//! For every campaign level:
//! 1. a "human" bot must win with at least [`MIN_LIVES_LEFT`] of its lives
//!    left. It plays like a casual player: it re-aims only every
//!    [`HUMAN_REACTION_TICKS`] (half a second), aims where gates are
//!    *now* rather than predicting sliding gates, and misses its aim by up to
//!    [`HUMAN_AIM_ERROR`] world units. It always holds fire.
//! 2. an idle player (never fires) must not win, so the level can't be
//!    cleared by doing nothing.
//!
//! 3. at its peak the lane must hold at least [`MIN_VISIBLE_ENEMIES`] enemies
//!    (measured with the idle player), so the threat is always visible.
//!
//! A "perfect" bot (fast re-aim, predicts sliding gates) is reported too, as
//! the skill ceiling.
//!
//! Exits non-zero if any level fails.

use std::process::ExitCode;

use swarm_sim::{DT, GateOp, Input, LevelDef, Outcome, Sim, TICK_HZ, Tuning, Weapons, campaign};

/// Give up after this many simulated seconds.
const TIME_LIMIT_S: u32 = 180;
/// Lateral candidates the bot considers each decision.
const SAMPLES: usize = 41;
/// The perfect bot re-aims this often (ticks).
const PERFECT_REACTION_TICKS: u32 = 6;
/// The human bot re-aims this often (ticks).
const HUMAN_REACTION_TICKS: u32 = 30;
/// The human bot's aim is off by up to this much (world units).
const HUMAN_AIM_ERROR: f32 = 1.2;
/// The human bot must finish with at least this fraction of its lives.
const MIN_LIVES_LEFT: f32 = 0.4;
/// An idle player must see at least this many enemies on the lane at once,
/// so every level visibly sends a mob at the cannon.
const MIN_VISIBLE_ENEMIES: u64 = 25;

#[derive(Clone, Copy, PartialEq)]
enum Player {
    Perfect,
    Human,
    Idle,
}

struct RunResult {
    outcome: Outcome,
    secs: f32,
    score: u64,
    peak_army: u64,
    peak_enemies: u64,
    base_hp: u32,
    player_hp: u32,
}

fn main() -> ExitCode {
    let tuning = Tuning::builtin();
    let weapons = Weapons::builtin();
    let mut failures = 0;
    println!(
        "{:<20} | {:>6} {:>6} {:>6} {:>6} {:>6} {:>7} | {:>6} {:>6} {:>7} | idle",
        "level", "human", "time s", "army", "foes", "lives", "score", "perf", "time s", "lives"
    );
    for i in 0..campaign::len() {
        let level = campaign::level(i);
        let human = play(&level, &tuning, &weapons, Player::Human);
        let perfect = play(&level, &tuning, &weapons, Player::Perfect);
        let idle = play(&level, &tuning, &weapons, Player::Idle);
        let lives_ok = human.player_hp as f32 >= level.player_hp as f32 * MIN_LIVES_LEFT;
        let threat_ok = idle.peak_enemies >= MIN_VISIBLE_ENEMIES;
        let ok =
            human.outcome == Outcome::Won && lives_ok && idle.outcome != Outcome::Won && threat_ok;
        if !ok {
            failures += 1;
        }
        println!(
            "{:<20} | {:>6} {:>6.1} {:>6} {:>6} {:>3}/{:<2} {:>7} | {:>6} {:>6.1} {:>3}/{:<3} | {:?}{}",
            level.name,
            format!("{:?}", human.outcome),
            human.secs,
            human.peak_army,
            idle.peak_enemies,
            human.player_hp,
            level.player_hp,
            human.score,
            format!("{:?}", perfect.outcome),
            perfect.secs,
            perfect.player_hp,
            level.player_hp,
            idle.outcome,
            if ok { "" } else { "   <-- FAIL" }
        );
        let _ = human.base_hp;
    }
    if failures == 0 {
        println!("level_check: all {} levels OK", campaign::len());
        ExitCode::SUCCESS
    } else {
        println!("level_check: {failures} level(s) failed");
        ExitCode::FAILURE
    }
}

fn play(level: &LevelDef, tuning: &Tuning, weapons: &Weapons, player: Player) -> RunResult {
    let mut sim = Sim::with_level(level, tuning, weapons);
    let speed = tuning.ally_kinds.normal.speed;
    let mut peak_army = 0;
    let mut peak_enemies = 0;
    let mut target_x = 0.0;
    let fire = player != Player::Idle;
    // Deterministic aim noise, independent of the sim's RNG.
    let mut noise = level.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    for t in 0..TIME_LIMIT_S * TICK_HZ {
        match player {
            Player::Perfect if t % PERFECT_REACTION_TICKS == 0 => {
                target_x = best_x(&sim, speed, tuning.cannon_muzzle_z, true);
            }
            Player::Human if t % HUMAN_REACTION_TICKS == 0 => {
                noise ^= noise << 13;
                noise ^= noise >> 7;
                noise ^= noise << 17;
                let err =
                    ((noise >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * HUMAN_AIM_ERROR;
                target_x = best_x(&sim, speed, tuning.cannon_muzzle_z, false) + err;
            }
            _ => {}
        }
        sim.set_input(Input {
            target_x,
            fire,
            weapon: None,
        });
        sim.tick();
        peak_army = peak_army.max(sim.allies().total_weight());
        peak_enemies = peak_enemies.max(sim.enemies().total_weight());
        if sim.outcome() != Outcome::Playing {
            break;
        }
    }
    RunResult {
        outcome: sim.outcome(),
        secs: sim.time(),
        score: sim.score(),
        peak_army,
        peak_enemies,
        base_hp: sim.base_hp(),
        player_hp: sim.player_hp(),
    }
}

/// Score each lateral position by what the gates would do to a unit fired
/// from there now (accounting for sliding gates), and pick the best. Ties go
/// to the position closest to the centre.
fn best_x(sim: &Sim, speed: f32, muzzle_z: f32, predict: bool) -> f32 {
    let hw = sim.half_w() - 0.3;
    let now = sim.time();
    let mut best = (f32::MIN, 0.0f32);
    for s in 0..SAMPLES {
        let x = -hw + 2.0 * hw * s as f32 / (SAMPLES - 1) as f32;
        let mut value = 1.0f32;
        for g in sim.gates() {
            let t = if predict {
                now + (g.z - muzzle_z) / speed + DT
            } else {
                now
            };
            let (off, active) = g.state_at(t);
            if !active || x < g.x_min + off || x > g.x_max + off {
                continue;
            }
            value *= match g.op {
                GateOp::Mul(k) => k as f32,
                GateOp::Add(_) => 1.4,
                GateOp::Sub(_) => 0.5,
                GateOp::Div(k) => 1.0 / k.max(1) as f32,
                GateOp::Kill => 0.0,
            };
        }
        let score = value - x.abs() * 1e-3;
        if score > best.0 {
            best = (score, x);
        }
    }
    best.1
}
