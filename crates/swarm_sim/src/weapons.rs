//! Cannon weapons (PLAN.md §4.1). Phase 1: fire rate, projectile count,
//! spread and projectile kind. Heat, spin-up and splash come in Phase 5.

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::events::SimEvent;
use crate::gates::absorb;
use crate::units::Spawn;
use crate::{DT, Sim};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum WeaponKind {
    #[default]
    MobCannon = 0,
    Gatling = 1,
    Shotgun = 2,
    HeavyCannon = 3,
}

impl Sim {
    /// Step 3: advance the fire timer and spawn projectiles as ally units.
    pub(crate) fn step_weapons(&mut self) {
        let def = *self.weapons.get(self.weapon);
        if !self.input.fire || def.rate <= 0.0 {
            self.fire_timer = (self.fire_timer - DT).max(0.0);
            return;
        }
        self.fire_timer -= DT;
        let interval = 1.0 / def.rate;
        while self.fire_timer <= 0.0 {
            self.fire_timer += interval;
            self.shoot(def);
        }
    }

    fn shoot(&mut self, def: crate::tuning::WeaponDef) {
        let kd = self.ally_kinds[def.kind as usize];
        let x = self
            .cannon_x
            .clamp(-self.half_w + kd.radius, self.half_w - kd.radius);
        let muzzle = Vec2::new(x, self.tuning.cannon_muzzle_z);
        let spread = def.spread_deg.to_radians();
        let count = def.count.max(1);
        for k in 0..count {
            let a = if count > 1 {
                -spread * 0.5 + spread * k as f32 / (count - 1) as f32
            } else {
                (self.rng.f32() - 0.5) * spread
            };
            let s = Spawn {
                pos: muzzle,
                vel: Vec2::new(a.sin(), a.cos()) * kd.speed,
                hp: kd.hp,
                weight: 1,
                kind: def.kind,
                gate_mask: 0,
                tick: self.tick,
            };
            if self.allies.push(s).is_none() && !absorb(&mut self.allies, None, muzzle, 1) {
                self.lost_weight += 1;
            }
        }
        self.events.push(SimEvent::Fired {
            weapon: self.weapon,
            x,
        });
    }
}
