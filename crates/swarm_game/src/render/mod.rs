//! Rendering: the instanced unit pipeline plus the lane scene (PLAN.md §6).
//!
//! All static decoration (grass, lane tiles, curbs, trees, rocks, hills,
//! clouds) is merged into a handful of vertex-coloured meshes, so a whole
//! level is a few draw calls. The scene is rebuilt only when a level loads.

pub mod camera;
pub mod instancing;

use bevy::{light::GlobalAmbientLight, prelude::*};
use swarm_sim::GateOp;

use crate::{app_state::InGame, sim_bridge::Game};

pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((instancing::UnitInstancingPlugin, camera::CameraPlugin))
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.85, 0.9, 1.0),
                brightness: 520.0,
                affects_lightmapped_meshes: true,
            })
            .init_resource::<SceneGeneration>()
            .add_systems(Startup, setup_static)
            .add_systems(OnEnter(InGame), sky_on)
            .add_systems(OnExit(InGame), sky_off)
            .add_systems(
                Update,
                (rebuild_level_scene, animate_scene)
                    .chain()
                    .run_if(in_state(InGame)),
            );
    }
}

pub const SKY: Color = Color::srgb(0.47, 0.72, 0.95);
pub const MENU_BG: Color = Color::srgb(0.07, 0.08, 0.13);

fn sky_on(mut clear: ResMut<ClearColor>) {
    clear.0 = SKY;
}

fn sky_off(mut clear: ResMut<ClearColor>) {
    clear.0 = MENU_BG;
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

/// White overlay that flashes when the base is hit.
#[derive(Component)]
struct BaseFlash;

#[derive(Resource)]
struct FlashMat(Handle<StandardMaterial>);

#[derive(Component)]
struct CannonVisual;

#[derive(Component)]
struct CannonBarrel;

// ---------------------------------------------------------------------------
// Mesh helpers
// ---------------------------------------------------------------------------

fn cuboid(x: f32, y: f32, z: f32) -> Mesh {
    Mesh::from(Cuboid::new(x, y, z))
}

fn cyl(r: f32, h: f32, res: u32) -> Mesh {
    Cylinder::new(r, h).mesh().resolution(res).build()
}

fn cone(r: f32, h: f32, res: u32) -> Mesh {
    Cone {
        radius: r,
        height: h,
    }
    .mesh()
    .resolution(res)
    .build()
}

fn ball(r: f32, sectors: u32, stacks: u32) -> Mesh {
    Sphere::new(r).mesh().uv(sectors, stacks)
}

fn plane(w: f32, l: f32) -> Mesh {
    Mesh::from(Plane3d::default().mesh().size(w, l))
}

/// Accumulates vertex-coloured parts into one mesh.
#[derive(Default)]
struct Merge {
    mesh: Option<Mesh>,
}

impl Merge {
    fn add(&mut self, m: Mesh, at: Transform, color: Color) -> &mut Self {
        let mut m = m.transformed_by(at);
        let n = m.count_vertices();
        let c = LinearRgba::from(color).to_f32_array();
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![c; n]);
        match &mut self.mesh {
            None => self.mesh = Some(m),
            Some(acc) => {
                if acc.merge(&m).is_err() {
                    warn!("scene mesh merge failed");
                }
            }
        }
        self
    }

    fn take(self) -> Mesh {
        self.mesh.unwrap_or_else(|| cuboid(0.001, 0.001, 0.001))
    }
}

fn at(x: f32, y: f32, z: f32) -> Transform {
    Transform::from_xyz(x, y, z)
}

fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

// ---------------------------------------------------------------------------
// Units
// ---------------------------------------------------------------------------

/// Set the part id (uv.x) and leg side (uv.y) on a mesh.
fn with_part(mut m: Mesh, part: f32, side: f32) -> Mesh {
    let n = m.count_vertices();
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[part, side]; n]);
    m
}

