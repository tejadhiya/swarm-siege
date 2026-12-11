//! Rendering: the instanced unit pipeline plus a handful of ordinary meshes
//! for the lane, gates, enemy base and cannon (PLAN.md §6). The level scene
//! is a few dozen entities and is rebuilt only when a level loads.

pub mod instancing;

use bevy::{light::GlobalAmbientLight, prelude::*};
use swarm_sim::GateOp;

use crate::{app_state::InGame, sim_bridge::Game};

pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(instancing::UnitInstancingPlugin)
            .insert_resource(GlobalAmbientLight {
                color: Color::WHITE,
                brightness: 400.0,
                affects_lightmapped_meshes: true,
            })
            .init_resource::<SceneGeneration>()
            .add_systems(Startup, setup_static)
            .add_systems(
                Update,
                (rebuild_level_scene, animate_scene)
                    .chain()
                    .run_if(in_state(InGame)),
            );
    }
}

/// Which `Game::generation` the scene was built for.
#[derive(Resource, Default)]
struct SceneGeneration(Option<u32>);

/// Everything spawned for one level; despawned when the level changes.
#[derive(Component)]
struct LevelEntity;

#[derive(Component)]
pub struct GateVisual(pub usize);

#[derive(Component)]
struct BaseVisual;

#[derive(Component)]
struct CannonVisual;

#[derive(Component)]
struct CannonBarrel;

/// Low-poly "blob soldier": capsule body + round head, feet at y = 0,
/// about 1 unit wide at scale 1. ~150 triangles.
fn unit_mesh() -> Mesh {
    let mut body = Capsule3d::new(0.5, 0.45)
        .mesh()
        .longitudes(10)
        .latitudes(6)
        .build()
        .translated_by(Vec3::new(0.0, 0.725, 0.0));
    let head = Sphere::new(0.36)
        .mesh()
        .uv(10, 6)
        .translated_by(Vec3::new(0.0, 1.62, 0.04));
    if body.merge(&head).is_err() {
        warn!("unit mesh: could not merge head");
    }
    body
}

