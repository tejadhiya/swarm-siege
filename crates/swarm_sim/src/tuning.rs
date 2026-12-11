//! Tuning numbers loaded from RON (`data/sim.ron`, `data/weapons.ron`).
//! The built-in copies are embedded from those same files, so there is one
//! source of truth and nothing is hard-coded here.

use serde::{Deserialize, Serialize};

use crate::units::UnitKind;
use crate::weapons::WeaponKind;

pub const SIM_RON: &str = include_str!("../../../data/sim.ron");
pub const WEAPONS_RON: &str = include_str!("../../../data/weapons.ron");

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KindDef {
    pub radius: f32,
    pub speed: f32,
    pub hp: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KindTable {
    pub normal: KindDef,
    pub champion: KindDef,
    pub heavy: KindDef,
    pub big: KindDef,
    pub rusher: KindDef,
}

impl KindTable {
    /// Flatten into an array indexed by `UnitKind as usize`.
    pub fn to_array(&self) -> [KindDef; UnitKind::COUNT] {
        [
            self.normal,
            self.champion,
            self.heavy,
            self.big,
            self.rusher,
        ]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tuning {
    pub max_allies: usize,
    pub max_enemies: usize,
    pub gate_spawns_per_tick: u32,
    pub separation: f32,
    pub lateral_damping: f32,
    pub cannon_smoothing: f32,
    pub cannon_muzzle_z: f32,
    pub base_depth: f32,
    pub clone_jitter_x: f32,
    pub clone_stagger_z: f32,
    pub gate_burst_window: f32,
    /// Seek steering (see `steer.rs`): lateral pull per second toward the
    /// other team's crowd, the coarse grid cell size, and the search window.
    pub ally_seek: f32,
    pub enemy_seek: f32,
    pub seek_cell_x: f32,
    pub seek_cell_z: f32,
    pub seek_rows: usize,
    pub seek_cols: usize,
    pub ally_kinds: KindTable,
    pub enemy_kinds: KindTable,
}

impl Tuning {
    pub fn from_ron(s: &str) -> Result<Self, ron::error::SpannedError> {
        ron::from_str(s)
    }

    /// The tuning shipped in `data/sim.ron`.
    pub fn builtin() -> Self {
        Self::from_ron(SIM_RON).expect("data/sim.ron must parse")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WeaponDef {
    /// Shots per second.
    pub rate: f32,
    /// Projectiles per shot.
    pub count: u8,
    /// Total spread angle in degrees (fan for count > 1, random cone for count == 1).
    pub spread_deg: f32,
    pub kind: UnitKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Weapons {
    pub mob_cannon: WeaponDef,
    pub gatling: WeaponDef,
    pub shotgun: WeaponDef,
    pub heavy_cannon: WeaponDef,
}

impl Weapons {
    pub fn from_ron(s: &str) -> Result<Self, ron::error::SpannedError> {
        ron::from_str(s)
    }

    /// The weapons shipped in `data/weapons.ron`.
    pub fn builtin() -> Self {
        Self::from_ron(WEAPONS_RON).expect("data/weapons.ron must parse")
    }

    pub fn get(&self, w: WeaponKind) -> &WeaponDef {
        match w {
            WeaponKind::MobCannon => &self.mob_cannon,
            WeaponKind::Gatling => &self.gatling,
            WeaponKind::Shotgun => &self.shotgun,
            WeaponKind::HeavyCannon => &self.heavy_cannon,
        }
    }
}