/// Toon soldier: stubby legs, round body, big head, helmet, blob shadow.
/// Feet at y = 0, ~1 unit wide. Part ids are read by `units.wesl`.
fn soldier_mesh() -> Mesh {
    let mut parts: Vec<Mesh> = Vec::new();
    // Shadow disc (part 3).
    parts.push(with_part(
        cyl(0.62, 0.02, 14).transformed_by(at(0.0, 0.02, 0.0)),
        3.0,
        0.0,
    ));
    // Legs (part 2), swing about the hip.
    for side in [-1.0f32, 1.0] {
        parts.push(with_part(
            Capsule3d::new(0.13, 0.22)
                .mesh()
                .longitudes(8)
                .latitudes(4)
                .build()
                .transformed_by(at(0.18 * side, 0.24, 0.0)),
            2.0,
            side,
        ));
    }
    // Body (part 0).
    parts.push(with_part(
        Capsule3d::new(0.36, 0.34)
            .mesh()
            .longitudes(12)
            .latitudes(5)
            .build()
            .transformed_by(at(0.0, 0.78, 0.0)),
        0.0,
        0.0,
    ));
    // Head (part 1).
    parts.push(with_part(
        ball(0.34, 12, 8).transformed_by(at(0.0, 1.38, 0.02)),
        1.0,
        0.0,
    ));
    // Helmet (part 5): a flattened dome slightly larger than the head.
    parts.push(with_part(
        ball(0.37, 12, 6).transformed_by(
            Transform::from_xyz(0.0, 1.47, -0.01).with_scale(Vec3::new(1.0, 0.7, 1.0)),
        ),
        5.0,
        0.0,
    ));
    // Little arms (part 0).
    for side in [-1.0f32, 1.0] {
        parts.push(with_part(
            ball(0.13, 6, 4).transformed_by(at(0.42 * side, 0.82, 0.08)),
            0.0,
            0.0,
        ));
    }
    let mut it = parts.into_iter();
    let mut mesh = it.next().expect("soldier has parts");
    for p in it {
        if mesh.merge(&p).is_err() {
            warn!("soldier mesh: merge failed");
        }
    }
    mesh
}

fn particle_mesh() -> Mesh {
    let m = Sphere::new(0.5)
        .mesh()
        .ico(0)
        .unwrap_or_else(|_| ball(0.5, 5, 3));
    with_part(m, 4.0, 0.0)
}

