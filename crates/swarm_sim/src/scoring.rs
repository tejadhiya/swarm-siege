//! Score (PLAN.md §4.2). Phase 1 keeps the base score only; streaks, frenzy
//! and combos arrive in Phase 5.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scoring {
    pub score: u64,
    pub enemy_weight_killed: u64,
}

impl Scoring {
    /// +1 per enemy soldier killed.
    #[inline]
    pub fn on_kill(&mut self, weight: u32) {
        self.enemy_weight_killed += weight as u64;
        self.score += weight as u64;
    }

    /// +10 per point of base damage.
    #[inline]
    pub fn on_base_damage(&mut self, dmg: u32) {
        self.score += 10 * dmg as u64;
    }

    /// +5 per soldier a gate adds.
    #[inline]
    pub fn on_gate_spawn(&mut self, n: u32) {
        self.score += 5 * n as u64;
    }
}
