//! Swarm Siege game binary: the Bevy shell around `swarm_sim`.
//!
//! Phase 0 scope: window with vsync + 60 FPS cap, reactive (near-zero CPU)
//! menu/pause screens, auto-pause on focus loss, and the F3 perf HUD.

mod app_state;
mod perf_hud;
mod power;

// The sim bridge (fixed tick + interpolation) arrives in Phase 2.
use swarm_sim as _;

use bevy::{prelude::*, window::PresentMode};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Swarm Siege".into(),
                // VSync on. Never ship AutoNoVsync (PLAN.md §1.4).
                present_mode: PresentMode::AutoVsync,
                resolution: (1280u32, 720u32).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            power::PowerPlugin,
            app_state::AppStatePlugin,
            perf_hud::PerfHudPlugin,
        ))
        .run();
}
