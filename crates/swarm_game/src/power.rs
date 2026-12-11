//! Frame pacing and power use (PLAN.md §1.4).
//!
//! * A sleep-based frame limiter caps rendering at [`DEFAULT_FPS_CAP`] even on
//!   120 Hz displays (on top of vsync).
//! * The winit update mode follows the app state: continuous while playing,
//!   reactive (only redraw on input) in the menu, pause and results screens.

use std::time::Duration;

use bevy::{
    prelude::*,
    winit::{UpdateMode, WinitSettings},
};
use bevy_framepace::{FramepacePlugin, FramepaceSettings, Limiter};

use crate::app_state::AppState;

/// Default frame cap. A settings screen (30 / 60 / display rate) comes later.
pub const DEFAULT_FPS_CAP: f64 = 60.0;

pub struct PowerPlugin;

impl Plugin for PowerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FramepacePlugin)
            .insert_resource(
                FramepaceSettings::default().with_limiter(Limiter::from_framerate(DEFAULT_FPS_CAP)),
            )
            // The app starts in the menu, so start reactive.
            .insert_resource(reactive_settings())
            .add_systems(OnEnter(AppState::Playing), use_continuous)
            .add_systems(OnExit(AppState::Playing), use_reactive);
    }
}

/// Menus, pause and results: wake only on input (or `RequestRedraw` while a UI
/// tween plays). Same as `WinitSettings::desktop_app()` in Bevy 0.20.1.
pub fn reactive_settings() -> WinitSettings {
    WinitSettings::desktop_app()
}

/// Gameplay: run every frame while focused. Unfocused means auto-paused (see
/// `app_state`), so the unfocused mode only matters for the frame or two
/// before the pause lands.
pub fn gameplay_settings() -> WinitSettings {
    WinitSettings {
        focused_mode: UpdateMode::Continuous,
        unfocused_mode: UpdateMode::reactive_low_power(Duration::from_secs(1)),
    }
}

fn use_continuous(mut winit: ResMut<WinitSettings>) {
    *winit = gameplay_settings();
}

fn use_reactive(mut winit: ResMut<WinitSettings>) {
    *winit = reactive_settings();
}
