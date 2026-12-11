//! Swarm Siege game binary: the Bevy shell around `swarm_sim`.
//!
//! Window with vsync + 60 FPS cap, reactive (near-zero CPU) menu/pause/results
//! screens, auto-pause on focus loss, the F3 perf HUD, the fixed-tick sim
//! bridge, instanced unit rendering, HUD and the tutorial campaign.

mod app_state;
mod bench;
mod juice;
mod perf_hud;
mod power;
mod render;
mod sim_bridge;
mod ui;

use bevy::{prelude::*, window::PresentMode};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Swarm Siege".into(),
                // VSync on. Never ship AutoNoVsync (PLAN.md §1.4).
                present_mode: PresentMode::AutoVsync,
                resolution: (1000u32, 900u32).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            power::PowerPlugin,
            app_state::AppStatePlugin,
            perf_hud::PerfHudPlugin,
            sim_bridge::SimBridgePlugin,
            render::RenderPlugin,
            ui::UiPlugin,
            bench::BenchPlugin,
            juice::JuicePlugin,
        ))
        .run();
}
