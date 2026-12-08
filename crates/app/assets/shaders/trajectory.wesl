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
    let edge = 1.0 - smoothstep(0.50, 1.0, cross_v);

    // Comet highlight travelling along the orbit
    let head = fract(u.params.x * u.params.w);
    let d_wrap = min(abs(t - head), 1.0 - abs(t - head));
    let comet = exp(-d_wrap * d_wrap * 180.0);
    var rgb = u.color.rgb * (0.70 + 0.75 * comet);

    var alpha = u.color.a * edge;
    if u.params.y < 0.5 {
        let dash = step(0.45, fract(t * u.params.z));
        alpha *= mix(0.22, 1.0, dash);
    }
    return vec4<f32>(rgb, alpha);
}
