//! Deterministic gameplay tests (PLAN.md §8, Phase 1).

use glam::Vec2;
use swarm_sim::*;

fn level_with_gates(gates: Vec<GateDef>) -> LevelDef {
    let mut l = LevelDef::empty(60.0, 6.0, 42);
    l.gates = gates;
    l
}

fn gate(z: f32, op: GateOp) -> GateDef {
    GateDef {
        z,
        x_min: -6.0,
        x_max: 6.0,
        op,
        motion: GateMotion::Static,
    }
}

fn sim(level: &LevelDef) -> Sim {
    Sim::with_level(level, &Tuning::builtin(), &Weapons::builtin())
}

fn run(sim: &mut Sim, ticks: u32) -> Vec<SimEvent> {
    let mut all = Vec::new();
    for _ in 0..ticks {
        sim.tick();
        all.extend_from_slice(sim.events());
    }
    all
}

#[test]
fn gate_x3_turns_one_unit_into_three() {
    let mut s = sim(&level_with_gates(vec![gate(5.0, GateOp::Mul(3))]));
    s.spawn_ally(UnitKind::Normal, Vec2::new(0.0, 4.5));
    let ev = run(&mut s, 30);
    assert_eq!(s.allies().len(), 3);
    assert_eq!(s.allies().total_weight(), 3);
    let passed: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            SimEvent::GatePassed { spawned, .. } => Some(*spawned),
            _ => None,
        })
        .collect();
    assert_eq!(passed, vec![2]);
}

#[test]
fn clones_do_not_retrigger_the_same_gate() {
    // Two gates with the same z would be one gate; use a second ×3 gate later
    // to prove clones still trigger *other* gates.
    let mut s = sim(&level_with_gates(vec![
        gate(5.0, GateOp::Mul(3)),
        gate(10.0, GateOp::Mul(3)),
    ]));
    s.spawn_ally(UnitKind::Normal, Vec2::new(0.0, 4.5));
    run(&mut s, 30); // past gate 0 only
    assert_eq!(s.allies().len(), 3);
    assert!(s.allies().gate_mask.iter().all(|m| m & 1 == 1));
    // Push every unit back behind gate 0 and walk through it again: no change.
    for p in s.allies_mut().pos.iter_mut() {
        p.y = 4.9;
    }
    run(&mut s, 10);
    assert_eq!(s.allies().len(), 3, "gate 0 must not fire twice");
    run(&mut s, 60); // through gate 1
    assert_eq!(s.allies().total_weight(), 9);
    assert!(s.gates()[0].hits_this_level == 1);
    assert!(s.gates()[1].hits_this_level == 3);
}

#[test]
fn ally_enemy_annihilate_one_for_one() {
    let mut s = sim(&LevelDef::empty(60.0, 6.0, 1));
    for i in 0..10 {
        let x = -4.5 + i as f32;
        s.spawn_ally(UnitKind::Normal, Vec2::new(x, 20.0));
        s.spawn_enemy(UnitKind::Normal, Vec2::new(x, 23.0));
    }
    let ev = run(&mut s, 60);
    assert_eq!(s.allies().len(), 0);
    assert_eq!(s.enemies().len(), 0);
    let clashed: u32 = ev
        .iter()
        .map(|e| match e {
            SimEvent::Clash { weight, .. } => *weight as u32,
            _ => 0,
        })
        .sum();
    assert_eq!(clashed, 10);
    assert_eq!(s.scoring().enemy_weight_killed, 10);
}

#[test]
fn weighted_ally_cancels_up_to_its_weight() {
    let mut s = sim(&LevelDef::empty(60.0, 6.0, 1));
    s.spawn_ally(UnitKind::Normal, Vec2::new(0.0, 20.0));
    s.allies_mut().weight[0] = 5;
    for i in 0..3 {
        s.spawn_enemy(UnitKind::Normal, Vec2::new(0.0, 21.0 + i as f32 * 0.6));
    }
    run(&mut s, 60);
    assert_eq!(s.enemies().len(), 0);
    assert_eq!(s.allies().len(), 1);
    assert_eq!(s.allies().weight[0], 2);
}

