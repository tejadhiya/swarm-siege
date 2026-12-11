//! HUD, world-anchored labels (gate ops, base HP, army size) and the results
//! screen. Text is rewritten only when the value behind it changes
//! (PLAN.md §6.2, §7 rule 5).

use std::fmt::Write as _;

use bevy::{prelude::*, text::Justify};
use swarm_sim::{Outcome, campaign};

use crate::{
    app_state::{AppState, InGame, big_text, full_screen_column, small_text},
    render::{gate_color, gate_label},
    sim_bridge::{Game, Progress},
};

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LabelGeneration>()
            .add_systems(OnEnter(InGame), spawn_hud)
            .add_systems(OnEnter(AppState::Results), spawn_results)
            .add_systems(
                Update,
                (
                    (rebuild_world_labels, update_hud, place_world_labels)
                        .chain()
                        .run_if(in_state(InGame)),
                    results_input.run_if(in_state(AppState::Results)),
                ),
            );
    }
}

/// Width of a world label box in logical pixels (text is centred in it).
const LABEL_W: f32 = 220.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Anchor {
    Gate(usize),
    Cannon,
}

#[derive(Component)]
struct WorldLabel {
    anchor: Anchor,
    /// Font size, used to centre the label vertically.
    size: f32,
}

#[derive(Component)]
struct LevelUi;

#[derive(Resource, Default)]
struct LabelGeneration(Option<u32>);

#[derive(Component)]
enum HudText {
    Level,
    Base,
    Lives,
    Score,
}

#[derive(Component)]
struct BaseBar;

fn hud_text(kind: HudText, size: f32, color: Color) -> impl Bundle {
    (
        kind,
        Text::new(String::with_capacity(32)),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        TextShadow {
            offset: Vec2::splat(2.0),
            ..default()
        },
    )
}

fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        DespawnOnExit(InGame),
        Node {
            position_type: PositionType::Absolute,
            top: px(10),
            left: px(16),
            right: px(16),
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            hud_text(HudText::Level, 24.0, Color::srgb(0.9, 0.92, 1.0)),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(4),
                    ..default()
                },
                children![
                    hud_text(HudText::Base, 22.0, Color::srgb(1.0, 0.75, 0.7)),
                    (
                        Node {
                            width: px(320),
                            height: px(14),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
                        children![(
                            BaseBar,
                            Node {
                                width: percent(100),
                                height: percent(100),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.95, 0.2, 0.2)),
                        )],
                    ),
                ],
            ),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::FlexEnd,
                    ..default()
                },
                children![
                    hud_text(HudText::Lives, 24.0, Color::srgb(1.0, 0.85, 0.3)),
                    hud_text(HudText::Score, 20.0, Color::srgb(0.85, 0.87, 0.9)),
                ],
            ),
        ],
    ));
    commands.spawn((
        DespawnOnExit(InGame),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(10),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![small_text(
            "Hold mouse to fire and drag to aim  |  A/D + Space  |  Esc: pause"
        )],
    ));
}

fn world_label(anchor: Anchor, size: f32, color: Color) -> impl Bundle {
    (
        LevelUi,
        DespawnOnExit(InGame),
        WorldLabel { anchor, size },
        Text::new(String::with_capacity(16)),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        TextShadow {
            offset: Vec2::splat(3.0),
            color: Color::srgba(0.0, 0.0, 0.0, 0.85),
        },
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            width: px(LABEL_W),
            ..default()
        },
        Visibility::Hidden,
    )
}

fn rebuild_world_labels(
    mut commands: Commands,
    game: Res<Game>,
    mut built: ResMut<LabelGeneration>,
    old: Query<Entity, With<LevelUi>>,
) {
    if built.0 == Some(game.generation) {
        return;
    }
    built.0 = Some(game.generation);
    for e in &old {
        commands.entity(e).despawn();
    }
    let mut buf = String::new();
    for (i, g) in game.sim.gates().iter().enumerate() {
        gate_label(g.op, &mut buf);
        let c = gate_color(g.op).mix(&Color::WHITE, 0.55);
        commands
            .spawn(world_label(Anchor::Gate(i), 46.0, c))
            .insert(Text::new(buf.clone()));
    }
    commands.spawn(world_label(
        Anchor::Cannon,
        40.0,
        Color::srgb(0.6, 0.9, 1.0),
    ));
}

#[derive(Default, PartialEq, Clone, Copy)]
struct HudCache {
    generation: u32,
    base_hp: u32,
    lives: u32,
    score: u64,
    army: u64,
    valid: bool,
}

