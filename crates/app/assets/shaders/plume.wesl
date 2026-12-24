import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct PlumeUniforms {
    params: vec4<f32>,
    core_color: vec4<f32>,
    outer_color: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: PlumeUniforms;

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    return fract(dot(q, q + 45.32));
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let throttle = clamp(u.params.x, 0.0, 1.0);
    if throttle <= 0.005 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let uv = in.uv;
    let y = uv.y;
    let x = (uv.x - 0.5) * 2.0;

    let t = u.params.y;
    let pressure = clamp(u.params.z, 0.0, 1.0);
    let seed = u.params.w * 7.13;

    // Three-octave turbulence convecting down the exhaust column.
    let n1 = value_noise(vec2<f32>(x * 3.2 + seed, y * 6.5 - t * 21.0));
    let n2 = value_noise(vec2<f32>(x * 6.8 + 3.1 - seed, y * 13.5 - t * 35.0));
    let n3 = value_noise(vec2<f32>(x * 14.0 - seed * 1.7, y * 27.0 - t * 58.0));
    let turb_amp = (0.26 + 0.18 * (1.0 - pressure)) * (0.22 + y);
    let turb = (n1 * 0.55 + n2 * 0.30 + n3 * 0.15 - 0.5) * turb_amp;

    // Vacuum plumes flare out into a wide bell; sea-level plumes stay tight and bright.
    let vac_flare = mix(1.85, 0.85, pressure);
    let half_w = mix(0.40, 0.90 * vac_flare, pow(y, 0.72)) * (0.55 + 0.45 * throttle);
    let radial = abs(x + turb) / max(half_w, 0.05);

    // Standing shock diamonds (Mach diamonds) march down the plume over time.
    let shock_amp = mix(0.10, 0.85, pressure);
    let shock_wave = cos((y * 10.0 - t * 7.0) * 3.14159);
    let shock = pow(max(0.0, shock_wave), 7.0) * exp(-y * 2.4) * shock_amp;
    let diamonds = pow(max(0.0, shock_wave), 18.0)
        * exp(-y * 3.2)
        * (0.30 + 0.70 * pressure)
        * smoothstep(0.0, 0.10, y);

    let axial_fade = (1.0 - smoothstep(0.15, 1.0, y)) * smoothstep(0.0, 0.035, y);
    let radial_fade = exp(-radial * radial * mix(1.7, 2.9, pressure));
    let core = exp(-radial * radial * mix(6.0, 9.5, pressure));
    let energy = axial_fade * radial_fade * (0.70 + shock + diamonds * 0.9) * throttle;

    let vac_tint = vec3<f32>(0.66, 0.74, 1.0);
    let outer_col = mix(vac_tint * u.outer_color.rgb, u.outer_color.rgb, pressure);
    let hot = mix(
        outer_col,
        u.core_color.rgb,
        clamp(radial_fade * 0.72 + shock * 0.45 + core * 0.95, 0.0, 1.0),
    );
    // Faint blue-violet fringe around the over-expanded vacuum plume.
    let fringe = smoothstep(0.85, 1.35, radial)
        * (1.0 - smoothstep(1.35, 1.95, radial))
        * (1.0 - pressure)
        * 0.35;
    let col = hot + vec3<f32>(0.30, 0.40, 1.0) * fringe;

    let hdr_col = col
        * energy
        * mix(2.2, 3.4, pressure)
        * (1.0 + core * 1.4 + diamonds * 0.8);
    let alpha = clamp(energy * 1.4 + diamonds * 0.35 * throttle, 0.0, 1.0);
    return vec4<f32>(hdr_col, alpha);
}