fn setup_static(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let unit_mesh = meshes.add(unit_mesh());
    instancing::spawn_batches(&mut commands, unit_mesh);
    commands.spawn((
        DirectionalLight {
            illuminance: 9000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(4.0, 10.0, -6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

pub fn gate_color(op: GateOp) -> Color {
    if op.is_good() {
        Color::srgb(0.15, 0.6, 1.0)
    } else {
        Color::srgb(1.0, 0.2, 0.25)
    }
}

/// Text shown on a gate.
pub fn gate_label(op: GateOp, buf: &mut String) {
    use std::fmt::Write as _;
    buf.clear();
    let _ = match op {
        GateOp::Mul(k) => write!(buf, "x{k}"),
        GateOp::Add(n) => write!(buf, "+{n}"),
        GateOp::Sub(n) => write!(buf, "-{n}"),
        GateOp::Div(k) => write!(buf, "/{k}"),
        GateOp::Kill => write!(buf, "KILL"),
    };
}

const GATE_H: f32 = 1.5;

fn rebuild_level_scene(
    mut commands: Commands,
    game: Res<Game>,
    mut built: ResMut<SceneGeneration>,
    old: Query<Entity, With<LevelEntity>>,
    mut camera: Query<&mut Transform, With<Camera3d>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if built.0 == Some(game.generation) {
        return;
    }
    built.0 = Some(game.generation);
    for e in &old {
        commands.entity(e).despawn();
    }
    let level = &game.level;
    let (len, hw) = (level.lane_len, level.half_w);

    // Camera: low behind the cannon, pitched ~40° down, so the near lane is
    // wide and the whole lane up to the base fits a 60° vertical FOV.
    if let Ok(mut cam) = camera.single_mut() {
        let (h, z0) = (len * 0.38, -len * 0.22);
        *cam =
            Transform::from_xyz(0.0, h, z0).looking_at(Vec3::new(0.0, 0.0, z0 + h * 1.19), Vec3::Y);
    }

    let mat = |materials: &mut Assets<StandardMaterial>, c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.9,
            ..default()
        })
    };

    // Lane floor, with a darker apron past each end.
    commands.spawn((
        LevelEntity,
        Mesh3d(meshes.add(Plane3d::default().mesh().size(hw * 2.0, len + 2.0))),
        MeshMaterial3d(mat(&mut materials, Color::srgb(0.32, 0.36, 0.46))),
        Transform::from_xyz(0.0, 0.0, len * 0.5),
    ));
    commands.spawn((
        LevelEntity,
        Mesh3d(meshes.add(Plane3d::default().mesh().size(hw * 2.0 + 60.0, len + 60.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.1, 0.16, 0.14),
            unlit: true,
            ..default()
        })),
        Transform::from_xyz(0.0, -0.02, len * 0.5),
    ));
    // Lane stripes every 4 units so speed reads.
    let stripe_mesh = meshes.add(Plane3d::default().mesh().size(hw * 2.0, 0.08));
    let stripe_mat = mat(&mut materials, Color::srgb(0.38, 0.42, 0.53));
    let mut z = 4.0;
    while z < len - 2.0 {
        commands.spawn((
            LevelEntity,
            Mesh3d(stripe_mesh.clone()),
            MeshMaterial3d(stripe_mat.clone()),
            Transform::from_xyz(0.0, 0.005, z),
        ));
        z += 4.0;
    }
    // Side rails.
    let rail_mesh = meshes.add(Cuboid::new(0.3, 0.4, len + 2.0));
    let rail_mat = mat(&mut materials, Color::srgb(0.85, 0.88, 0.95));
    for s in [-1.0, 1.0] {
        commands.spawn((
            LevelEntity,
            Mesh3d(rail_mesh.clone()),
            MeshMaterial3d(rail_mat.clone()),
            Transform::from_xyz(s * (hw + 0.15), 0.2, len * 0.5),
        ));
    }
    // Defence line the enemies must not cross.
    commands.spawn((
        LevelEntity,
        Mesh3d(meshes.add(Plane3d::default().mesh().size(hw * 2.0, 0.25))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.85, 0.2),
            unlit: true,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.01, 0.0),
    ));

    // Gates: translucent panel + two posts + top bar.
    let post_mesh = meshes.add(Cuboid::new(0.18, GATE_H + 0.2, 0.18));
    for (i, g) in game.sim.gates().iter().enumerate() {
        let w = g.x_max - g.x_min;
        let cx = (g.x_min + g.x_max) * 0.5;
        let color = gate_color(g.op);
        let panel_mat = materials.add(StandardMaterial {
            base_color: color.with_alpha(0.38),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        });
        let post_mat = materials.add(StandardMaterial {
            base_color: color,
            emissive: (color.to_linear() * 0.6),
            ..default()
        });
        commands
            .spawn((
                LevelEntity,
                GateVisual(i),
                Transform::from_xyz(cx, 0.0, g.z),
                Visibility::default(),
            ))
            .with_children(|p| {
                p.spawn((
                    Mesh3d(meshes.add(Cuboid::new(w, GATE_H, 0.06))),
                    MeshMaterial3d(panel_mat),
                    Transform::from_xyz(0.0, GATE_H * 0.5, 0.0),
                ));
                for s in [-0.5, 0.5] {
                    p.spawn((
                        Mesh3d(post_mesh.clone()),
                        MeshMaterial3d(post_mat.clone()),
                        Transform::from_xyz(s * w, (GATE_H + 0.2) * 0.5, 0.0),
                    ));
                }
                p.spawn((
                    Mesh3d(meshes.add(Cuboid::new(w + 0.18, 0.18, 0.18))),
                    MeshMaterial3d(post_mat.clone()),
                    Transform::from_xyz(0.0, GATE_H + 0.1, 0.0),
                ));
            });
    }

    // Enemy base: a fortress block across the end of the lane.
    let base_z = len - 1.0;
    let base_mat = mat(&mut materials, Color::srgb(0.55, 0.1, 0.12));
    let tower_mat = mat(&mut materials, Color::srgb(0.35, 0.06, 0.08));
    commands
        .spawn((
            LevelEntity,
            BaseVisual,
            Transform::from_xyz(0.0, 0.0, base_z),
            Visibility::default(),
        ))
        .with_children(|p| {
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(hw * 2.0 - 1.0, 2.2, 2.0))),
                MeshMaterial3d(base_mat.clone()),
                Transform::from_xyz(0.0, 1.1, 0.0),
            ));
            let tower = meshes.add(Cuboid::new(1.4, 3.6, 1.4));
            for s in [-1.0, 1.0] {
                p.spawn((
                    Mesh3d(tower.clone()),
                    MeshMaterial3d(tower_mat.clone()),
                    Transform::from_xyz(s * (hw - 1.0), 1.8, 0.3),
                ));
            }
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(2.4, 1.0, 0.3))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: Color::srgb(0.1, 0.02, 0.02),
                    ..default()
                })),
                Transform::from_xyz(0.0, 0.5, -1.0),
            ));
        });

    // Cannon: round base + barrel, slides on x.
    let cannon_mat = mat(&mut materials, Color::srgb(0.2, 0.55, 1.0));
    let barrel_mat = mat(&mut materials, Color::srgb(0.85, 0.9, 1.0));
    commands
        .spawn((
            LevelEntity,
            CannonVisual,
            Transform::from_xyz(game.sim.cannon_x(), 0.0, -0.6),
            Visibility::default(),
        ))
        .with_children(|p| {
            p.spawn((
                Mesh3d(meshes.add(Cylinder::new(0.8, 0.5))),
                MeshMaterial3d(cannon_mat.clone()),
                Transform::from_xyz(0.0, 0.25, 0.0),
            ));
            p.spawn((
                Mesh3d(meshes.add(Sphere::new(0.6).mesh().uv(12, 8))),
                MeshMaterial3d(cannon_mat),
                Transform::from_xyz(0.0, 0.6, 0.0),
            ));
            p.spawn((
                CannonBarrel,
                Mesh3d(meshes.add(Cylinder::new(0.28, 1.4))),
                MeshMaterial3d(barrel_mat),
                Transform::from_xyz(0.0, 0.8, 0.55)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2 - 0.25)),
            ));
        });
}

