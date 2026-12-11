//! Hands-free measurement mode: `SWARM_BENCH=<seconds per phase>` makes the game
//! walk Menu -> Playing -> Paused on a timer and then exit, printing
//! `BENCH phase=<name> frame=<n>` (n = Bevy's app-update counter) to stdout at each change. `tools/measure.sh` reads those
//! markers and samples CPU/RSS in between. Off unless the variable is set.
//!
//! Transitions are triggered by a helper thread sending winit `WakeUp` events,
//! so the reactive menu and pause screens stay truly idle while measured.

use std::time::{Duration, Instant};

use bevy::{
    diagnostic::FrameCount,
    prelude::*,
    winit::{EventLoopProxyWrapper, WinitUserEvent},
};

use crate::app_state::AppState;

#[derive(Resource)]
pub struct BenchMode {
    phase_secs: f32,
    start: Option<Instant>,
}

/// True when bench mode is on. The auto-pause on focus loss is skipped then so
/// a click elsewhere can't skew a measurement.
pub fn active(bench: Option<Res<BenchMode>>) -> bool {
    bench.is_some()
}

pub struct BenchPlugin;

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        let Some(secs) = std::env::var("SWARM_BENCH")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|s| *s > 0.0)
        else {
            return;
        };
        app.insert_resource(BenchMode {
            phase_secs: secs,
            start: None,
        })
        .add_systems(Update, drive);
    }
}

fn drive(
    mut bench: ResMut<BenchMode>,
    state: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
    proxy: Res<EventLoopProxyWrapper>,
    mut exit: MessageWriter<AppExit>,
    frames: Res<FrameCount>,
) {
    let phase = bench.phase_secs;
    let start = match bench.start {
        Some(s) => s,
        None => {
            let now = Instant::now();
            bench.start = Some(now);
            // Wake the (reactive) loop at each phase boundary from a helper thread.
            let proxy = (**proxy).clone();
            std::thread::spawn(move || {
                for i in 1..=3 {
                    std::thread::sleep(Duration::from_secs_f32(phase));
                    let _ = proxy.send_event(WinitUserEvent::WakeUp);
                    let _ = i;
                }
            });
            println!("BENCH phase=menu frame={}", frames.0);
            return;
        }
    };
    let t = start.elapsed().as_secs_f32();
    let want = if t >= 3.0 * phase {
        println!("BENCH phase=end frame={}", frames.0);
        exit.write(AppExit::Success);
        return;
    } else if t >= 2.0 * phase {
        AppState::Paused
    } else if t >= phase {
        AppState::Playing
    } else {
        AppState::Menu
    };
    if want != *state.get() {
        next.set(want);
        println!(
            "BENCH phase={} frame={}",
            format!("{want:?}").to_lowercase(),
            frames.0
        );
    }
}
