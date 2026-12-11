// Instanced unit + particle shader (PLAN.md §6.1): one draw call per batch.
// Walk hop/squash, leg swing, forward lean, spawn pop and hit flash all
// happen here from per-instance data, so the CPU only writes positions.
//
// Mesh UV carries the part: uv.x = part id, uv.y = leg side (+1 / -1).
//   0 body, 1 head, 2 leg, 3 shadow disc, 5 helmet.
// Particles use a different mesh and set the anim phase to -1000, which
// switches off all walk animation and draws them flat and bright.
import bevy_pbr::render::mesh_view_bindings::{view, globals};

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    // x, y, z, yaw
    @location(8) i_pos_yaw: vec4<f32>,
    // scale, flash 0..1, spawn age (s), anim phase
    @location(9) i_scale_flash: vec4<f32>,
    @location(10) i_color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) world_pos: vec3<f32>,
    @location(3) flash: f32,
    @location(4) part: f32,
};

fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    return 1.0 + c3 * u * u * u + c1 * u * u;
}

@vertex
fn vertex(v: Vertex) -> VertexOutput {
    let scale = v.i_scale_flash.x;
    let age = v.i_scale_flash.z;
    let phase = v.i_scale_flash.w;
    let yaw = v.i_pos_yaw.w;
    let is_particle = phase < -500.0;
    let part = select(v.uv.x, 4.0, is_particle);

    var p = v.position;
    var hop = 0.0;
    var s = scale;
    if (!is_particle) {
        // Spawn pop: 0 -> 1.2 -> 1 over 0.22 s.
        let pop = select(1.0, ease_out_back(clamp(age / 0.22, 0.0, 1.0)), age < 0.22);
        let walk = globals.time * 13.0 + phase;
        let step = sin(walk);
        if (part < 2.5) {
            // Body and head: hop, squash and lean forward.
            hop = abs(step) * 0.10;
            let squash = 1.0 + 0.06 * step;
            p = vec3(p.x / sqrt(squash), p.y * squash, p.z / sqrt(squash));
            p.z += p.y * 0.10;
        }
        if (part > 1.5 && part < 2.5) {
            // Legs swing from the hip (y = 0.34), opposite sides out of phase.
            let side = v.uv.y;
            p.z += sin(walk) * 0.26 * side;
            p.y += max(0.0, cos(walk) * side) * 0.08;
        }
        s = scale * max(pop, 0.0);
    }
    if (part > 2.5 && part < 3.5) {
        // Shadow disc stays on the ground and ignores the hop.
        hop = 0.0;
    }
    p *= s;

    let c = cos(yaw);
    let sn = sin(yaw);
    let rotated = vec3(c * p.x + sn * p.z, p.y, -sn * p.x + c * p.z);
    let n = vec3(c * v.normal.x + sn * v.normal.z, v.normal.y, -sn * v.normal.x + c * v.normal.z);

    let world = rotated + v.i_pos_yaw.xyz + vec3(0.0, hop * scale, 0.0);

    var out: VertexOutput;
    out.clip_position = view.clip_from_world * vec4(world, 1.0);
    out.color = v.i_color;
    out.normal = n;
    out.world_pos = world;
    out.flash = v.i_scale_flash.y;
    out.part = part;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let part = in.part;
    if (part > 3.5 && part < 4.5) {
        // Particle: flat, bright.
        return vec4(in.color.rgb * 1.25, 1.0);
    }
    if (part > 2.5 && part < 3.5) {
        // Blob shadow: a dark patch, tinted a little by the team colour.
        return vec4(0.20, 0.24, 0.33, 1.0);
    }
    var base = in.color.rgb;
    if (part > 0.5 && part < 1.5) {
        base = vec3(1.0, 0.80, 0.62);          // head: skin
    } else if (part > 1.5 && part < 2.5) {
        base = in.color.rgb * 0.45;            // legs: dark team colour
    } else if (part > 4.5) {
        base = mix(in.color.rgb * 0.7, vec3(1.0), 0.10); // helmet
    }
    let n = normalize(in.normal);
    let light = normalize(vec3(0.35, 1.0, -0.45));
    // Three-band toon ramp.
    let lambert = max(dot(n, light), 0.0);
    let band = floor(lambert * 3.0 + 0.5) / 3.0;
    let to_cam = normalize(view.world_position - in.world_pos);
    let rim = smoothstep(0.55, 0.95, 1.0 - max(dot(n, to_cam), 0.0)) * 0.35;
    var rgb = base * (0.55 + 0.6 * band) + vec3(rim);
    rgb = mix(rgb, vec3(1.0), in.flash);
    return vec4(rgb, 1.0);
}
