import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct PlanetAtmosphereUniforms {
    planet_params: vec4<f32>,
    atmo_params: vec4<f32>,
    surface_color: vec4<f32>,
    atmo_color: vec4<f32>,
    sun_and_detail: vec4<f32>,
    rayleigh_beta_h: vec4<f32>,
    mie_params: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: PlanetAtmosphereUniforms;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var transmittance_lut: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var transmittance_sampler: sampler;

fn lookup_transmittance(r: f32, mu: f32, radius: f32, r_top: f32) -> vec3<f32> {
    let span = max(r_top - radius, 1.0);
    let u_r = sqrt(clamp((r - radius) / span, 0.0, 1.0));
    let s = select(-1.0, 1.0, mu >= 0.0);
    let v_mu = 0.5 + 0.5 * s * sqrt(abs(clamp(mu, -1.0, 1.0)));
    return textureSampleLevel(transmittance_lut, transmittance_sampler, vec2<f32>(u_r, v_mu), 0.0).rgb;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position.xy;
    let u_rel = u.planet_params.xy;
    let h_origin = u.planet_params.z;
    let radius = u.planet_params.w;

    let r_cam = length(u_rel);
    let num = h_origin * (r_cam + radius) + 2.0 * dot(u_rel, p) + dot(p, p);
    let denom = max(length(u_rel + p) + radius, 1.0);
    let alt = num / denom;

    let scale_h = u.atmo_params.x;
    let max_atmo = u.atmo_params.y;
    let r_top = radius + max_atmo;

    let world_rel = u_rel + p;
    let radial_dir = normalize(world_rel + vec2<f32>(0.0, 0.0001));
    let sun_dir = normalize(u.sun_and_detail.xy + vec2<f32>(0.0001, 0.0));
    let sun_intensity = max(u.sun_and_detail.w, 0.0);
    let ndotl = dot(radial_dir, sun_dir);
    let day = smoothstep(-0.18, 0.34, ndotl);
    let twilight = exp(-abs(ndotl) * 10.0);
    let theta = atan2(world_rel.y, world_rel.x);

    if alt <= 0.0 {
        let depth = clamp(-alt / max(radius * 0.12, 4500.0), 0.0, 1.0);
        var surf = u.surface_color.rgb;

        if max_atmo > 1.0 {
            let cont = sin(theta * 5.0 + 0.7) * 0.5 + sin(theta * 13.0 - 1.2) * 0.35;
            let land_mask = smoothstep(0.10, 0.38, cont) * (1.0 - smoothstep(1500.0, 16000.0, -alt));
            let ocean_col = u.surface_color.rgb * vec3<f32>(0.85, 1.05, 1.35);
            let land_col = vec3<f32>(0.16, 0.27, 0.22);
            surf = mix(ocean_col, land_col, land_mask);
            let pad_zone = 1.0 - smoothstep(0.0, 0.00018, abs(theta - 1.5707963));
            let pad_depth = 1.0 - smoothstep(0.0, 22.0, -alt);
            surf = mix(surf, vec3<f32>(0.38, 0.42, 0.48), pad_zone * pad_depth * 0.75);
        } else {
            let crater_a = sin(theta * 24.0 + 1.1) * cos(alt * 0.00025);
            let crater_b = sin(theta * 61.0 - 0.5) * 0.5;
            let regolith = clamp(0.85 + 0.18 * (crater_a + crater_b), 0.58, 1.22);
            surf *= regolith;
        }

        var sun_trans = vec3<f32>(1.0);
        if max_atmo > 1.0 {
            sun_trans = lookup_transmittance(radius + 2.0, ndotl, radius, r_top);
        }
        let lit_surf = mix(surf * 0.08, surf * (1.22 * sun_trans + vec3<f32>(0.08)), day);
        let core_col = mix(lit_surf, u.surface_color.rgb * 0.09, depth);

        if max_atmo <= 1.0 {
            let rim = exp(max(alt, -1800.0) * 0.0025) * u.atmo_color.rgb * (0.06 + 0.35 * day);
            return vec4<f32>(core_col + rim, 1.0);
        }

        let twilight_tint = vec3<f32>(1.0, 0.48, 0.22) * twilight * 0.35;
        let horizon_glow = exp(max(alt, -180.0) * 0.03)
            * (u.atmo_color.rgb * (0.10 + 0.48 * day) * sun_trans + twilight_tint);
        return vec4<f32>(core_col + horizon_glow, 1.0);
    }

    if max_atmo <= 1.0 {
        let limb = exp(-alt * 0.003) * (0.08 + 0.30 * day) * step(alt, 2500.0);
        return vec4<f32>(u.atmo_color.rgb * limb, limb);
    }

    if alt >= max_atmo * 1.45 {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    // Bruneton LUT-accelerated single-scattering along the orthographic viewing chord through the limb
    let b = radius + alt;
    let z_top = sqrt(max(r_top * r_top - b * b, 0.0));
    let steps = 16u;
    let ds = (2.0 * z_top) / f32(steps);

    let ray_dir = vec3<f32>(0.0, 0.0, -1.0);
    let sun_3d = vec3<f32>(sun_dir.x, sun_dir.y, 0.0);
    let mu_view_sun = dot(ray_dir, sun_3d); // 0.0 in 2D orthographic plane

    let beta_r = u.rayleigh_beta_h.rgb;
    let h_r = max(u.rayleigh_beta_h.w, 1.0);
    let beta_m = vec3<f32>(u.mie_params.x);
    let g = u.mie_params.y;
    let h_m = max(u.mie_params.z, 1.0);

    let phase_r = 3.0 / (16.0 * 3.14159265) * (1.0 + mu_view_sun * mu_view_sun);
    let phase_m = 3.0 / (8.0 * 3.14159265)
        * ((1.0 - g * g) * (1.0 + mu_view_sun * mu_view_sun))
        / ((2.0 + g * g) * pow(max(1.0 + g * g - 2.0 * g * mu_view_sun, 0.05), 1.5));

    var inscatter = vec3<f32>(0.0);
    var view_trans = vec3<f32>(1.0);

    if ds > 1.0 {
        for (var i = 0u; i < steps; i = i + 1u) {
            let z = z_top - (f32(i) + 0.5) * ds;
            let p3 = vec3<f32>(world_rel.x, world_rel.y, z);
            let r_sample = length(p3);
            let h = max(r_sample - radius, 0.0);

            let rho_r = exp(-h / h_r);
            let rho_m = exp(-h / h_m);
            let ext = beta_r * rho_r + beta_m * rho_m * 1.1;
            let step_trans = exp(-ext * ds);

            let mu_sun = dot(p3 / max(r_sample, 1.0), sun_3d);
            let sun_t = lookup_transmittance(r_sample, mu_sun, radius, r_top);

            let s = (beta_r * rho_r * phase_r + beta_m * rho_m * phase_m) * sun_t;
            // Energy-conserving scattering integral over step ds
            let s_int = s * (vec3<f32>(1.0) - step_trans) / max(ext, vec3<f32>(1.0e-8));
            inscatter += view_trans * s_int * sun_intensity;
            view_trans *= step_trans;
        }
    }

    // Subtle twilight/horizon glow near ground + subtle night-side airglow floor
    let density = exp(-alt / max(scale_h, 1.0));
    let outer_fade = 1.0 - smoothstep(max_atmo * 0.65, max_atmo * 1.35, alt);
    let horizon_edge = exp(-alt / 650.0) * 0.45;
    let sunset_col = vec3<f32>(1.0, 0.45, 0.18);
    let airglow = mix(u.atmo_color.rgb, sunset_col, twilight * 0.6)
        * (density * outer_fade + horizon_edge)
        * (0.04 + 0.25 * day);

    let atmo_rgb = inscatter * 0.72 + airglow;
    let optical_alpha = clamp(1.0 - dot(view_trans, vec3<f32>(0.3333)), 0.0, 1.0);
    let alpha = clamp(max(optical_alpha * (0.25 + 0.75 * day), (density * outer_fade + horizon_edge) * 0.55), 0.0, 1.0)
        * step(alt, max_atmo * 1.45);
    return vec4<f32>(atmo_rgb, alpha);
}
