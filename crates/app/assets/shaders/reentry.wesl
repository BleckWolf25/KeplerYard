import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct ReentryUniforms {
    params: vec4<f32>,         // x: heat_flux_q, y: shield_occlusion, z: elapsed_s, w: eff_area_m2
    flow_and_size: vec4<f32>,  // xy: flow_dir, z: part_width_m, w: part_height_m
    plasma_color: vec4<f32>,
    wake_color: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: ReentryUniforms;

fn hash3(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

fn vnoise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), s.x);
    let b = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), s.x);
    let c = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), s.x);
    let d = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), s.x);
    return mix(mix(a, b, s.y), mix(c, d, s.y), s.z);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let heat_flux_q = u.params.x;
    let shield_occlusion = u.params.y;
    if heat_flux_q < 5000.0 || shield_occlusion > 0.5 {
        discard;
    }

    let t = u.params.z;
    let eff_area = max(u.params.w, 0.25);
    let part_w = max(u.flow_and_size.z, 0.25);
    let area_ratio = clamp(eff_area / part_w, 0.65, 2.5);

    // Log-compressed intensity so both 1e4 and 1e6 W/m^2 read cleanly
    let intensity = smoothstep(5000.0, 500000.0, heat_flux_q) * (1.0 - shield_occlusion);

    // Couple shock-cone width directly to physical eff_area_m2
    let x = ((in.uv.x - 0.5) * 2.0) / sqrt(area_ratio);
    let y = in.uv.y;

    let bow = exp(-abs(y - 0.14 - 0.11 * x * x) * 16.0);
    let bow_halo = exp(-abs(y - 0.14 - 0.11 * x * x) * 5.0);

    let flow_p = vec3<f32>(x * 3.0, y * 4.5, 0.0) - vec3<f32>(0.0, t * 8.0, t * 2.1);
    let n = 0.55 + 0.45 * vnoise(flow_p);
    let n_fine = vnoise(flow_p * 2.3 + vec3<f32>(7.1, 3.3, 1.7));
    let streak = 0.70 + 0.30 * sin(x * 14.0 + y * 12.0 - t * 26.0);
    let envelope = exp(-x * x * 1.65)
        * (1.0 - smoothstep(0.22, 1.0, y))
        * smoothstep(0.0, 0.07, y);

    // Sparse glowing embers riding the wake, stretched mostly along the flow.
    let sp_q = vec2<f32>(x * 20.0, y * 28.0 + t * 14.0);
    let sp_i = floor(sp_q);
    let sp_f = fract(sp_q) - vec2<f32>(0.5, 0.5);
    let sp_h = hash3(vec3<f32>(sp_i, 3.0));
    let sp_j = vec2<f32>(
        hash3(vec3<f32>(sp_i + vec2<f32>(5.3, 1.1), 8.0)),
        hash3(vec3<f32>(sp_i + vec2<f32>(2.7, 9.4), 4.0)),
    ) - vec2<f32>(0.5, 0.5);
    let sp_d = length((sp_f - sp_j * 0.5) * vec2<f32>(1.0, 0.30));
    let spark = (1.0 - smoothstep(0.02, 0.16, sp_d))
        * step(0.86, sp_h)
        * smoothstep(0.10, 0.30, y)
        * (1.0 - smoothstep(0.80, 1.0, y))
        * (0.55 + 0.45 * streak);

    let bow_hot = clamp(bow * 1.2 * intensity, 0.0, 1.0);
    let energy = (bow * 1.5 + bow_halo * 0.35 + envelope * streak * n * (0.85 + 0.25 * n_fine)) * intensity;
    var col = mix(
        u.wake_color.rgb,
        u.plasma_color.rgb,
        clamp(bow_hot + envelope * n * 0.25, 0.0, 1.0),
    );
    col = mix(
        col,
        vec3<f32>(1.0, 0.97, 0.92) * 1.3,
        smoothstep(0.55, 1.0, bow_hot) * 0.5,
    );

    let rgb = col * (energy * 2.5) + vec3<f32>(1.0, 0.80, 0.42) * spark * intensity * 1.6;
    let alpha = clamp(energy * 0.95 + spark * intensity * 0.45, 0.0, 0.95);
    return vec4<f32>(rgb, alpha);
}
