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

    let sun_dir = normalize(u.sun_and_detail.xy + vec2<f32>(0.0001, 0.0));
    let sun_intensity = max(u.sun_and_detail.w, 0.0);

    // Pseudo-3D sphere normal: gives a soft curved terminator on the disc and a radial
    // direction outside the limb so the halo shading stays continuous.
    let rr = length(world_rel) / radius;
    let z_disc = sqrt(max(0.0, 1.0 - min(rr * rr, 1.0)));
    let sphere_n = normalize(
        vec3<f32>(world_rel / radius, z_disc) + vec3<f32>(0.0001, 0.0, 0.0),
    );
    let light_dir = normalize(vec3<f32>(sun_dir, 0.38));
    let ndotl = clamp(dot(sphere_n, light_dir), -1.0, 1.0);
    let day = smoothstep(-0.08, 0.30, ndotl);
    let twilight = exp(-abs(ndotl) * 5.5)
        * smoothstep(-0.50, 0.0, ndotl)
        * (1.0 - smoothstep(0.10, 0.42, ndotl));

    // ---------- PLANET SURFACE ----------
    if alt <= 0.0 {
        let q = world_rel / radius;
        var surf = u.surface_color.rgb;
        var ocean_mask = 0.0;
        var land_mask = 0.0;
        var cloud = 0.0;

        if has_atmo {
            let cont = fbm(q * 3.4 + vec2<f32>(2.7, 1.3));
            let land_auto = smoothstep(0.50, 0.58, cont);
            // Fixed launch-site landmass at the north pole so the pad does not sit on open ocean.
            let pole_dist = length(q - vec2<f32>(0.0, 1.0));
            let launch_land = 1.0 - smoothstep(0.015, 0.07, pole_dist);
            let land = max(land_auto, launch_land);
            ocean_mask = 1.0 - land;
            land_mask = land;

            let ocean_deep = vec3<f32>(0.018, 0.070, 0.190);
            let ocean_shallow = vec3<f32>(0.045, 0.250, 0.420);
            var ocean = mix(ocean_deep, ocean_shallow, smoothstep(0.38, 0.52, cont));
            let coast = 1.0 - smoothstep(0.0, 0.045, abs(cont - 0.51));
            ocean = mix(ocean, vec3<f32>(0.15, 0.42, 0.54), coast * 0.55);

            let low_land = vec3<f32>(0.085, 0.230, 0.110);
            let mid_land = vec3<f32>(0.200, 0.290, 0.160);
            let high_land = vec3<f32>(0.400, 0.350, 0.250);
            var land_col = mix(low_land, mid_land, smoothstep(0.52, 0.62, cont));
            land_col = mix(land_col, high_land, smoothstep(0.62, 0.74, cont));
            let ground_detail = fbm(q * 90.0 + vec2<f32>(4.0, 2.0));
            land_col *= 0.80 + 0.40 * ground_detail;
            let snow = smoothstep(0.70, 0.78, cont) * (0.35 + 0.65 * ground_detail);
            land_col = mix(land_col, vec3<f32>(0.82, 0.86, 0.90), clamp(snow, 0.0, 1.0) * 0.55);

            surf = mix(ocean, land_col, land);

            // Slow drifting cloud layer with broken wisps and a faint ground shadow.
            let t = u.atmo_params.z;
            let cloud_q = q * 5.2 + vec2<f32>(11.0 + t * 0.0045, 4.0 + t * 0.0018);
            let cloud_base = fbm(cloud_q);
            let cloud_wisp = value_noise(
                q * 34.0 + vec2<f32>(3.1, 8.7) - vec2<f32>(t * 0.02, 0.0),
            );
            cloud = smoothstep(0.52, 0.74, cloud_base) * (0.55 + 0.45 * cloud_wisp);
            cloud *= 1.0 - launch_land;

            let shadow_n = value_noise(
                (q - sun_dir * 0.045) * 9.0
                    + vec2<f32>(11.0, 4.0)
                    + vec2<f32>(t * 0.008, t * 0.003),
            );
            let cloud_shadow = smoothstep(0.48, 0.72, shadow_n) * (1.0 - launch_land);
            surf *= 1.0 - 0.26 * cloud_shadow;

            // Clouds are white on the day side, warm at the terminator and dim at night.
            let cloud_tint = mix(
                vec3<f32>(1.0, 0.96, 0.94),
                vec3<f32>(1.0, 0.62, 0.38),
                twilight * 0.8,
            );
            let cloud_bright = mix(0.16, 1.0, day) * (0.92 + 0.08 * cloud_wisp);
            let cloud_col = cloud_tint * cloud_bright;
            surf = mix(
                surf,
                cloud_col,
                clamp(cloud * 0.82 * (0.55 + 0.45 * day), 0.0, 1.0),
            );
        } else {
            // Airless regolith: maria, cratered highlands, grain and limb darkening.
            let mare = smoothstep(0.46, 0.60, fbm(q * 2.6 + vec2<f32>(5.0, 1.5)));
            let reg = fbm(q * 5.0 + vec2<f32>(3.0, 7.0));
            let craters = smoothstep(0.62, 0.70, fbm(q * 13.0 + vec2<f32>(1.0, 5.0)));
            var rock = u.surface_color.rgb;
            rock = mix(rock * vec3<f32>(0.80, 0.82, 0.88), rock, reg);
            rock = mix(rock, rock * vec3<f32>(0.58, 0.60, 0.66), mare * 0.75);
            rock *= 1.0 - 0.20 * craters;
            let grain = hash21(floor(q * 420.0)) - 0.5;
            rock += vec3<f32>(grain) * 0.018;
            let limb_dark = 0.78 + 0.22 * sqrt(max(0.0, 1.0 - min(dot(q, q), 1.0)));
            surf = rock * limb_dark;
        }

        let sun_rgb = vec3<f32>(1.0, 0.96, 0.90);
        let warm = vec3<f32>(1.0, 0.55, 0.28);
        let light_col = mix(sun_rgb, warm, twilight * 0.85);
        let exposure = 0.9 + 0.025 * sun_intensity;
        var col = surf * light_col * (0.035 + 1.02 * day) * exposure;

        if has_atmo {
            // Ocean sun glint: mirror highlight from the sphere normal.
            let view_dir = vec3<f32>(0.0, 0.0, 1.0);
            let half_v = normalize(light_dir + view_dir);
            let glint = pow(max(dot(sphere_n, half_v), 0.0), 110.0);
            col += sun_rgb
                * glint
                * ocean_mask
                * (1.0 - cloud * 0.85)
                * day
                * (0.55 + 0.03 * sun_intensity);

            // Night-side city lights clustered on land, faded out when the planet is tiny.
            let night = smoothstep(0.04, 0.34, -ndotl);
            let city_scale = 150.0;
            let cell = floor(q * city_scale);
            let cell_f = fract(q * city_scale) - vec2<f32>(0.5, 0.5);
            let jitter = vec2<f32>(
                hash21(cell + vec2<f32>(3.1, 7.7)),
                hash21(cell + vec2<f32>(9.2, 1.3)),
            ) - vec2<f32>(0.5, 0.5);
            let dot_d = length(cell_f - jitter * 0.45);
            let lamp = (1.0 - smoothstep(0.03, 0.20, dot_d)) * step(0.70, hash21(cell));
            let cluster = smoothstep(
                0.42,
                0.70,
                value_noise(q * 16.0 + vec2<f32>(2.0, 6.0)),
            );
            let close_up = smoothstep(0.05, 0.55, radius / view_half);
            let city = lamp
                * cluster
                * land_mask
                * (1.0 - cloud * 0.8)
                * night
                * close_up;
            col += vec3<f32>(1.0, 0.70, 0.36) * city * 0.75;

            // Soft aerial haze hugging the limb of the planet.
            let limb = exp(alt / max(scale_h * 0.45, 1.0));
            let limb_col = mix(
                u.atmo_color.rgb,
                vec3<f32>(1.0, 0.68, 0.42),
                twilight * 0.85,
            );
            col += limb_col * limb * (0.12 + 0.55 * day) * 0.55;
        }
        return vec4<f32>(col, 1.0);
    }

    // ---------- AIRLESS BODY RIM ----------
    if !has_atmo {
        let glow = exp(-alt / max(radius * 0.004, 800.0));
        let sun_side = smoothstep(-0.25, 0.45, ndotl);
        let a = glow * (0.025 + 0.22 * sun_side);
        let tint = mix(u.atmo_color.rgb, vec3<f32>(0.86, 0.90, 1.0), sun_side);
        return vec4<f32>(tint * a, a);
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
    let sky_zenith = vec3<f32>(0.22, 0.46, 0.98);
    let gradient = mix(0.15, 1.0, zenith_t * near_ground);
    let sky_base = mix(sky_horizon, sky_zenith, gradient) * u.atmo_color.rgb;

    let sun_tint = vec3<f32>(1.0, 0.96, 0.90);
    let warm_tint = vec3<f32>(1.15, 0.55, 0.26);
    let light_tint = mix(sun_tint, warm_tint, twilight * 0.75);
    let sun_side = smoothstep(-0.20, 0.45, ndotl);
    let brightness = (0.05 + 0.95 * day)
        * (0.35 + 0.16 * sun_intensity)
        * (0.60 + 0.55 * sun_side);
    let sky_rgb = sky_base * light_tint * brightness;

    let horizon_boost = exp(-alt / (scale_h * 0.22)) * 0.55;
    let haze_rgb = mix(u.atmo_color.rgb, vec3<f32>(1.0, 0.82, 0.66), twilight * 0.7)
        * horizon_boost
        * brightness
        * 0.9;

    // Forward-scattered limb halo: blue on the lit side, warm toward the terminator.
    let halo_band = exp(-alt / max(scale_h * 0.8, 1.0));
    let halo_col = mix(
        vec3<f32>(1.0, 0.58, 0.32),
        vec3<f32>(0.36, 0.62, 1.0),
        sun_side,
    );
    let halo_energy = halo_band
        * (0.10 + 0.55 * sun_side)
        * (0.35 + 0.16 * sun_intensity)
        * top_fade;

    // Optical thickness: opaque near the ground, fading into transparent thin air toward space.
    let optical = clamp(pow(rho, 0.65) * 1.55, 0.0, 1.0);
    let alpha = clamp(
        optical * (0.08 + 0.92 * day) * top_fade
            + twilight * optical * 0.35
            + halo_band * sun_side * 0.06 * top_fade,
        0.0,
        1.0,
    );

    let rgb = sky_rgb + haze_rgb + u.atmo_color.rgb * twilight * optical * 0.5 + halo_col * halo_energy * 0.55;
    return vec4<f32>(rgb, alpha);
}
