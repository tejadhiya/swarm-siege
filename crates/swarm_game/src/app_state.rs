//! App states (Menu / Playing / Paused / Results), the menu and pause
//! screens, and auto-pause on focus loss. The gameplay scene lives in
//! `render`, the HUD and results screen in `ui`.

use std::fmt::Write as _;

use bevy::{prelude::*, render::view::NoIndirectDrawing, window::WindowFocused};
use swarm_sim::campaign;

use crate::sim_bridge::{Game, Progress};

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    Menu,
    Playing,
    Paused,
    Results,
}

/// True while a run exists (playing, paused or showing results). The gameplay scene lives for
/// exactly this long, so pausing doesn't tear it down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InGame;

impl ComputedStates for InGame {
    type SourceStates = AppState;
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(sources: AppState) -> Option<Self> {
        match sources {
            AppState::Playing | AppState::Paused | AppState::Results => Some(InGame),
            AppState::Menu => None,
        }
    }
}

pub struct AppStatePlugin;

impl Plugin for AppStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>()
            .add_computed_state::<InGame>()
            .insert_resource(ClearColor(Color::srgb(0.07, 0.08, 0.11)))
            .add_systems(Startup, spawn_camera)
            .add_systems(OnEnter(AppState::Menu), spawn_menu)
            .add_systems(OnEnter(AppState::Paused), (spawn_pause_overlay, pause_time))
            .add_systems(OnExit(AppState::Paused), unpause_time)
            .add_systems(
                Update,
                (
                    menu_input.run_if(in_state(AppState::Menu)),
                    (
                        auto_pause_on_focus_loss.run_if(not(crate::bench::active)),
                        playing_input,
                    )
                        .run_if(in_state(AppState::Playing)),
                    paused_input.run_if(in_state(AppState::Paused)),
                ),
            );
    }
}

#[derive(Component)]
struct MenuLevelText;

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        crate::power::msaa_from_env(),
        Projection::Perspective(PerspectiveProjection {
            fov: 60f32.to_radians(),
            ..default()
        }),
        Transform::from_xyz(0.0, 24.0, -12.0).looking_at(Vec3::new(0.0, 0.0, 19.0), Vec3::Y),
        // The custom unit instancing pipeline issues plain (non-indirect)
        // draws, as in Bevy's custom_shader_instancing example.
        NoIndirectDrawing,
    ));
}

fn spawn_menu(mut commands: Commands, progress: Res<Progress>) {
    let mut level = String::new();
    menu_level_line(&progress, &mut level);
    commands.spawn((
        DespawnOnExit(AppState::Menu),
        full_screen_column(),
        children![
            big_text("SWARM SIEGE", 72.0),
            small_text("Fire your swarm through the gates. Smash the enemy base."),
            (
                MenuLevelText,
                Text::new(level),
                TextFont {
                    font_size: FontSize::Px(30.0),
                    ..default()
                },
                TextColor(Color::srgb(0.6, 0.9, 1.0)),
            ),
            small_text("Enter / Space / click: play     Left / Right or 1-5: choose level"),
            small_text("In game: hold mouse to fire, drag to aim (or A/D + Space)"),
            small_text("F3: perf HUD    Esc: quit"),
        ],
    ));
}

fn menu_level_line(progress: &Progress, out: &mut String) {
    out.clear();
    let name = campaign::level(progress.selected).name;
    let _ = write!(
        out,
        "< {name} >   ({} of {} unlocked)",
        progress.unlocked + 1,
        campaign::len()
    );
}

fn spawn_pause_overlay(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(AppState::Paused),
        full_screen_column(),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        children![
            big_text("PAUSED", 56.0),
            small_text("Esc / Enter / click to resume"),
            small_text("Q: back to menu"),
        ],
    ));
}

pub fn full_screen_column() -> Node {
    Node {
        width: percent(100),
        height: percent(100),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        row_gap: px(12),
        ..default()
    }
}

pub fn big_text(s: &'static str, size: f32) -> impl Bundle {
    (
        Text::new(s),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.85, 0.3)),
    )
}

pub fn small_text(s: &'static str) -> impl Bundle {
    (
        Text::new(s),
        TextFont {
            font_size: FontSize::Px(22.0),
            ..default()
        },
        TextColor(Color::srgb(0.85, 0.87, 0.9)),
    )
}

fn confirm_pressed(keys: &ButtonInput<KeyCode>, mouse: &ButtonInput<MouseButton>) -> bool {
    keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space])
        || mouse.just_pressed(MouseButton::Left)
}

fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut progress: ResMut<Progress>,
    mut game: ResMut<Game>,
    mut label: Query<&mut Text, With<MenuLevelText>>,
    mut next: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
) {
    if confirm_pressed(&keys, &mouse) {
        game.load(progress.selected);
        next.set(AppState::Playing);
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
        return;
    }
    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    let mut sel = progress.selected;
    if keys.any_just_pressed([KeyCode::ArrowLeft, KeyCode::KeyA]) {
        sel = sel.saturating_sub(1);
    }
    if keys.any_just_pressed([KeyCode::ArrowRight, KeyCode::KeyD]) {
        sel += 1;
    }
    for (i, k) in digits.iter().enumerate() {
        if keys.just_pressed(*k) {
            sel = i;
        }
    }
    let sel = sel.min(progress.unlocked);
    if sel != progress.selected {
        progress.selected = sel;
        if let Ok(mut t) = label.single_mut() {
            menu_level_line(&progress, &mut t.0);
        }
    }
}

fn playing_input(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Paused);
    }
}

fn paused_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyQ) {
        next.set(AppState::Menu);
    } else if keys.just_pressed(KeyCode::Escape) || confirm_pressed(&keys, &mouse) {
        next.set(AppState::Playing);
    }
}

/// Losing focus (alt-tab, minimize, clicking another app) pauses the game, and
/// the pause screen is reactive, so a backgrounded game costs ~0 CPU.
fn auto_pause_on_focus_loss(
    mut focus: MessageReader<WindowFocused>,
    mut next: ResMut<NextState<AppState>>,
) {
    if focus.read().any(|f| !f.focused) {
        next.set(AppState::Paused);
    }
}

fn pause_time(mut time: ResMut<Time<Virtual>>) {
    time.pause();
}

fn unpause_time(mut time: ResMut<Time<Virtual>>) {
    time.unpause();
}
