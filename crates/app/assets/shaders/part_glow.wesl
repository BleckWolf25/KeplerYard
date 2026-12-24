import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

struct PartMaterialUniforms {
    base_color: vec4<f32>,
    accent_color: vec4<f32>,
    flags: vec4<f32>,
    thermal: vec4<f32>,
    pbr_params: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient_sh: array<vec4<f32>, 9>,
    orient: vec4<f32>, // xy: cos/sin of the part's world rotation
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> u: PartMaterialUniforms;

fn hash12(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    let d = dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * d);
}

// Full 9-band SH9 spherical-harmonic irradiance evaluation (L0 + L1 + L2)
fn sh_eval(sh: array<vec4<f32>, 9>, n: vec3<f32>) -> vec3<f32> {
    let res = sh[0].rgb
        + sh[1].rgb * n.y
        + sh[2].rgb * n.z
        + sh[3].rgb * n.x
        + sh[4].rgb * (n.x * n.y)
        + sh[5].rgb * (n.y * n.z)
        + sh[6].rgb * (3.0 * n.z * n.z - 1.0)
        + sh[7].rgb * (n.x * n.z)
        + sh[8].rgb * (n.x * n.x - n.y * n.y);
    return max(res, vec3<f32>(0.0));
}

fn ggx_specular(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32) -> f32 {
    let h = normalize(v + l);
    let a = rough * rough;
    let a2 = a * a;
    let noh = max(dot(n, h), 0.0);
    let nov = max(dot(n, v), 0.001);
    let nol = max(dot(n, l), 0.001);
    let denom = noh * noh * (a2 - 1.0) + 1.0;
    let d = a2 / max(3.14159265 * denom * denom, 1.0e-5);
    let k = a * 0.5;
    let g = (nov / (nov * (1.0 - k) + k)) * (nol / (nol * (1.0 - k) + k));
    return d * g / (4.0 * nov * nol + 1.0e-4);
}

fn temp_emissive(temp_k: f32) -> vec3<f32> {
    if temp_k < 500.0 {
        return vec3<f32>(0.0);
    }
    let t = clamp((temp_k - 500.0) / 1500.0, 0.0, 1.0);
    return mix(vec3<f32>(0.6, 0.1, 0.0), vec3<f32>(3.0, 2.4, 1.4), t) * t;
}

