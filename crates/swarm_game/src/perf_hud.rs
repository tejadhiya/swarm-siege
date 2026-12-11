//! F3 perf overlay: FPS and frame time. Later phases add sim ms, unit counts,
//! particle count and draw calls (PLAN.md §7 tooling).
//!
//! Per-frame cost when hidden: one key check. When shown, the text is rebuilt
//! at most [`REFRESH_HZ`] times a second into a reused `String` (no allocation
//! once warmed up).

use std::fmt::Write as _;

use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
    winit::{UpdateMode, WinitSettings},
};

use crate::{app_state::AppState, power::Pacing};

const REFRESH_HZ: f32 = 4.0;

pub struct PerfHudPlugin;

impl Plugin for PerfHudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .add_systems(Startup, spawn_hud)
            .add_systems(Update, (toggle_hud, update_hud.after(toggle_hud)));
    }
}

#[derive(Component)]
struct PerfHud;

#[derive(Default)]
struct RefreshTimer {
    since_last: f32,
}

fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        PerfHud,
        Text::new(String::with_capacity(256)),
        TextFont {
            font_size: FontSize::Px(16.0),
            ..default()
        },
        TextColor(Color::srgb(0.6, 1.0, 0.6)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        Node {
            position_type: PositionType::Absolute,
            top: px(8),
            left: px(8),
            padding: UiRect::all(px(6)),
            ..default()
        },
        GlobalZIndex(i32::MAX),
        Visibility::Hidden,
    ));
}

fn toggle_hud(
    keys: Res<ButtonInput<KeyCode>>,
    mut hud: Query<&mut Visibility, With<PerfHud>>,
    mut timer: Local<RefreshTimer>,
) {
    if !keys.just_pressed(KeyCode::F3) {
        return;
    }
    for mut vis in &mut hud {
        *vis = match *vis {
            Visibility::Hidden => Visibility::Inherited,
            _ => Visibility::Hidden,
        };
    }
    // Force a refresh on the frame it appears.
    timer.since_last = f32::MAX;
}

fn update_hud(
    time: Res<Time<Real>>,
    diagnostics: Res<DiagnosticsStore>,
    state: Res<State<AppState>>,
    winit: Res<WinitSettings>,
    pacing: Res<Pacing>,
    mut hud: Query<(&mut Text, &Visibility), With<PerfHud>>,
    mut timer: Local<RefreshTimer>,
) {
    timer.since_last += time.delta_secs();
    if timer.since_last < 1.0 / REFRESH_HZ {
        return;
    }
    let Ok((mut text, vis)) = hud.single_mut() else {
        return;
    };
    if *vis == Visibility::Hidden {
        return;
    }
    timer.since_last = 0.0;

    let (fps, frame_ms, max_ms) = match (
        diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS),
        diagnostics.get(&FrameTimeDiagnosticsPlugin::FRAME_TIME),
    ) {
        (Some(fps), Some(ft)) => (
            fps.smoothed().unwrap_or(0.0),
            ft.smoothed().unwrap_or(0.0),
            ft.values().copied().fold(0.0_f64, f64::max),
        ),
        _ => (0.0, 0.0, 0.0),
    };
    let mode = match winit.focused_mode {
        UpdateMode::Continuous => "continuous",
        UpdateMode::Reactive { .. } => "reactive",
    };
    let pacing = pacing.label();

    let s = &mut text.0;
    s.clear();
    let _ = write!(
        s,
        "FPS {fps:5.1}\nframe {frame_ms:5.2} ms (max {max_ms:5.2})\n{:?} / {mode} (pacing {pacing})",
        state.get()
    );
}
