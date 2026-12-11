//! `cargo run -p level_check --release`
//!
//! For every campaign level:
//! 1. a simple aiming bot (always firing, steering toward the best gates) must
//!    win inside the time limit, and
//! 2. an idle player (never fires) must not win, so the level can't be
//!    cleared by doing nothing.
//!
//! Exits non-zero if any level fails.

use std::process::ExitCode;

use swarm_sim::{DT, GateOp, Input, LevelDef, Outcome, Sim, TICK_HZ, Tuning, Weapons, campaign};

/// Give up after this many simulated seconds.
const TIME_LIMIT_S: u32 = 180;
/// Lateral candidates the bot considers each decision.
const SAMPLES: usize = 41;
/// The bot re-aims this often (ticks).
const DECIDE_EVERY: u32 = 6;

struct RunResult {
    outcome: Outcome,
    secs: f32,
    score: u64,
    peak_army: u64,
    base_hp: u32,
    player_hp: u32,
}

fn main() -> ExitCode {
    let tuning = Tuning::builtin();
    let weapons = Weapons::builtin();
    let mut failures = 0;
    println!(
        "{:<22} {:>6} {:>7} {:>7} {:>6} {:>6} {:>6}  idle",
        "level", "result", "time s", "score", "army", "base", "lives"
    );
    for i in 0..campaign::len() {
        let level = campaign::level(i);
        let bot = play(&level, &tuning, &weapons, true);
        let idle = play(&level, &tuning, &weapons, false);
        let ok = bot.outcome == Outcome::Won && idle.outcome != Outcome::Won;
        if !ok {
            failures += 1;
        }
        println!(
            "{:<22} {:>6} {:>7.1} {:>7} {:>6} {:>6} {:>6}  {:?}{}",
            level.name,
            format!("{:?}", bot.outcome),
            bot.secs,
            bot.score,
            bot.peak_army,
            bot.base_hp,
            bot.player_hp,
            idle.outcome,
            if ok { "" } else { "   <-- FAIL" }
        );
    }
    if failures == 0 {
        println!("level_check: all {} levels OK", campaign::len());
        ExitCode::SUCCESS
    } else {
        println!("level_check: {failures} level(s) failed");
        ExitCode::FAILURE
    }
}

fn play(level: &LevelDef, tuning: &Tuning, weapons: &Weapons, fire: bool) -> RunResult {
    let mut sim = Sim::with_level(level, tuning, weapons);
    let speed = tuning.ally_kinds.normal.speed;
    let mut peak_army = 0;
    let mut target_x = 0.0;
    for t in 0..TIME_LIMIT_S * TICK_HZ {
        if fire && t % DECIDE_EVERY == 0 {
            target_x = best_x(&sim, speed, tuning.cannon_muzzle_z);
        }
        sim.set_input(Input {
            target_x,
            fire,
            weapon: None,
        });
        sim.tick();
        peak_army = peak_army.max(sim.allies().total_weight());
        if sim.outcome() != Outcome::Playing {
            break;
        }
    }
    RunResult {
        outcome: sim.outcome(),
        secs: sim.time(),
        score: sim.score(),
        peak_army,
        base_hp: sim.base_hp(),
        player_hp: sim.player_hp(),
    }
}

/// Score each lateral position by what the gates would do to a unit fired
/// from there now (accounting for sliding gates), and pick the best. Ties go
/// to the position closest to the centre.
fn best_x(sim: &Sim, speed: f32, muzzle_z: f32) -> f32 {
    let hw = sim.half_w() - 0.3;
    let now = sim.time();
    let mut best = (f32::MIN, 0.0f32);
    for s in 0..SAMPLES {
        let x = -hw + 2.0 * hw * s as f32 / (SAMPLES - 1) as f32;
        let mut value = 1.0f32;
        for g in sim.gates() {
            let t = now + (g.z - muzzle_z) / speed + DT;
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