fn setup_static(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    let allies = meshes.add(soldier_mesh());
    let enemies = meshes.add(soldier_mesh());
    let particle = meshes.add(particle_mesh());
    instancing::spawn_batches(&mut commands, allies, enemies, particle);
    commands.spawn((
        DirectionalLight {
            illuminance: 11_000.0,
            color: Color::srgb(1.0, 0.96, 0.88),
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(5.0, 12.0, -7.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

// ---------------------------------------------------------------------------
// Gates
// ---------------------------------------------------------------------------

pub fn gate_color(op: GateOp) -> Color {
    if op.is_good() {
        Color::srgb(0.20, 0.62, 1.0)
    } else {
        Color::srgb(1.0, 0.22, 0.28)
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

pub const GATE_H: f32 = 1.7;

struct GateMats {
    panel: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
    post: Handle<StandardMaterial>,
}

fn gate_mats(materials: &mut Assets<StandardMaterial>, c: Color) -> GateMats {
    GateMats {
        panel: materials.add(StandardMaterial {
            base_color: c.with_alpha(0.42),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
        glow: materials.add(StandardMaterial {
            base_color: c.with_alpha(0.30),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        }),
        post: materials.add(StandardMaterial {
            base_color: c.mix(&Color::WHITE, 0.25),
            emissive: LinearRgba::from(c) * 1.5,
            perceptual_roughness: 0.4,
            ..default()
        }),
    }
}

// ---------------------------------------------------------------------------
// Level scene
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn rebuild_level_scene(
    mut commands: Commands,
    game: Res<Game>,
    mut built: ResMut<SceneGeneration>,
    old: Query<Entity, With<LevelEntity>>,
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

    // One lit material for everything vertex-coloured, one unlit for sky bits.
    let lit = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.95,
        reflectance: 0.05,
        ..default()
    });
    let unlit = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        unlit: true,
        ..default()
    });

    // ---- ground, lane, curbs, props (lit, merged) -------------------------
    let mut deco = Merge::default();
    let z_mid = len * 0.5;
    let grass_a = Color::srgb(0.38, 0.68, 0.30);
    let grass_b = Color::srgb(0.33, 0.61, 0.27);
    deco.add(
        plane(400.0, len + 260.0),
        at(0.0, -0.06, z_mid),
        Color::srgb(0.30, 0.55, 0.25),
    );
    // Mown stripes either side of the lane.
    let band = 6.0;
    let mut z = -20.0;
    let mut k = 0;
    while z < len + 30.0 {
        let c = if k % 2 == 0 { grass_a } else { grass_b };
        for s in [-1.0f32, 1.0] {
            deco.add(
                plane(60.0, band),
                at(s * (hw + 30.5), -0.04, z + band * 0.5),
                c,
            );
        }
        z += band;
        k += 1;
    }
    // Lane tiles: alternating two stone tones every 3 units.
    let tile = 3.0;
    let tile_a = Color::srgb(0.74, 0.79, 0.88);
    let tile_b = Color::srgb(0.67, 0.73, 0.84);
    let mut z = -4.0;
    let mut k = 0;
    while z < len + 1.0 {
        let c = if k % 2 == 0 { tile_a } else { tile_b };
        deco.add(plane(hw * 2.0, tile), at(0.0, 0.0, z + tile * 0.5), c);
        z += tile;
        k += 1;
    }
    // Faint lane dividers so lateral movement reads.
    let divider = Color::srgb(0.58, 0.64, 0.78);
    let dividers = ((hw * 2.0) / 2.5).floor() as i32;
    for i in 1..dividers {
        let x = -hw + (hw * 2.0) * i as f32 / dividers as f32;
        deco.add(plane(0.07, len + 4.0), at(x, 0.004, z_mid), divider);
    }
    // Curbs: stone wall with alternating blue/white caps.
    let curb = Color::srgb(0.86, 0.87, 0.9);
    let cap_a = Color::srgb(0.25, 0.5, 0.95);
    let cap_b = Color::srgb(0.96, 0.96, 1.0);
    for s in [-1.0f32, 1.0] {
        deco.add(
            cuboid(0.6, 0.55, len + 6.0),
            at(s * (hw + 0.3), 0.27, z_mid - 1.0),
            curb,
        );
        let mut z = -3.0;
        let mut k = 0;
        while z < len + 1.5 {
            let c = if k % 2 == 0 { cap_a } else { cap_b };
            deco.add(cuboid(0.7, 0.14, 1.9), at(s * (hw + 0.3), 0.6, z + 1.0), c);
            z += 2.0;
            k += 1;
        }
    }
    // Start pad under the cannon with a hazard line (enemies crossing it cost a life).
    deco.add(
        plane(hw * 2.0, 2.2),
        at(0.0, 0.006, -1.1),
        Color::srgb(0.34, 0.4, 0.55),
    );
    let stripe_w = 0.9;
    let n = ((hw * 2.0) / stripe_w).ceil() as i32;
    for i in 0..n {
        let c = if i % 2 == 0 {
            Color::srgb(1.0, 0.82, 0.15)
        } else {
            Color::srgb(0.15, 0.15, 0.2)
        };
        deco.add(
            plane(stripe_w, 0.42),
            at(-hw + stripe_w * (i as f32 + 0.5), 0.012, 0.0),
            c,
        );
    }

    // Trees, bushes and rocks along both sides.
    let trunk = Color::srgb(0.45, 0.30, 0.18);
    let leaf_a = Color::srgb(0.18, 0.55, 0.28);
    let leaf_b = Color::srgb(0.24, 0.66, 0.30);
    let leaf_c = Color::srgb(0.95, 0.62, 0.20);
    let mut i = 0u32;
    let mut z = -8.0;
    while z < len + 40.0 {
        for s in [-1.0f32, 1.0] {
            let r = hash(i * 7 + 1);
            let r2 = hash(i * 7 + 2);
            let r3 = hash(i * 7 + 3);
            let x = s * (hw + 2.6 + r * 7.0 + if z > len { 4.0 } else { 0.0 });
            let zz = z + r2 * 3.0;
            let sc = 0.85 + r3 * 0.75;
            let lc = if r3 > 0.85 {
                leaf_c
            } else if r2 > 0.5 {
                leaf_a
            } else {
                leaf_b
            };
            deco.add(cyl(0.22 * sc, 1.3 * sc, 7), at(x, 0.65 * sc, zz), trunk);
            deco.add(cone(1.25 * sc, 2.2 * sc, 9), at(x, 2.1 * sc, zz), lc);
            deco.add(
                cone(0.95 * sc, 1.8 * sc, 9),
                at(x, 3.0 * sc, zz),
                lc.mix(&Color::WHITE, 0.12),
            );
            i += 1;
            if hash(i * 11 + 5) > 0.55 {
                // A bush or rock nearer the lane.
                let bx = s * (hw + 1.5 + hash(i * 13) * 1.6);
                let bz = z + hash(i * 17) * 4.0;
                if hash(i * 19) > 0.5 {
                    deco.add(
                        ball(0.55, 8, 5)
                            .transformed_by(Transform::from_scale(Vec3::new(1.2, 0.8, 1.0))),
                        at(bx, 0.35, bz),
                        Color::srgb(0.22, 0.6, 0.3),
                    );
                } else {
                    deco.add(
                        ball(0.45, 6, 4)
                            .transformed_by(Transform::from_scale(Vec3::new(1.2, 0.7, 0.9))),
                        at(bx, 0.25, bz),
                        Color::srgb(0.6, 0.62, 0.66),
                    );
                }
            }
        }
        z += 5.2;
    }
    // Rolling hills far behind the castle.
    for h in 0..9u32 {
        let hx = -70.0 + h as f32 * 17.5 + hash(h + 100) * 6.0;
        let r = 14.0 + hash(h + 200) * 10.0;
        deco.add(
            ball(r, 16, 8),
            at(hx, -r * 0.55, len + 55.0 + hash(h + 300) * 14.0),
            Color::srgb(0.27, 0.52, 0.34)
                .mix(&Color::srgb(0.55, 0.72, 0.85), 0.25 + 0.4 * hash(h + 400)),
        );
    }
    commands.spawn((
        LevelEntity,
        Mesh3d(meshes.add(deco.take())),
        MeshMaterial3d(lit.clone()),
        Transform::default(),
    ));

    // ---- clouds (unlit, merged) -------------------------------------------
    let mut sky = Merge::default();
    for c in 0..10u32 {
        let cx = -60.0 + hash(c + 500) * 120.0;
        let cz = len * 0.3 + hash(c + 600) * (len + 60.0);
        let cy = 26.0 + hash(c + 700) * 14.0;
        let w = 5.0 + hash(c + 800) * 5.0;
        for p in 0..3i32 {
            let off = (p as f32 - 1.0) * w * 0.55;
            sky.add(
                ball(w * (0.55 + 0.2 * (1 - (p - 1).abs()) as f32), 10, 6)
                    .transformed_by(Transform::from_scale(Vec3::new(1.0, 0.45, 0.8))),
                at(cx + off, cy, cz),
                Color::srgb(1.0, 1.0, 1.0),
            );
        }
    }
    commands.spawn((
        LevelEntity,
        Mesh3d(meshes.add(sky.take())),
        MeshMaterial3d(unlit.clone()),
        Transform::default(),
    ));

    // ---- gates ---------------------------------------------------------------
    let good = gate_mats(&mut materials, gate_color(GateOp::Mul(2)));
    let bad = gate_mats(&mut materials, gate_color(GateOp::Kill));
    let panel_mesh = meshes.add(cuboid(1.0, GATE_H, 0.05));
    let glow_mesh = meshes.add(plane(1.0, 2.2));
    let post_mesh = meshes.add(cuboid(0.24, GATE_H + 0.45, 0.24));
    let bar_mesh = meshes.add(cuboid(1.0, 0.22, 0.24));
    let orb_mesh = meshes.add(ball(0.24, 10, 6));
    for (i, g) in game.sim.gates().iter().enumerate() {
        let m = if g.op.is_good() { &good } else { &bad };
        let w = g.x_max - g.x_min;
        let cx = (g.x_min + g.x_max) * 0.5;
        commands
            .spawn((
                LevelEntity,
                GateVisual(i),
                Transform::from_xyz(cx, 0.0, g.z),
                Visibility::default(),
            ))
            .with_children(|p| {
                p.spawn((
                    Mesh3d(panel_mesh.clone()),
                    MeshMaterial3d(m.panel.clone()),
                    Transform::from_xyz(0.0, GATE_H * 0.5, 0.0).with_scale(Vec3::new(w, 1.0, 1.0)),
                ));
                p.spawn((
                    Mesh3d(glow_mesh.clone()),
                    MeshMaterial3d(m.glow.clone()),
                    Transform::from_xyz(0.0, 0.02, 0.0).with_scale(Vec3::new(w, 1.0, 1.0)),
                ));
                p.spawn((
                    Mesh3d(bar_mesh.clone()),
                    MeshMaterial3d(m.post.clone()),
                    Transform::from_xyz(0.0, GATE_H + 0.12, 0.0).with_scale(Vec3::new(
                        w + 0.24,
                        1.0,
                        1.0,
                    )),
                ));
                for s in [-0.5, 0.5] {
                    p.spawn((
                        Mesh3d(post_mesh.clone()),
                        MeshMaterial3d(m.post.clone()),
                        Transform::from_xyz(s * w, (GATE_H + 0.45) * 0.5, 0.0),
                    ));
                    p.spawn((
                        Mesh3d(orb_mesh.clone()),
                        MeshMaterial3d(m.post.clone()),
                        Transform::from_xyz(s * w, GATE_H + 0.5, 0.0),
                    ));
                }
            });
    }

    // ---- enemy castle ---------------------------------------------------------
    let base_z = len - 0.1;
    let mut castle = Merge::default();
    let stone = Color::srgb(0.70, 0.66, 0.62);
    let stone_dark = Color::srgb(0.52, 0.48, 0.47);
    let brick = Color::srgb(0.60, 0.40, 0.36);
    let roof = Color::srgb(0.82, 0.14, 0.16);
    let gold = Color::srgb(1.0, 0.8, 0.2);
    let dark = Color::srgb(0.12, 0.08, 0.1);
    let wall_w = hw * 2.0 + 0.9;
    // Curtain wall with a darker plinth and battlements.
    castle.add(cuboid(wall_w, 0.9, 2.0), at(0.0, 0.45, 0.0), stone_dark);
    castle.add(cuboid(wall_w, 1.9, 1.8), at(0.0, 1.85, 0.05), stone);
    let merlons = ((wall_w / 1.1) as i32).max(2);
    for m in 0..merlons {
        let x = -wall_w * 0.5 + 0.55 + m as f32 * (wall_w - 1.1) / (merlons - 1) as f32;
        castle.add(cuboid(0.62, 0.6, 0.55), at(x, 3.1, -0.5), stone);
    }
    // Central keep.
    castle.add(cuboid(3.8, 5.0, 2.2), at(0.0, 2.5, 0.8), stone);
    castle.add(cuboid(4.2, 0.4, 2.6), at(0.0, 5.1, 0.8), stone_dark);
    for m in 0..5 {
        castle.add(
            cuboid(0.6, 0.6, 0.6),
            at(-1.7 + m as f32 * 0.85, 5.55, 0.0),
            stone,
        );
    }
    castle.add(
        cone(2.2, 2.2, 4).transformed_by(Transform::from_rotation(Quat::from_rotation_y(0.785))),
        at(0.0, 6.5, 0.9),
        roof,
    );
    // Door and frame.
    castle.add(cuboid(2.0, 2.4, 0.3), at(0.0, 1.2, -1.0), brick);
    castle.add(cuboid(1.5, 2.0, 0.34), at(0.0, 1.0, -1.04), dark);
    castle.add(
        ball(0.75, 10, 4).transformed_by(Transform::from_scale(Vec3::new(1.0, 0.8, 0.2))),
        at(0.0, 2.0, -1.04),
        dark,
    );
    // Windows.
    for x in [-1.1f32, 1.1] {
        castle.add(cuboid(0.5, 0.8, 0.3), at(x, 3.6, -0.34), dark);
    }
    // Round towers with red roofs.
    for s in [-1.0f32, 1.0] {
        let x = s * (hw - 0.1);
        castle.add(cyl(1.25, 6.0, 14), at(x, 3.0, 0.3), stone);
        castle.add(cyl(1.5, 0.5, 14), at(x, 6.2, 0.3), stone_dark);
        castle.add(cone(1.75, 2.6, 14), at(x, 7.75, 0.3), roof);
        castle.add(cuboid(0.5, 0.8, 0.3), at(x, 4.2, -0.88), dark);
        castle.add(ball(0.18, 6, 4), at(x, 9.15, 0.3), gold);
    }
    // Flag on the keep.
    castle.add(
        cyl(0.06, 2.6, 6),
        at(0.0, 7.2, 0.9),
        Color::srgb(0.85, 0.85, 0.88),
    );
    castle.add(
        cuboid(1.2, 0.7, 0.06),
        at(0.62, 8.1, 0.9),
        Color::srgb(0.9, 0.1, 0.15),
    );
    castle.add(ball(0.12, 6, 4), at(0.0, 8.55, 0.9), gold);
    let flash_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, 0.0),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        ..default()
    });
    commands.insert_resource(FlashMat(flash_mat.clone()));
    commands
        .spawn((
            LevelEntity,
            BaseVisual,
            Transform::from_xyz(0.0, 0.0, base_z),
            Visibility::default(),
        ))
        .with_children(|p| {
            p.spawn((
                Mesh3d(meshes.add(castle.take())),
                MeshMaterial3d(lit.clone()),
            ));
            p.spawn((
                BaseFlash,
                Mesh3d(meshes.add(cuboid(wall_w + 0.1, 3.2, 2.1))),
                MeshMaterial3d(flash_mat),
                Transform::from_xyz(0.0, 1.6, -0.02),
                Visibility::Hidden,
            ));
        });

    // ---- cannon ----------------------------------------------------------------
    let mut body = Merge::default();
    let blue = Color::srgb(0.18, 0.46, 0.95);
    let blue_l = Color::srgb(0.35, 0.65, 1.0);
    let steel = Color::srgb(0.30, 0.33, 0.40);
    let side_rot = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    for s in [-1.0f32, 1.0] {
        body.add(
            cyl(0.5, 0.28, 14).transformed_by(Transform::from_rotation(side_rot)),
            at(0.75 * s, 0.5, 0.0),
            steel,
        );
        body.add(
            cyl(0.18, 0.32, 8).transformed_by(Transform::from_rotation(side_rot)),
            at(0.75 * s, 0.5, 0.0),
            Color::srgb(0.9, 0.8, 0.3),
        );
    }
    body.add(cyl(0.75, 0.5, 16), at(0.0, 0.62, 0.0), blue);
    body.add(cyl(0.8, 0.12, 16), at(0.0, 0.4, 0.0), blue_l);
    body.add(ball(0.62, 14, 9), at(0.0, 0.98, 0.0), blue_l);
    let fwd = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let mut barrel = Merge::default();
    barrel.add(
        cyl(0.3, 2.2, 12).transformed_by(Transform::from_rotation(fwd)),
        at(0.0, 0.0, 0.0),
        steel,
    );
    barrel.add(
        cyl(0.4, 0.26, 12).transformed_by(Transform::from_rotation(fwd)),
        at(0.0, 0.0, 1.05),
        Color::srgb(0.9, 0.8, 0.3),
    );
    let barrel_mesh = meshes.add(barrel.take());
    commands
        .spawn((
            LevelEntity,
            CannonVisual,
            Transform::from_xyz(game.sim.cannon_x(), 0.0, -0.6),
            Visibility::default(),
        ))
        .with_children(|p| {
            p.spawn((Mesh3d(meshes.add(body.take())), MeshMaterial3d(lit.clone())));
            p.spawn((
                CannonBarrel,
                Mesh3d(barrel_mesh),
                MeshMaterial3d(lit.clone()),
                Transform::from_xyz(0.0, 1.05, 1.35),
            ));
        });
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn animate_scene(
    game: Res<Game>,
    flash_mat: Option<Res<FlashMat>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gates: Query<(&GateVisual, &mut Transform, &mut Visibility)>,
    mut base: Query<
        &mut Transform,
        (
            With<BaseVisual>,
            Without<GateVisual>,
            Without<CannonVisual>,
            Without<CannonBarrel>,
        ),
    >,
    mut flash: Query<&mut Visibility, (With<BaseFlash>, Without<GateVisual>)>,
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
    mut last_flash: Local<f32>,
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
        let s = Vec3::new(1.0 + 0.04 * pulse, 1.0 + 0.16 * pulse, 1.0);
        if tf.scale != s {
            tf.scale = s;
        }
        vis.set_if_neq(if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if let Ok(mut tf) = base.single_mut() {
        let f = game.base_flash;
        let s = Vec3::new(1.0 + 0.025 * f, 1.0 - 0.06 * f, 1.0 + 0.025 * f);
        if tf.scale != s {
            tf.scale = s;
        }
    }
    let f = game.base_flash;
    if (f - *last_flash).abs() > 0.01 || (f == 0.0 && *last_flash != 0.0) {
        *last_flash = f;
        if let Some(fm) = &flash_mat
            && let Some(mut m) = materials.get_mut(&fm.0)
        {
            m.base_color = Color::srgba(1.0, 0.9, 0.8, 0.55 * f);
        }
        for mut v in &mut flash {
            v.set_if_neq(if f > 0.0 {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
    if let Ok(mut tf) = cannon.single_mut() {
        let x = game.sim.cannon_x();
        let z = -0.6 - 0.12 * game.recoil;
        if tf.translation.x != x || tf.translation.z != z {
            tf.translation.x = x;
            tf.translation.z = z;
        }
    }
    if let Ok(mut tf) = barrel.single_mut() {
        let z = 1.35 - 0.35 * game.recoil;
        if tf.translation.z != z {
            tf.translation.z = z;
        }
    }
}
