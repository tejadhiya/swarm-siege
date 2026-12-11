//! Gates (PLAN.md §3.5): crossing detection and the Mul/Add/Sub/Div/Kill ops.

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::events::SimEvent;
use crate::level::GateDef;
use crate::units::{Spawn, UnitKind, UnitPool};
use crate::{DT, Sim};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GateOp {
    /// Every crossing unit becomes `k` units.
    Mul(u8),
    /// Each burst of crossings adds `n` units spread across the gate.
    Add(u16),
    /// Each burst of crossings loses up to `n` soldiers.
    Sub(u16),
    /// Only one in `k` soldiers survives (exact, deterministic ratio).
    Div(u8),
    /// Every crossing unit dies.
    Kill,
}

impl GateOp {
    pub fn is_good(self) -> bool {
        matches!(self, GateOp::Mul(_) | GateOp::Add(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum GateMotion {
    #[default]
    Static,
    /// x offset = amp * sin(TAU * speed * t + phase).
    Slide { amp: f32, speed: f32, phase: f32 },
    /// Active for `period` seconds, then inactive for `period` seconds.
    Toggle { period: f32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gate {
    /// Bit index in `UnitPool::gate_mask`.
    pub id: u8,
    pub z: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub op: GateOp,
    pub motion: GateMotion,
    pub hits_this_level: u32,
    /// Seconds since the last crossing (Add/Sub bursts).
    burst_idle: f32,
    /// Soldiers a Sub gate may still take in the current burst.
    burst_left: u32,
    /// Running soldier count for Div's exact ratio.
    div_acc: u64,
}

impl Gate {
    pub fn from_def(id: u8, d: &GateDef) -> Self {
        Self {
            id,
            z: d.z,
            x_min: d.x_min,
            x_max: d.x_max,
            op: d.op,
            motion: d.motion,
            hits_this_level: 0,
            burst_idle: f32::INFINITY,
            burst_left: 0,
            div_acc: 0,
        }
    }

    /// Lateral offset and whether the gate is active at time `t`.
    pub fn state_at(&self, t: f32) -> (f32, bool) {
        match self.motion {
            GateMotion::Static => (0.0, true),
            GateMotion::Slide { amp, speed, phase } => (
                amp * (std::f32::consts::TAU * speed * t + phase).sin(),
                true,
            ),
            GateMotion::Toggle { period } => (0.0, ((t / period) as u32).is_multiple_of(2)),
        }
    }

    #[inline]
    pub fn bit(&self) -> u64 {
        1u64 << self.id
    }
}

/// Put `w` soldiers that could not get a body of their own onto an existing
/// unit: the source unit if it is a plain Normal, else the nearest Normal.
/// Returns false if nobody could take them (they are lost).
pub(crate) fn absorb(pool: &mut UnitPool, src: Option<usize>, near: Vec2, w: u32) -> bool {
    if w == 0 {
        return true;
    }
    let target = match src {
        Some(i) if pool.kind[i] == UnitKind::Normal && !pool.is_dead(i) => Some(i),
        _ => pool.nearest_normal(near),
    };
    match target {
        Some(i) => {
            pool.weight[i] += w;
            true
        }
        None => false,
    }
}

impl Sim {
    /// Step 7: gate crossings for allies.
    pub(crate) fn step_gates(&mut self) {
        let t = self.time();
        let n_gates = self.gates.len();
        for g in 0..n_gates {
            self.gates[g].burst_idle += DT;
        }
        // Clones appended during this loop already carry the gate's bit, and
        // they are skipped anyway because `n` is taken up front.
        let n = self.allies.len();
        for i in 0..n {
            if self.allies.is_dead(i) {
                continue;
            }
            for g in 0..n_gates {
                let gate = &self.gates[g];
                let prev = self.allies.prev_pos[i];
                let pos = self.allies.pos[i];
                if !(prev.y < gate.z && pos.y >= gate.z) {
                    continue;
                }
                if self.allies.gate_mask[i] & gate.bit() != 0 {
                    continue;
                }
                let (off, active) = gate.state_at(t);
                if !active || pos.x < gate.x_min + off || pos.x > gate.x_max + off {
                    continue;
                }
                self.cross_gate(g, i, off);
                if self.allies.is_dead(i) {
                    break;
                }
            }
        }
    }

    fn cross_gate(&mut self, g: usize, i: usize, off: f32) {
        let bit = self.gates[g].bit();
        let op = self.gates[g].op;
        let new_burst = self.gates[g].burst_idle >= self.tuning.gate_burst_window;
        self.gates[g].burst_idle = 0.0;
        self.gates[g].hits_this_level += 1;
        self.allies.gate_mask[i] |= bit;
        let pos = self.allies.pos[i];
        let mask = self.allies.gate_mask[i];
        let mut spawned: u32 = 0;

        match op {
            GateOp::Mul(k) => {
                let src_kind = self.allies.kind[i];
                // Champions multiply into plain Normal units (§4.1).
                let (clone_kind, clone_weight) = match src_kind {
                    UnitKind::Champion => (UnitKind::Normal, 1),
                    k => (k, self.allies.weight[i]),
                };
                let def = self.ally_kinds[clone_kind as usize];
                let mut overflow: u32 = 0;
                for _ in 1..k {
                    if self.spawn_budget > 0 && !self.allies.is_full() {
                        let jx = (self.rng.f32() * 2.0 - 1.0) * self.tuning.clone_jitter_x;
                        let jz = self.rng.f32() * self.tuning.clone_stagger_z;
                        let p = Vec2::new(
                            (pos.x + jx).clamp(-self.half_w + def.radius, self.half_w - def.radius),
                            pos.y + jz,
                        );
                        self.allies.push(Spawn {
                            pos: p,
                            vel: Vec2::new(jx * 2.0, def.speed),
                            hp: def.hp,
                            weight: clone_weight,
                            kind: clone_kind,
                            gate_mask: mask,
                            tick: self.tick,
                        });
                        self.spawn_budget -= 1;
                    } else {
                        overflow += clone_weight;
                    }
                    spawned += clone_weight;
                }
                if overflow > 0 && !absorb(&mut self.allies, Some(i), pos, overflow) {
                    spawned -= overflow;
                    self.lost_weight += overflow as u64;
                }
            }
            GateOp::Add(n) => {
                if new_burst {
                    let (x0, x1, gz) = (
                        self.gates[g].x_min + off,
                        self.gates[g].x_max + off,
                        self.gates[g].z,
                    );
                    let def = self.ally_kinds[UnitKind::Normal as usize];
                    let mut overflow = 0u32;
                    for s in 0..n as u32 {
                        let f = (s as f32 + 0.5) / n as f32;
                        let x = (x0 + (x1 - x0) * f)
                            .clamp(-self.half_w + def.radius, self.half_w - def.radius);
                        let z = gz + self.rng.f32() * self.tuning.clone_stagger_z;
                        if self.spawn_budget > 0 && !self.allies.is_full() {
                            self.allies.push(Spawn {
                                pos: Vec2::new(x, z),
                                vel: Vec2::new(0.0, def.speed),
                                hp: def.hp,
                                weight: 1,
                                kind: UnitKind::Normal,
                                gate_mask: mask,
                                tick: self.tick,
                            });
                            self.spawn_budget -= 1;
                        } else {
                            overflow += 1;
                        }
                    }
                    spawned = n as u32;
                    if overflow > 0 && !absorb(&mut self.allies, Some(i), pos, overflow) {
                        spawned -= overflow;
                        self.lost_weight += overflow as u64;
                    }
                }
            }
            GateOp::Sub(n) => {
                if new_burst {
                    self.gates[g].burst_left = n as u32;
                }
                let take = self.gates[g].burst_left.min(self.allies.strength(i));
                self.gates[g].burst_left -= take;
                if take > 0 && self.allies.damage(i, take) {
                    self.ally_kill.push(i as u32);
                }
            }
            GateOp::Div(k) => {
                let k = k.max(1) as u64;
                let s = self.allies.strength(i) as u64;
                let acc = self.gates[g].div_acc;
                let keep = (acc + s) / k - acc / k;
                self.gates[g].div_acc = acc + s;
                let lose = (s - keep) as u32;
                if lose > 0 && self.allies.damage(i, lose) {
                    self.ally_kill.push(i as u32);
                }
            }
            GateOp::Kill => {
                self.allies.kill(i);
                self.ally_kill.push(i as u32);
            }
        }

        if spawned > 0 {
            self.scoring.on_gate_spawn(spawned);
        }
        self.events.push(SimEvent::GatePassed {
            gate: self.gates[g].id,
            x: pos.x,
            z: pos.y,
            spawned: spawned.min(u16::MAX as u32) as u16,
        });
    }
}