#[test]
fn champion_plows_through_and_loses_one_hp_per_enemy() {
    let mut s = sim(&LevelDef::empty(60.0, 6.0, 1));
    s.spawn_ally(UnitKind::Champion, Vec2::new(0.0, 20.0));
    for i in 0..5 {
        s.spawn_enemy(UnitKind::Normal, Vec2::new(-0.5 + i as f32 * 0.25, 22.0));
    }
    run(&mut s, 60);
    assert_eq!(s.enemies().len(), 0);
    assert_eq!(s.allies().len(), 1);
    let full = Tuning::builtin().ally_kinds.champion.hp;
    assert_eq!(s.allies().hp[0], full - 5);
}

#[test]
fn weight_absorbs_spawns_over_the_cap() {
    let mut t = Tuning::builtin();
    t.max_allies = 8;
    let level = level_with_gates(vec![gate(5.0, GateOp::Mul(3))]);
    let mut s = Sim::with_level(&level, &t, &Weapons::builtin());
    for i in 0..4 {
        s.spawn_ally(UnitKind::Normal, Vec2::new(-3.0 + 2.0 * i as f32, 4.8));
    }
    run(&mut s, 30);
    assert_eq!(s.allies().len(), 8, "bodies capped");
    assert_eq!(s.allies().total_weight(), 12, "soldiers kept as weight");
    assert_eq!(s.lost_weight(), 0);
}

#[test]
fn gate_spawn_budget_per_tick_turns_into_weight() {
    let mut t = Tuning::builtin();
    t.gate_spawns_per_tick = 10;
    let level = level_with_gates(vec![gate(5.0, GateOp::Mul(10))]);
    let mut s = Sim::with_level(&level, &t, &Weapons::builtin());
    for i in 0..4 {
        s.spawn_ally(UnitKind::Normal, Vec2::new(-3.0 + 2.0 * i as f32, 4.95));
    }
    s.tick();
    assert_eq!(s.allies().len(), 4 + 10);
    assert_eq!(s.allies().total_weight(), 40);
}

#[test]
fn red_gates_sub_div_kill() {
    // Div(2) halves exactly across a burst.
    let mut s = sim(&level_with_gates(vec![gate(5.0, GateOp::Div(2))]));
    for i in 0..10 {
        s.spawn_ally(UnitKind::Normal, Vec2::new(-4.5 + i as f32, 4.9));
    }
    run(&mut s, 10);
    assert_eq!(s.allies().total_weight(), 5);

    // Sub(3) takes 3 soldiers from a burst.
    let mut s = sim(&level_with_gates(vec![gate(5.0, GateOp::Sub(3))]));
    for i in 0..10 {
        s.spawn_ally(UnitKind::Normal, Vec2::new(-4.5 + i as f32, 4.9));
    }
    run(&mut s, 10);
    assert_eq!(s.allies().total_weight(), 7);

    // Kill removes everyone who crosses.
    let mut s = sim(&level_with_gates(vec![gate(5.0, GateOp::Kill)]));
    s.spawn_ally(UnitKind::Normal, Vec2::new(0.0, 4.9));
    run(&mut s, 10);
    assert_eq!(s.allies().len(), 0);
}

#[test]
fn add_gate_adds_once_per_burst() {
    let mut s = sim(&level_with_gates(vec![gate(5.0, GateOp::Add(5))]));
    for i in 0..3 {
        s.spawn_ally(UnitKind::Normal, Vec2::new(-2.0 + 2.0 * i as f32, 4.9));
    }
    run(&mut s, 10);
    assert_eq!(s.allies().total_weight(), 3 + 5);
}

#[test]
fn gate_only_catches_units_inside_its_span() {
    let mut s = sim(&level_with_gates(vec![GateDef {
        z: 5.0,
        x_min: 0.5,
        x_max: 6.0,
        op: GateOp::Mul(2),
        motion: GateMotion::Static,
    }]));
    s.spawn_ally(UnitKind::Normal, Vec2::new(-3.0, 4.9));
    s.spawn_ally(UnitKind::Normal, Vec2::new(3.0, 4.9));
    run(&mut s, 10);
    assert_eq!(s.allies().total_weight(), 3);
}