fn debug_ramp(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.0);
    let c0 = vec3<f32>(0.10, 0.35, 0.95);
    let c1 = vec3<f32>(0.15, 0.85, 0.55);
    let c2 = vec3<f32>(1.00, 0.78, 0.12);
    let c3 = vec3<f32>(1.25, 0.22, 0.12);
    if x < 0.33 {
        return mix(c0, c1, x / 0.33);
    } else if x < 0.66 {
        return mix(c1, c2, (x - 0.33) / 0.33);
    }
    return mix(c2, c3, (x - 0.66) / 0.34);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let style = i32(round(u.thermal.z));

    // FX / starfield / moon-ghost / pad flat emissive pass (style >= 90)
    if style >= 90 {
        let rim_fx = 0.85 + 0.15 * (1.0 - abs(uv.x - 0.5) * 2.0);
        return vec4<f32>(u.base_color.rgb * rim_fx * max(u.flags.x * 0.65, 1.0), u.base_color.a);
    }

    // Deployed parachute canopy gores (style 13)
    if style == 13 {
        let gore = step(0.5, fract(uv.x * 6.0));
        let col = mix(u.base_color.rgb, u.accent_color.rgb, gore * 0.82);
        let rib = smoothstep(0.08, 0.01, abs(fract(uv.x * 6.0) - 0.5));
        let seam = smoothstep(0.04, 0.0, abs(uv.y - 0.88));
        let shaded = col * (0.76 + 0.28 * uv.y) * (1.0 - 0.25 * rib - 0.25 * seam);
        return vec4<f32>(shaded, u.base_color.a);
    }

    // Debug visualization modes (F3): 1 = Temperature ramp, 2 = Effective drag area
    let debug_mode = i32(round(u.pbr_params.w));
    if debug_mode == 1 {
        let temp_t = clamp((u.sun_color.w - 293.15) / 1400.0, 0.0, 1.0);
        let col = debug_ramp(temp_t);
        let edge_shade = 0.72 + 0.28 * (1.0 - abs(uv.x - 0.5) * 1.4);
        return vec4<f32>(col * edge_shade, u.base_color.a);
    }
    if debug_mode == 2 {
        let area_t = clamp(u.pbr_params.z / 8.0, 0.0, 1.0);
        let col = debug_ramp(area_t);
        let band = 0.85 + 0.15 * step(0.5, fract(uv.y * 8.0));
        return vec4<f32>(col * band, u.base_color.a);
    }

    // 3D cylindrical surface normal & PBR inputs, rotated into world space so lighting
    // follows the rocket when it turns instead of staying fixed to the screen axes.
    let nx = clamp((uv.x - 0.5) * 2.0, -0.99, 0.99);
    let nz = sqrt(max(0.02, 1.0 - nx * nx));
    let local_normal = normalize(vec3<f32>(nx, 0.10, nz));
    let oc = u.orient.x;
    let os = u.orient.y;
    let normal = normalize(vec3<f32>(
        local_normal.x * oc - local_normal.y * os,
        local_normal.x * os + local_normal.y * oc,
        local_normal.z,
    ));
    let view_dir = vec3<f32>(0.0, 0.0, 1.0);
    let light_dir = normalize(u.sun_dir.xyz + vec3<f32>(0.0, 0.0, 0.001));
    let nol = max(dot(normal, light_dir), 0.0);
    let sun_lit = u.sun_color.rgb * max(u.sun_dir.w, 0.0) * nol;
    let amb = sh_eval(u.ambient_sh, normal);
    let cyl_diff = 0.42 + 0.68 * nol + 0.12 * max(nx, 0.0);

    let ablator_frac = clamp(u.thermal.y, 0.0, 1.0);
    let metal = clamp(u.pbr_params.x, 0.0, 1.0);
    let rough = clamp(u.pbr_params.y + (1.0 - ablator_frac) * 0.35, 0.08, 1.0);
    let edge_ao = smoothstep(1.0, 0.72, abs(nx));
    let micro = (hash12(floor(uv * vec2<f32>(28.0, 48.0))) - 0.5) * 0.035;

    // Hull-locked panel seams: thin circumferential rings and longitudinal sheet joints,
    // with a slight per-panel tone shift so the skin reads as riveted plates.
    let ring_d = abs(fract(uv.y * 5.0 + 0.5) - 0.5);
    let seam_ring = 1.0 - smoothstep(0.012, 0.030, ring_d);
    let joint_d = abs(fract(abs(nx) * 2.0 + 0.5) - 0.5);
    let seam_joint = 1.0 - smoothstep(0.015, 0.035, joint_d);
    let seam = clamp(seam_ring + seam_joint, 0.0, 1.0);
    let panel_tone = 0.96
        + 0.08 * hash12(vec2<f32>(floor(uv.y * 5.0), floor((nx * 0.5 + 0.5) * 4.0)));
    var albedo = (u.base_color.rgb + micro)
        * (0.82 + 0.18 * edge_ao)
        * panel_tone
        * mix(1.0, 0.72, seam);
    // Brushed-metal streaks running along the cylinder axis.
    albedo *= 1.0 + (hash12(vec2<f32>(floor(nx * 30.0), 7.1)) - 0.5) * 0.10 * metal;
    var emissive = vec3<f32>(0.0);

    // Part-specific aerospace detail (modulates PBR albedo and emissive elements)
    if style == 0 {
        let cap_mask = step(uv.y, 0.055) + step(0.945, uv.y);
        albedo = mix(albedo, albedo * 0.52, clamp(cap_mask, 0.0, 1.0));

        let ring = smoothstep(0.028, 0.0, abs(fract(uv.y * 4.0) - 0.5));
        let stringer = sin(nx * 26.0) * 0.022;
        albedo = albedo * (1.0 - ring * 0.28) + stringer;

        let band = step(0.84, uv.y) * step(uv.y, 0.91);
        albedo = mix(albedo, u.accent_color.rgb, band * 0.85);

        let gauge = smoothstep(0.065, 0.025, abs(uv.x - 0.5)) * step(0.10, uv.y) * step(uv.y, 0.82);
        let fuel_ok = step(uv.y, clamp(0.10 + u.flags.z * 0.72, 0.10, 0.82));
        albedo = mix(albedo, vec3<f32>(0.10, 0.12, 0.16), gauge * 0.88);
        emissive += u.accent_color.rgb * max(u.flags.x * 0.45, 0.8) * gauge * fuel_ok * 0.75;
    } else if style == 1 {
        let top_cap = step(0.86, uv.y);
        let bot_skirt = step(uv.y, 0.12);
        albedo = mix(albedo, vec3<f32>(0.14, 0.16, 0.20), clamp(top_cap + bot_skirt, 0.0, 1.0));

        let seam_v = smoothstep(0.025, 0.0, abs(fract(uv.x * 4.0) - 0.5)) * 0.22;
        let seam_h = smoothstep(0.025, 0.0, abs(uv.y - 0.34)) * 0.28;
        albedo *= (1.0 - seam_v - seam_h);

        let stripe = step(0.13, uv.y) * step(uv.y, 0.20);
        albedo = mix(albedo, u.accent_color.rgb, stripe * 0.82);

        let win_p = (uv - vec2<f32>(0.5, 0.58)) * vec2<f32>(1.0, 1.35);
        let win_d = length(win_p);
        let frame = smoothstep(0.22, 0.19, win_d);
        let glass = smoothstep(0.16, 0.14, win_d);
        let glint = smoothstep(0.09, 0.02, length(win_p - vec2<f32>(-0.05, 0.04)));
        let glass_col = vec3<f32>(0.06, 0.18, 0.28);
        albedo = mix(albedo, vec3<f32>(0.42, 0.46, 0.52), frame);
        albedo = mix(albedo, glass_col, glass);
        emissive += u.accent_color.rgb * (0.35 + 0.7 * glint) * glass;
    } else if style == 2 {
        let rail = step(uv.y, 0.20) + step(0.80, uv.y);
        let foil = vec3<f32>(0.86, 0.64, 0.16) * (1.0 + micro * 3.0);
        albedo = mix(foil, vec3<f32>(0.18, 0.20, 0.25), clamp(rail, 0.0, 1.0));
        let led = smoothstep(0.08, 0.03, length((uv - vec2<f32>(0.5, 0.5)) * vec2<f32>(1.4, 1.0)));
        emissive += u.accent_color.rgb * led * 2.2;
    } else if style == 3 {
        let upper = step(0.66, uv.y);
        let hoops = 0.85 + 0.15 * sin(uv.y * 62.0);
        let soot = smoothstep(0.0, 0.14, uv.y);
        let bell_col = albedo * hoops * mix(0.45, 1.0, soot);
        let pump_col = vec3<f32>(0.14, 0.16, 0.20);
        albedo = mix(bell_col, pump_col, upper);

        let pipe = smoothstep(0.045, 0.015, abs(uv.x - 0.28)) * step(0.58, uv.y);
        albedo = mix(albedo, vec3<f32>(0.55, 0.58, 0.64), pipe * 0.75);

        let eng_glow = clamp(u.thermal.w, 0.0, 1.0);
        let throat_mask = (1.0 - smoothstep(0.0, 0.58, uv.y)) * (1.0 - abs(nx) * 0.55);
        emissive += vec3<f32>(1.0, 0.44, 0.10) * eng_glow * throat_mask * 2.3;
    } else if style == 4 {
        let is_noz = step(uv.y, 0.12);
        let is_nose = step(0.86, uv.y);
        let seg = smoothstep(0.025, 0.0, abs(fract(uv.y * 6.0) - 0.5));
        albedo *= (1.0 - seg * 0.35);

        let roll_band = step(0.74, uv.y) * step(uv.y, 0.81) + step(0.16, uv.y) * step(uv.y, 0.21);
        let checker = step(0.5, fract(uv.x * 4.0));
        let band_col = mix(u.accent_color.rgb, vec3<f32>(0.95, 0.95, 0.96), checker * 0.25);
        albedo = mix(albedo, band_col, clamp(roll_band, 0.0, 1.0) * 0.9);
        albedo = mix(albedo, vec3<f32>(0.76, 0.78, 0.82), is_nose * 0.7);
        albedo = mix(albedo, vec3<f32>(0.18, 0.19, 0.22), is_noz);
        emissive += vec3<f32>(1.0, 0.50, 0.14) * clamp(u.thermal.w, 0.0, 1.0) * is_noz * 2.0;
    } else if style == 5 {
        let truss = smoothstep(0.18, 0.05, abs(fract(uv.x * 5.0 + uv.y * 2.0) - 0.5));
        let truss_b = smoothstep(0.18, 0.05, abs(fract(uv.x * 5.0 - uv.y * 2.0) - 0.5));
        let frame = step(uv.y, 0.18) + step(0.82, uv.y);
        albedo = mix(albedo * 0.48, albedo * 1.1, clamp(truss + truss_b + frame, 0.0, 1.0));
        let chev = step(0.5, fract(uv.x * 8.0 + uv.y * 2.0)) * step(0.36, uv.y) * step(uv.y, 0.64);
        albedo = mix(albedo, u.accent_color.rgb, chev * 0.88);
    } else if style == 6 {
        let bolt = step(0.38, uv.y) * step(uv.y, 0.62);
        albedo = mix(albedo, u.accent_color.rgb, bolt * 0.85);
    } else if style == 7 {
        let tile = smoothstep(0.04, 0.0, abs(fract(uv.x * 6.0) - 0.5)) * 0.25;
        let char_col = mix(vec3<f32>(0.08, 0.07, 0.07), u.base_color.rgb, ablator_frac);
        albedo = char_col * (1.0 - tile);
        let rim_s = step(0.78, uv.y);
        albedo = mix(albedo, u.accent_color.rgb * 0.65, rim_s * 0.5);
    } else if style == 8 {
        let leading = step(0.84, uv.y);
        let spar = smoothstep(0.03, 0.0, abs(uv.x - 0.5)) * 0.22;
        albedo = mix(albedo, vec3<f32>(0.14, 0.15, 0.18), leading * 0.85) * (1.0 - spar);
        let trim = step(0.10, uv.y) * step(uv.y, 0.18);
        albedo = mix(albedo, u.accent_color.rgb, trim * 0.75);
    } else if style == 9 {
        let tip = step(0.86, uv.y);
        let ring = step(0.10, uv.y) * step(uv.y, 0.18);
        albedo = mix(albedo, vec3<f32>(0.45, 0.48, 0.54), tip * 0.85);
        albedo = mix(albedo, u.accent_color.rgb, ring * 0.9);
    } else if style == 10 {
        let strap = smoothstep(0.08, 0.02, abs(uv.x - 0.5)) + step(uv.y, 0.16);
        albedo = mix(albedo, u.accent_color.rgb, clamp(strap, 0.0, 1.0) * 0.80);
    } else if style == 11 {
        let foot = step(uv.y, 0.16);
        let piston = step(0.16, uv.y) * step(uv.y, 0.46);
        albedo = mix(albedo, vec3<f32>(0.78, 0.82, 0.88), piston * 0.85);
        albedo = mix(albedo, vec3<f32>(0.20, 0.22, 0.26), foot);
    } else if style == 12 {
        let port = smoothstep(0.12, 0.05, length(uv - vec2<f32>(0.5, 0.5)));
        albedo = mix(albedo, vec3<f32>(0.10, 0.12, 0.15), port * 0.9);
        let trim = step(0.78, uv.y);
        albedo = mix(albedo, u.accent_color.rgb, trim * 0.75);
    }

    // Subtle global ablator/soot charring on heated parts
    albedo *= mix(0.45, 1.0, ablator_frac);

    // Cook-Torrance GGX PBR + SH9 ambient
    let f0 = mix(vec3<f32>(0.04), albedo, metal);
    let spec = ggx_specular(normal, view_dir, light_dir, rough) * f0;
    let diff = albedo * (1.0 - metal) / 3.14159265;

    // Fresnel sky reflection: a cool rim sheen that follows the curved hull silhouette.
    let fresnel = pow(1.0 - clamp(dot(normal, view_dir), 0.0, 1.0), 3.0);
    let sky_tone = mix(
        vec3<f32>(0.10, 0.14, 0.22),
        vec3<f32>(0.45, 0.62, 0.85),
        0.5 + 0.5 * normal.y,
    );
    let sky_refl = sky_tone * fresnel * (0.30 + 0.35 * metal) * (0.30 + 0.35 * nol);

    var rgb = (diff + spec) * sun_lit + amb * albedo + albedo * (cyl_diff * 0.06) + emissive
        + sky_refl;

    // VAB Selection Highlight Pulse (u.flags.y)
    let edge_y = abs(uv.y - 0.5) * 2.0;
    let rim = smoothstep(0.84, 0.99, max(abs(nx), edge_y));
    let pulse = 0.75 + 0.25 * sin(u.flags.w * 5.0);
    let highlight = clamp(u.flags.y, 0.0, 1.0);
    rgb += vec3<f32>(1.0, 0.68, 0.26) * rim * highlight * 1.9 * pulse;

    // Flight Reentry Incandescent Heating (u.sun_color.w = temperature_k, u.thermal.x = heat_ratio)
    let heat = clamp(u.thermal.x, 0.0, 1.0);
    let rim_mask = smoothstep(0.55, 0.98, max(abs(nx), edge_y));
    // Slow heat shimmer so glowing parts pulse instead of sitting as flat orange.
    let flicker = 0.90 + 0.10 * sin(u.flags.w * 17.0 + uv.y * 24.0 + u.thermal.z);
    rgb += temp_emissive(u.sun_color.w) * (0.45 + 1.4 * rim_mask) * flicker;
    if heat > 0.01 {
        let hot_low = vec3<f32>(0.95, 0.16, 0.02);
        let hot_mid = vec3<f32>(1.00, 0.54, 0.08);
        let hot_hi = vec3<f32>(1.00, 0.92, 0.65);
        let heat_col = mix(
            mix(hot_low, hot_mid, smoothstep(0.0, 0.55, heat)),
            hot_hi,
            smoothstep(0.55, 1.0, heat),
        );
        rgb += heat_col * heat * (0.35 + 1.6 * rim_mask) * flicker;
    }

    return vec4<f32>(rgb, u.base_color.a);
}
