//! Level definitions (PLAN.md §4.4), loaded from RON.

use serde::{Deserialize, Serialize};

use crate::gates::{GateMotion, GateOp};
use crate::units::UnitKind;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateDef {
    pub z: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub op: GateOp,
    #[serde(default)]
    pub motion: GateMotion,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaveDef {
    /// Start time in seconds.
    pub at: f32,
    pub kind: UnitKind,
    pub count: u32,
    /// Enemies per second.
    pub rate: f32,
    /// Total lateral width the wave spawns across, centred on x = 0.
    pub x_spread: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LevelDef {
    pub name: String,
    pub lane_len: f32,
    pub half_w: f32,
    pub seed: u64,
    pub base_hp: u32,
    #[serde(default = "default_player_hp")]
    pub player_hp: u32,
    #[serde(default)]
    pub gates: Vec<GateDef>,
    #[serde(default)]
    pub waves: Vec<WaveDef>,
    #[serde(default)]
    pub par_score: u64,
    /// One-line tip shown at the bottom of the screen during the level.
    #[serde(default)]
    pub hint: String,
}

fn default_player_hp() -> u32 {
    1
}

impl LevelDef {
    pub fn from_ron(s: &str) -> Result<Self, ron::error::SpannedError> {
        ron::from_str(s)
    }

    /// An empty lane, handy for tests and benches.
    pub fn empty(lane_len: f32, half_w: f32, seed: u64) -> Self {
        Self {
            name: String::new(),
            lane_len,
            half_w,
            seed,
            base_hp: u32::MAX,
            player_hp: u32::MAX,
            gates: Vec::new(),
            waves: Vec::new(),
            par_score: 0,
            hint: String::new(),
        }
    }
}
