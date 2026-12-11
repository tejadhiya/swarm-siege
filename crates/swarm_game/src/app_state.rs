//! App states (Menu / Playing / Paused), the placeholder menu and pause
//! screens, and auto-pause on focus loss.
//!
//! Results arrives in Phase 3. The "game" here is a placeholder lane with a
//! sliding cannon block so continuous rendering is visible.

use bevy::{prelude::*, window::WindowFocused};

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    #[default]
    Menu,
    Playing,
    Paused,
}

/// True while a run exists (playing or paused). The gameplay scene lives for
/// exactly this long, so pausing doesn't tear it down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InGame;

impl ComputedStates for InGame {
    type SourceStates = AppState;
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(sources: AppState) -> Option<Self> {
        match sources {
            AppState::Playing | AppState::Paused => Some(InGame),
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
            .add_systems(OnEnter(InGame), spawn_placeholder_scene)
            .add_systems(OnEnter(AppState::Paused), (spawn_pause_overlay, pause_time))
            .add_systems(OnExit(AppState::Paused), unpause_time)
            .add_systems(
                Update,
                (
                    menu_input.run_if(in_state(AppState::Menu)),
                    (auto_pause_on_focus_loss, playing_input, slide_cannon)
                        .run_if(in_state(AppState::Playing)),
                    paused_input.run_if(in_state(AppState::Paused)),
                ),
            );
    }
}

#[derive(Component)]
struct Cannon;

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        crate::power::msaa_from_env(),
        Transform::from_xyz(0.0, 14.0, -12.0).looking_at(Vec3::new(0.0, 0.0, 6.0), Vec3::Y),
    ));
}

fn spawn_menu(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(AppState::Menu),
        full_screen_column(),
        children![
            big_text("SWARM SIEGE", 64.0),
            small_text("Enter / Space / click to play"),
            small_text("F3: perf HUD    Esc: quit"),
        ],
    ));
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

fn spawn_placeholder_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        DespawnOnExit(InGame),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(10.0, 30.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.22, 0.26, 0.34))),
        Transform::from_xyz(0.0, 0.0, 12.0),
    ));
    commands.spawn((
        DespawnOnExit(InGame),
        Cannon,
        Mesh3d(meshes.add(Cuboid::new(1.2, 0.8, 1.2))),
        MeshMaterial3d(materials.add(Color::srgb(0.25, 0.6, 1.0))),
        Transform::from_xyz(0.0, 0.4, -1.0),
    ));
    commands.spawn((
        DespawnOnExit(InGame),
        DirectionalLight::default(),
        Transform::from_xyz(4.0, 10.0, -4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn full_screen_column() -> Node {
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

fn big_text(s: &'static str, size: f32) -> impl Bundle {
    (
        Text::new(s),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.85, 0.3)),
    )
}

fn small_text(s: &'static str) -> impl Bundle {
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
    mut next: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
) {
    if confirm_pressed(&keys, &mouse) {
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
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

fn slide_cannon(time: Res<Time>, mut cannon: Query<&mut Transform, With<Cannon>>) {
    let x = (time.elapsed_secs() * 1.4).sin() * 3.5;
    for mut t in &mut cannon {
        t.translation.x = x;
    }
}
