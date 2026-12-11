//! Camera framing and shake (PLAN.md §5 camera, shake rules).
//!
//! The camera is fitted to each level: the field of view is chosen so the
//! lane has the same *horizontal* extent in any window shape, then the
//! closest pitch/height/distance is searched that keeps the whole lane (near
//! corners to the top of the enemy castle) on screen with room for the HUD.

use bevy::{prelude::*, window::PrimaryWindow};

use crate::{
    juice::{Juice, Shake},
    sim_bridge::Game,
};

/// Horizontal field of view the lane is framed for.
const HFOV_DEG: f32 = 58.0;
const MIN_FOV_Y: f32 = 34.0;
const MAX_FOV_Y: f32 = 72.0;

#[derive(Resource)]
pub struct CameraRig {
    pub base: Transform,
    built_for: Option<(u32, u32)>,
    window: Vec2,
}

impl Default for CameraRig {
    fn default() -> Self {
        Self {
            base: Transform::default(),
            built_for: None,
            window: Vec2::ZERO,
        }
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraRig>().add_systems(
            Update,
            (fit_camera, apply_shake)
                .chain()
                .run_if(in_state(crate::app_state::InGame)),
        );
    }
}

fn fit_camera(
    game: Res<Game>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut rig: ResMut<CameraRig>,
    mut camera: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    let Ok(win) = window.single() else {
        return;
    };
    let size = Vec2::new(win.width(), win.height());
    let key = (game.generation, (size.x as u32) << 16 ^ size.y as u32);
    if rig.built_for == Some(key) {
        return;
    }
    rig.built_for = Some(key);
    rig.window = size;
    let aspect = (size.x / size.y.max(1.0)).max(0.3);
    let tx = (HFOV_DEG.to_radians() * 0.5).tan();
    let fov_y = (2.0 * (tx / aspect).atan()).clamp(MIN_FOV_Y.to_radians(), MAX_FOV_Y.to_radians());
    let (pos, dir) = fit(game.level.lane_len, game.level.half_w, aspect, fov_y);
    rig.base = Transform::from_translation(pos).looking_to(dir, Vec3::Y);
    if let Ok((mut tf, mut proj)) = camera.single_mut() {
        *tf = rig.base;
        if let Projection::Perspective(p) = proj.as_mut() {
            p.fov = fov_y;
        }
    }
}

/// Search for the closest camera that keeps the lane in view.
fn fit(len: f32, hw: f32, aspect: f32, fov_y: f32) -> (Vec3, Vec3) {
    let ty = (fov_y * 0.5).tan();
    let tx = ty * aspect;
    let mut best: Option<(f32, Vec3, Vec3)> = None;
    for pitch_deg in [36.0f32, 40.0, 44.0, 48.0, 52.0, 56.0, 60.0] {
        let th = pitch_deg.to_radians();
        let f = Vec3::new(0.0, -th.sin(), th.cos());
        let u = Vec3::new(0.0, th.cos(), th.sin());
        let mut h = 5.0;
        while h < 90.0 {
            let mut z0 = -90.0;
            while z0 < 2.0 {
                let c = Vec3::new(0.0, h, z0);
                let ndc = |p: Vec3| -> Option<(f32, f32, f32)> {
                    let d = p - c;
                    let depth = d.dot(f);
                    if depth < 0.5 {
                        return None;
                    }
                    Some((d.x / (depth * tx), d.dot(u) / (depth * ty), depth))
                };
                // Castle top, near lane corners and the near cannon.
                let top = ndc(Vec3::new(0.0, 6.0, len + 0.5));
                let near_l = ndc(Vec3::new(-hw - 0.6, 0.0, -1.0));
                let near_r = ndc(Vec3::new(hw + 0.6, 0.0, -1.0));
                if let (Some(t), Some(l), Some(r)) = (top, near_l, near_r)
                    && t.1 <= 0.84
                    && l.1 >= -0.80
                    && l.0.abs() <= 0.97
                    && r.0.abs() <= 0.97
                {
                    // Prefer the biggest lane on screen (smallest near depth).
                    let score = l.2 + 0.02 * h;
                    if best.is_none_or(|b| score < b.0) {
                        best = Some((score, c, f));
                    }
                }
                z0 += 0.5;
            }
            h += 0.5;
        }
    }
    match best {
        Some((_, c, f)) => (c, f),
        None => (
            Vec3::new(0.0, len * 0.5, -len * 0.4),
            Vec3::new(0.0, -0.7, 0.7).normalize(),
        ),
    }
}

fn apply_shake(
    time: Res<Time<Real>>,
    juice: Res<Juice>,
    rig: Res<CameraRig>,
    mut shake: ResMut<Shake>,
    mut camera: Query<&mut Transform, With<Camera3d>>,
) {
    let Ok(mut tf) = camera.single_mut() else {
        return;
    };
    let dt = time.delta_secs().min(0.1);
    shake.trauma = (shake.trauma - juice.shake_decay * dt).max(0.0);
    if shake.trauma <= 0.0 {
        if *tf != rig.base {
            *tf = rig.base;
        }
        return;
    }
    let s = shake.trauma * shake.trauma;
    let t = time.elapsed_secs();
    let n = |f: f32, o: f32| (t * f + o).sin() * 0.6 + (t * f * 2.3 + o * 1.7).sin() * 0.4;
    let right = rig.base.right();
    let up = rig.base.up();
    let off = right * (n(31.0, 0.0) * s * juice.shake_offset)
        + up * (n(37.0, 1.3) * s * juice.shake_offset);
    let mut out = *tf;
    out.translation = rig.base.translation + off;
    out.rotation = rig.base.rotation * Quat::from_rotation_z(n(23.0, 2.1) * s * juice.shake_roll);
    *tf = out;
}
