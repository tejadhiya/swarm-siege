//! Ally/enemy annihilation and base damage (PLAN.md §3.3 steps 8 and 10).

use crate::events::SimEvent;
use crate::units::UnitKind;
use crate::{Outcome, Sim};

impl Sim {
    /// Step 8: each ally checks nearby enemies through the enemy grid. On
    /// overlap both lose `min(strength)`. A survivor (weighted unit, champion,
    /// big enemy) keeps fighting the next overlap in the same tick.
    pub(crate) fn step_combat(&mut self) {
        let Sim {
            allies,
            enemies,
            enemy_grid,
            ally_kill,
            enemy_kill,
            ally_radius,
            events,
            scoring,
            ..
        } = self;
        let reach_extra = enemy_grid.max_radius();
        for a in 0..allies.len() {
            if allies.is_dead(a) {
                continue;
            }
            let pa = allies.pos[a];
            let ra = ally_radius[allies.kind[a] as usize];
            enemy_grid.query_with(pa, ra + reach_extra, |e, pe, re| {
                let rr = ra + re;
                if pa.distance_squared(pe) >= rr * rr {
                    return;
                }
                if allies.is_dead(a) || enemies.is_dead(e) {
                    return;
                }
                let c = allies.strength(a).min(enemies.strength(e));
                let mid = (pa + pe) * 0.5;
                events.push(SimEvent::Clash {
                    x: mid.x,
                    z: mid.y,
                    weight: c.min(u16::MAX as u32) as u16,
                });
                scoring.on_kill(c);
                if enemies.damage(e, c) {
                    enemy_kill.push(e as u32);
                }
                if allies.damage(a, c) {
                    ally_kill.push(a as u32);
                    if allies.kind[a] == UnitKind::Champion {
                        events.push(SimEvent::ChampionDied { x: pa.x, z: pa.y });
                    }
                }
            });
        }
    }

    /// Step 10: allies in the base zone hit the base; enemies past z = 0 hit
    /// the player. Both are removed.
    pub(crate) fn step_base(&mut self) {
        let base_z = self.lane_len - self.tuning.base_depth;
        for a in 0..self.allies.len() {
            if self.allies.is_dead(a) || self.allies.pos[a].y < base_z {
                continue;
            }
            let dmg = self.allies.strength(a).min(self.base_hp);
            self.allies.kill(a);
            self.ally_kill.push(a as u32);
            if dmg == 0 {
                continue;
            }
            self.base_hp -= dmg;
            self.scoring.on_base_damage(dmg);
            self.events.push(SimEvent::BaseHit {
                dmg,
                base_hp_left: self.base_hp,
            });
            if self.base_hp == 0 && self.outcome == Outcome::Playing {
                self.outcome = Outcome::Won;
                self.events.push(SimEvent::BaseDestroyed);
                self.events.push(SimEvent::LevelWon {
                    score: self.scoring.score,
                });
            }
        }
        for e in 0..self.enemies.len() {
            if self.enemies.is_dead(e) || self.enemies.pos[e].y > 0.0 {
                continue;
            }
            // A leaked enemy costs one life per soldier it carries, not its
            // hit points (a Big enemy is one soldier with 8 hp).
            let dmg = self.enemies.weight[e].min(self.player_hp);
            self.enemies.kill(e);
            self.enemy_kill.push(e as u32);
            if dmg == 0 {
                continue;
            }
            self.player_hp -= dmg;
            self.events.push(SimEvent::PlayerHit { dmg });
            if self.player_hp == 0 && self.outcome == Outcome::Playing {
                self.outcome = Outcome::Lost;
                self.events.push(SimEvent::LevelLost);
            }
        }
    }
}
