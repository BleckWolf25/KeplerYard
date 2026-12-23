import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct PlanetAtmosphereUniforms {
    planet_params: vec4<f32>,  // xy: camera - body (render m), z: camera altitude, w: body radius
    atmo_params: vec4<f32>,    // x: scale height, y: max atmosphere altitude, z: time, w: view half-height (m)
    surface_color: vec4<f32>,
    atmo_color: vec4<f32>,
    sun_and_detail: vec4<f32>, // xy: sun direction from body, z: body id, w: sun intensity
    rayleigh_beta_h: vec4<f32>,
    mie_params: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: PlanetAtmosphereUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var transmittance_lut: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var transmittance_sampler: sampler;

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

fn fbm(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i: i32 = 0; i < 4; i = i + 1) {
        sum += value_noise(q) * amp;
        q = q * 2.03 + vec2<f32>(17.1, 9.2);
        amp *= 0.5;
    }
    return sum;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position.xy;
    let u_rel = u.planet_params.xy;
    let h_origin = u.planet_params.z;
    let radius = max(u.planet_params.w, 1.0);
    let world_rel = u_rel + p;
    let r_cam = length(u_rel);
    // Exact difference-of-squares altitude: avoids losing metres to f32 cancellation at planet scale.
    let num = h_origin * (r_cam + radius) + 2.0 * dot(u_rel, p) + dot(p, p);
    let denom = max(length(world_rel) + radius, 1.0);
    let alt = num / denom;

    let scale_h = max(u.atmo_params.x, 1.0);
    let max_atmo = max(u.atmo_params.y, 0.0);
    let view_half = max(u.atmo_params.w, 1.0);
    let has_atmo = max_atmo > 1.0;

    let radial_dir = normalize(world_rel + vec2<f32>(0.0001, 0.0));
    let sun_dir = normalize(u.sun_and_detail.xy + vec2<f32>(0.0001, 0.0));
    let sun_intensity = max(u.sun_and_detail.w, 0.0);
    let ndotl = dot(radial_dir, sun_dir);
    let day = smoothstep(-0.10, 0.28, ndotl);
    let twilight = exp(-abs(ndotl) * 5.0)
        * smoothstep(-0.45, 0.02, ndotl)
        * (1.0 - smoothstep(0.12, 0.45, ndotl));

    // ---------- PLANET SURFACE ----------
    if alt <= 0.0 {
        let q = world_rel / radius;
        var surf = u.surface_color.rgb;
        if has_atmo {
            let cont = fbm(q * 3.4 + vec2<f32>(2.7, 1.3));
            let land_auto = smoothstep(0.50, 0.58, cont);
            // Fixed launch-site landmass at the north pole so the pad does not sit on open ocean.
            let pole_dist = length(q - vec2<f32>(0.0, 1.0));
            let launch_land = 1.0 - smoothstep(0.015, 0.07, pole_dist);
            let land = max(land_auto, launch_land);
            let ocean_deep = u.surface_color.rgb * vec3<f32>(0.75, 1.0, 1.45);
            let ocean_shallow = vec3<f32>(0.06, 0.30, 0.48);
            let ocean = mix(ocean_deep, ocean_shallow, smoothstep(0.40, 0.52, cont));
            let low_land = vec3<f32>(0.10, 0.30, 0.12);
            let high_land = vec3<f32>(0.38, 0.34, 0.21);
            var land_col = mix(low_land, high_land, smoothstep(0.58, 0.72, cont));
            let ground_detail = fbm(q * 90.0 + vec2<f32>(4.0, 2.0));
            land_col *= 0.82 + 0.36 * ground_detail;
            surf = mix(ocean, land_col, land);
            let cloud = smoothstep(0.56, 0.72, fbm(q * 5.2 + vec2<f32>(11.0, 4.0)));
            surf = mix(surf, vec3<f32>(0.92, 0.95, 0.98), cloud * 0.45 * (1.0 - launch_land));
        } else {
            let reg = fbm(q * 5.0 + vec2<f32>(3.0, 7.0));
            let craters = smoothstep(0.62, 0.70, fbm(q * 13.0 + vec2<f32>(1.0, 5.0)));
            surf *= 0.78 + 0.22 * reg - 0.16 * craters;
        }

        let sun_rgb = vec3<f32>(1.0, 0.96, 0.90);
        let warm = vec3<f32>(1.0, 0.55, 0.28);
        let light_col = mix(sun_rgb, warm, twilight * 0.85);
        let exposure = 0.9 + 0.025 * sun_intensity;
        var col = surf * light_col * (0.04 + 1.05 * day) * exposure;
        if has_atmo {
            // Soft atmospheric in-scatter tint on the ground near the edge of thick air.
            let limb = exp(-max(-alt, 0.0) / (scale_h * 0.35));
            col += u.atmo_color.rgb * limb * day * 0.20;
        }
        return vec4<f32>(col, 1.0);
    }

    // ---------- AIRLESS BODY RIM ----------
    if !has_atmo {
        let glow = exp(-alt / max(radius * 0.004, 800.0));
        let a = glow * (0.05 + 0.30 * day);
        return vec4<f32>(u.atmo_color.rgb * a, a);
    }

    // ---------- ATMOSPHERE / SKY ----------
    if alt >= max_atmo * 1.45 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let rho = exp(-alt / scale_h);
    let top_fade = 1.0 - smoothstep(max_atmo * 0.55, max_atmo * 1.45, alt);

    // Screen-up gradient so the sky darkens toward the zenith when the camera is near the ground.
    let cam_up = normalize(u_rel + vec2<f32>(0.0001, 0.0));
    let p_up = dot(p, cam_up);
    let zenith_t = clamp(p_up / (view_half * 2.0) + 0.5, 0.0, 1.0);
    let near_ground = clamp(rho * rho, 0.0, 1.0);

    let sky_horizon = vec3<f32>(0.92, 0.98, 1.0);
    let sky_zenith = vec3<f32>(0.28, 0.52, 1.0);
    let gradient = mix(0.18, 1.0, zenith_t * near_ground);
    let sky_base = mix(sky_horizon, sky_zenith, gradient) * u.atmo_color.rgb;

    let sun_tint = vec3<f32>(1.0, 0.96, 0.90);
    let warm_tint = vec3<f32>(1.15, 0.55, 0.26);
    let light_tint = mix(sun_tint, warm_tint, twilight * 0.75);
    let brightness = (0.06 + 0.94 * day) * (0.35 + 0.16 * sun_intensity);
    let sky_rgb = sky_base * light_tint * brightness;

    let horizon_boost = exp(-alt / (scale_h * 0.22)) * 0.55;
    let haze_rgb = mix(u.atmo_color.rgb, vec3<f32>(1.0, 0.82, 0.66), twilight * 0.7)
        * horizon_boost
        * brightness
        * 0.9;

    // Optical thickness: opaque near the ground, fading into transparent thin air toward space.
    let optical = clamp(pow(rho, 0.65) * 1.55, 0.0, 1.0);
    let alpha = clamp(optical * (0.08 + 0.92 * day) * top_fade + twilight * optical * 0.35, 0.0, 1.0);

    let rgb = sky_rgb + haze_rgb + u.atmo_color.rgb * twilight * optical * 0.5;
    return vec4<f32>(rgb, alpha);
}
