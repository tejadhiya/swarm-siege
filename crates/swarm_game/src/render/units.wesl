// Instanced unit shader (PLAN.md §6.1): one draw call per team.
// Walk bob, forward lean, spawn pop and hit flash all happen here from
// per-instance data, so the CPU only writes positions.
import bevy_pbr::render::mesh_view_bindings::{view, globals};

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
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

    // Spawn pop: 0 -> 1.2 -> 1 over 0.22 s.
    let pop = select(1.0, ease_out_back(clamp(age / 0.22, 0.0, 1.0)), age < 0.22);
    // Walk cycle: hop and squash.
    let step = sin(globals.time * 14.0 + phase);
    let hop = abs(step) * 0.18;
    let squash = 1.0 + 0.07 * step;

    var p = v.position;
    p = vec3(p.x / sqrt(squash), p.y * squash, p.z / sqrt(squash));
    // Lean forward a little (local +z is forward).
    p.z += p.y * 0.12;
    p *= scale * max(pop, 0.0);

    let c = cos(yaw);
    let s = sin(yaw);
    let rotated = vec3(c * p.x + s * p.z, p.y, -s * p.x + c * p.z);
    let n = vec3(c * v.normal.x + s * v.normal.z, v.normal.y, -s * v.normal.x + c * v.normal.z);

    let world = rotated + v.i_pos_yaw.xyz + vec3(0.0, hop * scale, 0.0);

    var out: VertexOutput;
    out.clip_position = view.clip_from_world * vec4(world, 1.0);
    out.color = v.i_color;
    out.normal = n;
    out.world_pos = world;
    out.flash = v.i_scale_flash.y;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let light = normalize(vec3(0.35, 1.0, -0.45));
    let lambert = max(dot(n, light), 0.0);
    let to_cam = normalize(view.world_position - in.world_pos);
    let rim = pow(1.0 - max(dot(n, to_cam), 0.0), 3.0) * 0.45;
    var rgb = in.color.rgb * (0.42 + 0.75 * lambert) + vec3(rim);
    rgb = mix(rgb, vec3(1.0), in.flash);
    return vec4(rgb, 1.0);
}
