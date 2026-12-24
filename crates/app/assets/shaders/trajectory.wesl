import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct TrajectoryUniforms {
    params: vec4<f32>, // x: time_s, y: kind (0 = coast dashed, 1 = planned solid), z: dash_density, w: comet_speed
    color: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: TrajectoryUniforms;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = in.uv.x;
    let cross_v = abs(in.uv.y * 2.0 - 1.0);
    // Bright core with a soft feathered glow toward the ribbon edges.
    let core = exp(-cross_v * cross_v * 5.0);
    let edge = 1.0 - smoothstep(0.55, 1.0, cross_v);
    let profile = max(core, edge * 0.55);

    // Comet highlight travelling along the orbit, with a tail trailing behind the head.
    let head = fract(u.params.x * u.params.w);
    let delta = t - head;
    let wrapped = delta - round(delta);
    let ahead = wrapped / 0.018;
    let behind = wrapped / 0.075;
    let comet = exp(-behind * behind) * 0.85 + exp(-ahead * ahead) * 0.45;
    let head_core = exp(-(wrapped * wrapped) / 0.0001);
    let rgb = u.color.rgb * (0.68 + 0.55 * comet) + vec3<f32>(1.0, 0.96, 0.88) * head_core * 0.65;

    var alpha = u.color.a * profile * (1.0 + comet * 0.35);
    if u.params.y < 0.5 {
        // Anti-aliased coast dashes rather than a hard step edge.
        let dash = smoothstep(0.40, 0.50, fract(t * u.params.z));
        alpha *= mix(0.18, 1.0, dash);
    }
    return vec4<f32>(rgb, clamp(alpha, 0.0, 1.0));
}