#[allow(clippy::type_complexity)]
fn animate_scene(
    game: Res<Game>,
    mut gates: Query<(&GateVisual, &mut Transform, &mut Visibility)>,
    mut base: Query<&mut Transform, (With<BaseVisual>, Without<GateVisual>, Without<CannonVisual>)>,
    mut cannon: Query<
        &mut Transform,
        (
            With<CannonVisual>,
            Without<GateVisual>,
            Without<BaseVisual>,
            Without<CannonBarrel>,
        ),
    >,
    mut barrel: Query<
        &mut Transform,
        (
            With<CannonBarrel>,
            Without<GateVisual>,
            Without<BaseVisual>,
            Without<CannonVisual>,
        ),
    >,
) {
    let t = game.sim.time();
    let sim_gates = game.sim.gates();
    for (gv, mut tf, mut vis) in &mut gates {
        let Some(g) = sim_gates.get(gv.0) else {
            continue;
        };
        let (off, active) = g.state_at(t);
        let x = (g.x_min + g.x_max) * 0.5 + off;
        if tf.translation.x != x {
            tf.translation.x = x;
        }
        let pulse = game.gate_pulse[gv.0];
        let s = 1.0 + 0.08 * pulse;
        if tf.scale.y != s {
            tf.scale = Vec3::new(1.0, s, 1.0);
        }
        let want = if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        vis.set_if_neq(want);
    }
    if let Ok(mut tf) = base.single_mut() {
        let f = game.base_flash;
        let s = Vec3::new(1.0 + 0.03 * f, 1.0 - 0.08 * f, 1.0 + 0.03 * f);
        if tf.scale != s {
            tf.scale = s;
        }
    }
    if let Ok(mut tf) = cannon.single_mut() {
        let x = game.sim.cannon_x();
        let z = -0.6 - 0.15 * game.recoil;
        if tf.translation.x != x || tf.translation.z != z {
            tf.translation.x = x;
            tf.translation.z = z;
        }
    }
    if let Ok(mut tf) = barrel.single_mut() {
        let s = 1.0 - 0.1 * game.recoil;
        let sc = Vec3::new(1.0 + 0.12 * game.recoil, s, 1.0 + 0.12 * game.recoil);
        if tf.scale != sc {
            tf.scale = sc;
        }
    }
}
