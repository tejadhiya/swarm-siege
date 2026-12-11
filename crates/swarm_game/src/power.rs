//! Frame pacing and power use (PLAN.md §1.4).
//!
//! Default gameplay pacing is [`Pacing::Timer`]: winit sleeps in the OS
//! (`ControlFlow::WaitUntil`) until the next 1/60 s tick, then runs one frame.
//! There is no busy loop and no spin-sleep. Vsync stays on, so a frame never
//! presents faster than the display either.
//!
//! The first Mac measurement (Phase 0) used `UpdateMode::Continuous` plus
//! `bevy_framepace`: Continuous sets winit to `ControlFlow::Poll`, which spins
//! the event loop, and framepace finishes each sleep with a short spin. That
//! cost 68% CPU for an empty lane. The old setup is still reachable with
//! `SWARM_PACING=framepace` (or `continuous`, no cap) so the three can be
//! compared on the same build.
//!
//! Menus, pause and results stay reactive: redraw only on input.

use std::time::Duration;

use bevy::{
    prelude::*,
    window::RequestRedraw,
    winit::{UpdateMode, WinitSettings},
};
use bevy_framepace::{FramepacePlugin, FramepaceSettings, Limiter};

use crate::app_state::AppState;

/// Default frame cap. A settings screen (30 / 60 / display rate) comes later.
pub const DEFAULT_FPS_CAP: f64 = 60.0;

/// How gameplay frames are paced. Chosen once at startup from `SWARM_PACING`.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pacing {
    /// OS timer wake-up at the FPS cap (default).
    Timer,
    /// winit Continuous (Poll) + bevy_framepace sleep limiter. Phase 0's original setup.
    Framepace,
    /// winit Continuous, vsync only. For measurement.
    Continuous,
}

impl Pacing {
    pub fn from_env() -> Self {
        match std::env::var("SWARM_PACING").as_deref() {
            Ok("framepace") => Pacing::Framepace,
            Ok("continuous") => Pacing::Continuous,
            _ => Pacing::Timer,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Pacing::Timer => "timer",
            Pacing::Framepace => "framepace",
            Pacing::Continuous => "continuous",
        }
    }
}

/// MSAA sample count for the 3D camera, from `SWARM_MSAA` (1, 2, 4 or 8).
/// Default off: at Retina sizes 4x MSAA color + depth targets cost ~100 MB of
/// (unified) memory, and flat-shaded low-poly units don't need it.
pub fn msaa_from_env() -> Msaa {
    match std::env::var("SWARM_MSAA").as_deref() {
        Ok("2") => Msaa::Sample2,
        Ok("4") => Msaa::Sample4,
        Ok("8") => Msaa::Sample8,
        _ => Msaa::Off,
    }
}

pub struct PowerPlugin;

impl Plugin for PowerPlugin {
    fn build(&self, app: &mut App) {
        let pacing = Pacing::from_env();
        info!("frame pacing: {}", pacing.label());
        if pacing == Pacing::Framepace {
            app.add_plugins(FramepacePlugin).insert_resource(
                FramepaceSettings::default().with_limiter(Limiter::from_framerate(DEFAULT_FPS_CAP)),
            );
        }
        app.insert_resource(pacing)
            // The app starts in the menu, so start reactive.
            .insert_resource(reactive_settings())
            .add_systems(OnEnter(AppState::Playing), use_gameplay_settings)
            .add_systems(OnExit(AppState::Playing), use_reactive);
    }
}

/// Menus, pause and results: wake only on input (or `RequestRedraw` while a UI
/// tween plays). Same as `WinitSettings::desktop_app()` in Bevy 0.20.1.
pub fn reactive_settings() -> WinitSettings {
    WinitSettings::desktop_app()
}

/// Gameplay. Unfocused means auto-paused (see `app_state`), so the unfocused
/// mode only matters for the frame that delivers the focus-lost event.
pub fn gameplay_settings(pacing: Pacing) -> WinitSettings {
    let focused_mode = match pacing {
        Pacing::Timer => UpdateMode::Reactive {
            wait: Duration::from_secs_f64(1.0 / DEFAULT_FPS_CAP),
            // Input is still read every tick; it just doesn't trigger extra
            // frames between ticks (mouse motion would otherwise add frames).
            react_to_device_events: false,
            react_to_user_events: false,
            react_to_window_events: false,
        },
        Pacing::Framepace | Pacing::Continuous => UpdateMode::Continuous,
    };
    // Hands-free measurement (SWARM_BENCH) must not depend on window focus.
    let unfocused_mode = if std::env::var_os("SWARM_BENCH").is_some() {
        focused_mode
    } else {
        UpdateMode::reactive_low_power(Duration::from_secs(1))
    };
    WinitSettings {
        focused_mode,
        unfocused_mode,
    }
}

fn use_gameplay_settings(
    pacing: Res<Pacing>,
    mut winit: ResMut<WinitSettings>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    *winit = gameplay_settings(*pacing);
    // The loop may be parked on the menu's long wait; kick it so the new
    // timer takes over immediately.
    redraw.write(RequestRedraw);
}

fn use_reactive(mut winit: ResMut<WinitSettings>) {
    *winit = reactive_settings();
}