#[test]
fn base_hp_zero_emits_base_destroyed() {
    let mut l = LevelDef::empty(60.0, 6.0, 1);
    l.base_hp = 5;
    let mut s = sim(&l);
    for i in 0..6 {
        s.spawn_ally(UnitKind::Normal, Vec2::new(-3.0 + i as f32, 57.5));
    }
    let ev = run(&mut s, 30);
    assert_eq!(s.base_hp(), 0);
    assert_eq!(s.outcome(), Outcome::Won);
    assert!(ev.contains(&SimEvent::BaseDestroyed));
    assert!(ev.iter().any(|e| matches!(e, SimEvent::LevelWon { .. })));
    assert_eq!(
        ev.iter().filter(|e| **e == SimEvent::BaseDestroyed).count(),
        1
    );
}

#[test]
fn enemies_reaching_the_cannon_end_the_run() {
    let mut l = LevelDef::empty(60.0, 6.0, 1);
    l.player_hp = 2;
    let mut s = sim(&l);
    s.spawn_enemy(UnitKind::Normal, Vec2::new(-1.0, 0.5));
    s.spawn_enemy(UnitKind::Normal, Vec2::new(1.0, 0.5));
    let ev = run(&mut s, 30);
    assert_eq!(s.player_hp(), 0);
    assert_eq!(s.outcome(), Outcome::Lost);
    assert!(ev.contains(&SimEvent::LevelLost));
}

#[test]
fn cannon_fires_at_weapon_rate() {
    let mut s = sim(&LevelDef::empty(60.0, 6.0, 1));
    s.set_input(Input {
        target_x: 2.0,
        fire: true,
        weapon: None,
    });
    let ev = run(&mut s, 60);
    let fired = ev
        .iter()
        .filter(|e| matches!(e, SimEvent::Fired { .. }))
        .count();
    assert_eq!(fired as f32, Weapons::builtin().mob_cannon.rate);
    assert!(s.cannon_x() > 1.9);
}

/// A scripted run of the sample level: sweeping cannon, weapon swaps, waves.
fn scripted_run(seed: u64) -> u64 {
    let mut level =
        LevelDef::from_ron(include_str!("../../../data/levels/test_basic.ron")).unwrap();
    level.seed = seed;
    let mut s = sim(&level);
    for t in 0..1800u32 {
        let weapon = match t {
            300 => Some(WeaponKind::Shotgun),
            700 => Some(WeaponKind::Gatling),
            1200 => Some(WeaponKind::MobCannon),
            _ => None,
        };
        s.set_input(Input {
            target_x: ((t as f32) * 0.02).sin() * 5.0,
            fire: t % 400 < 330,
            weapon,
        });
        s.tick();
    }
    assert!(
        s.scoring().enemy_weight_killed > 0,
        "the script should fight"
    );
    s.state_hash()
}

#[test]
fn determinism_same_seed_same_hash() {
    let a = scripted_run(1337);
    let b = scripted_run(1337);
    assert_eq!(a, b);
    assert_ne!(a, scripted_run(1338), "seed should matter");
}

#[test]
fn shipped_ron_files_parse() {
    Tuning::builtin();
    Weapons::builtin();
    LevelDef::from_ron(include_str!("../../../data/levels/test_basic.ron")).unwrap();
    LevelDef::from_ron(include_str!("../../../data/levels/stress.ron")).unwrap();
}

#[test]
fn campaign_levels_parse() {
    for i in 0..swarm_sim::campaign::len() {
        let l = swarm_sim::campaign::level(i);
        assert!(l.gates.len() <= swarm_sim::MAX_GATES, "{}", l.name);
        assert!(l.base_hp > 0 && l.player_hp > 0, "{}", l.name);
    }
}

#[test]
fn swarms_steer_into_each_other() {
    // Ally on the left, enemy on the right, 4 apart sideways and 30 along the
    // lane: without seek steering they would walk past each other.
    let mut s = sim(&LevelDef::empty(60.0, 6.0, 3));
    s.spawn_ally(UnitKind::Normal, Vec2::new(-2.0, 10.0));
    s.spawn_enemy(UnitKind::Normal, Vec2::new(2.0, 40.0));
    let ev = run(&mut s, 240);
    assert!(
        ev.iter().any(|e| matches!(e, SimEvent::Clash { .. })),
        "the two units never met"
    );
}

#[test]
fn leaked_big_enemy_costs_one_life() {
    let mut l = LevelDef::empty(60.0, 6.0, 1);
    l.player_hp = 5;
    let mut s = sim(&l);
    s.spawn_enemy(UnitKind::Big, Vec2::new(0.0, 0.5));
    run(&mut s, 60);
    assert_eq!(s.player_hp(), 4);
}