#[allow(clippy::type_complexity)]
fn update_hud(
    game: Res<Game>,
    mut cache: Local<HudCache>,
    mut texts: Query<(&HudText, &mut Text), Without<WorldLabel>>,
    mut labels: Query<(&WorldLabel, &mut Text), Without<HudText>>,
    mut bar: Query<&mut Node, With<BaseBar>>,
) {
    let sim = &game.sim;
    let now = HudCache {
        generation: game.generation,
        base_hp: sim.base_hp(),
        lives: sim.player_hp(),
        score: sim.score(),
        army: sim.allies().total_weight(),
        valid: true,
    };
    // New HUD entities (fresh run) start empty, so refresh if any are empty.
    let fresh = texts.iter().any(|(_, t)| t.0.is_empty());
    if *cache == now && !fresh {
        return;
    }
    *cache = now;
    let max_hp = game.level.base_hp.max(1);
    for (kind, mut text) in &mut texts {
        let s = &mut text.0;
        s.clear();
        let _ = match kind {
            HudText::Level => write!(s, "{}", game.level.name),
            HudText::Base => write!(s, "ENEMY BASE  {} / {}", now.base_hp, max_hp),
            HudText::Lives => write!(s, "LIVES  {}", now.lives),
            HudText::Score => write!(s, "SCORE  {}", now.score),
        };
    }
    if let Ok(mut node) = bar.single_mut() {
        node.width = percent(100.0 * now.base_hp as f32 / max_hp as f32);
    }
    for (l, mut text) in &mut labels {
        let s = &mut text.0;
        match l.anchor {
            Anchor::Cannon => {
                s.clear();
                if now.army > 0 {
                    let _ = write!(s, "{}", now.army);
                }
            }
            Anchor::Gate(_) => {}
        }
    }
}

fn place_world_labels(
    game: Res<Game>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut labels: Query<(&WorldLabel, &mut Node, &mut Visibility, &mut UiTransform)>,
) {
    let Ok((cam, cam_tf)) = camera.single() else {
        return;
    };
    let sim = &game.sim;
    let t = sim.time();
    for (l, mut node, mut vis, mut ui_tf) in &mut labels {
        let (world, scale, shown) = match l.anchor {
            Anchor::Gate(i) => {
                let Some(g) = sim.gates().get(i) else {
                    continue;
                };
                let (off, active) = g.state_at(t);
                let pulse = game.gate_pulse[i];
                (
                    Vec3::new((g.x_min + g.x_max) * 0.5 + off, 2.3, g.z),
                    1.0 + 0.5 * pulse,
                    active,
                )
            }
            Anchor::Cannon => (
                Vec3::new(sim.cannon_x(), 2.2, -0.6),
                1.0,
                !sim.allies().is_empty(),
            ),
        };
        let Ok(p) = cam.world_to_viewport(cam_tf, world) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let left = px(p.x - LABEL_W * 0.5);
        let top = px(p.y - l.size * 0.6);
        if node.left != left || node.top != top {
            node.left = left;
            node.top = top;
        }
        let s = Vec2::splat(scale);
        if ui_tf.scale != s {
            ui_tf.scale = s;
        }
        vis.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn spawn_results(mut commands: Commands, game: Res<Game>) {
    let won = game.sim.outcome() == Outcome::Won;
    let last = game.level_idx + 1 >= campaign::len();
    let title = if won { "VICTORY!" } else { "DEFEATED" };
    let mut stats = String::new();
    let _ = write!(
        stats,
        "{}\nScore {}   Peak army {}   Time {:.1}s",
        game.level.name,
        game.sim.score(),
        game.peak_army,
        game.sim.time()
    );
    if won && game.level.par_score > 0 {
        let stars = 1
            + (game.sim.score() >= game.level.par_score / 2) as u32
            + (game.sim.score() >= game.level.par_score) as u32;
        let _ = write!(stats, "\nStars {stars} / 3");
    }
    let hint = match (won, last) {
        (true, false) => "Enter / click: next level     R: retry     M: menu",
        (true, true) => "All tutorial levels cleared!     R: replay     M: menu",
        (false, _) => "Enter / click / R: try again     M: menu",
    };
    commands.spawn((
        DespawnOnExit(AppState::Results),
        full_screen_column(),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        children![
            big_text(title, 80.0),
            (
                Text::new(stats),
                TextFont {
                    font_size: FontSize::Px(28.0),
                    ..default()
                },
                TextLayout::justify(Justify::Center),
                TextColor(Color::srgb(0.95, 0.95, 1.0)),
            ),
            small_text(hint),
        ],
    ));
}

fn results_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut game: ResMut<Game>,
    mut progress: ResMut<Progress>,
    mut next: ResMut<NextState<AppState>>,
) {
    let won = game.sim.outcome() == Outcome::Won;
    let last = game.level_idx + 1 >= campaign::len();
    let confirm = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Space])
        || mouse.just_pressed(MouseButton::Left);
    if keys.any_just_pressed([KeyCode::KeyM, KeyCode::Escape]) {
        next.set(AppState::Menu);
    } else if keys.just_pressed(KeyCode::KeyR) || (confirm && (!won || last)) {
        let idx = game.level_idx;
        game.load(idx);
        next.set(AppState::Playing);
    } else if confirm {
        let idx = game.level_idx + 1;
        progress.selected = idx;
        game.load(idx);
        next.set(AppState::Playing);
    }
}
