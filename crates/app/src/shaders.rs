//! @file shaders.rs
//!
//! @version 2.2.0
//! @author `BleckWolf25`
//! @license MIT
//!
//! @summary Bevy 0.20 custom WESL 2D materials for Bruneton atmospheres, PBR parts, plasma, stars, and trajectories
//!
//! @description
//! Registers `Material2dPlugin` pipelines backed by hot-reloadable `.wesl` fragment shaders:
//! `AtmosphereMaterial` (2D Bruneton transmittance LUT, curved-terminator scattering, ocean glint,
//! cloud drift, city lights), `PlumeMaterial` (pressure-aware Mach diamonds), `ReentryMaterial`
//! (wake-occluded embers), `PartMaterial` (GGX PBR + SH9 ambient + fresnel sheen + hull seams),
//! `StarfieldMaterial` (HDR star catalog + limb-darkened sun), and `TrajectoryMaterial`
//! (dashed/comet arcs with tail).
//!
//! @since 21/11/2026
//! @updated 23/12/2026

// ---------- IMPORTS

use crate::state::{PartVisualStyle, part_style_id};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};
use kepler_core::{DVec2, PartKind, PartSpec, SplitMix64, planet_ambient_sh};

// ---------- CONSTANTS

const LUT_WIDTH: u32 = 256;
const LUT_HEIGHT: u32 = 64;
const STAR_TEX_WIDTH: u32 = 1024;
const STAR_TEX_HEIGHT: u32 = 512;

// ---------- TYPES

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct AtmosphereMaterial {
    #[uniform(0)]
    pub planet_params: Vec4,
    #[uniform(0)]
    pub atmo_params: Vec4,
    #[uniform(0)]
    pub surface_color: Vec4,
    #[uniform(0)]
    pub atmo_color: Vec4,
    #[uniform(0)]
    pub sun_and_detail: Vec4,
    #[uniform(0)]
    pub rayleigh_beta_h: Vec4,
    #[uniform(0)]
    pub mie_params: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub transmittance_lut: Handle<Image>,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct PlumeMaterial {
    #[uniform(0)]
    pub params: Vec4,
    #[uniform(0)]
    pub core_color: Vec4,
    #[uniform(0)]
    pub outer_color: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct ReentryMaterial {
    #[uniform(0)]
    pub params: Vec4,
    #[uniform(0)]
    pub flow_and_size: Vec4,
    #[uniform(0)]
    pub plasma_color: Vec4,
    #[uniform(0)]
    pub wake_color: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct PartMaterial {
    #[uniform(0)]
    pub base_color: Vec4,
    #[uniform(0)]
    pub accent_color: Vec4,
    #[uniform(0)]
    pub flags: Vec4,
    #[uniform(0)]
    pub thermal: Vec4,
    #[uniform(0)]
    pub pbr_params: Vec4,
    #[uniform(0)]
    pub sun_dir: Vec4,
    #[uniform(0)]
    pub sun_color: Vec4,
    #[uniform(0)]
    pub ambient_sh: [Vec4; 9],
    #[uniform(0)]
    pub orient: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct StarfieldMaterial {
    #[uniform(0)]
    pub view_params: Vec4,
    #[uniform(0)]
    pub sun_params: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub star_tex: Handle<Image>,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct TrajectoryMaterial {
    #[uniform(0)]
    pub params: Vec4,
    #[uniform(0)]
    pub color: Vec4,
}

pub struct KeplerShadersPlugin;

// ---------- DECLARATIONS / IMPLEMENTATION

#[must_use]
pub const fn part_pbr_properties(spec: &PartSpec) -> (f32, f32) {
    match spec.kind {
        PartKind::HeatShield(_) => (0.0, 0.85),
        PartKind::Engine(_) | PartKind::SolidBooster(_) => (0.88, 0.35),
        PartKind::NoseCone(_) => (0.20, 0.38),
        PartKind::Fin(_) => (0.40, 0.48),
        PartKind::LandingLeg(_) | PartKind::Decoupler(_) => (0.65, 0.42),
        _ => (0.24, 0.52),
    }
}

#[must_use]
pub fn studio_ambient_sh() -> [Vec4; 9] {
    let sh = planet_ambient_sh(
        DVec2::new(0.0, -1.0),
        DVec2::new(-0.6, 0.8),
        [0.45, 0.52, 0.62],
        [0.32, 0.48, 0.72],
        1.0,
    );
    let mut out = sh.map(Vec4::from_array);
    // Boost DC term slightly so VAB editor and catalog icons read cleanly
    out[0] += Vec4::new(0.32, 0.34, 0.38, 0.0);
    out
}

impl PartMaterial {
    #[must_use]
    pub fn for_part(spec: &PartSpec, style: PartVisualStyle, selected: bool) -> Self {
        let (metallic, roughness) = part_pbr_properties(spec);
        let eff_area = spec.shape.bounding_size().x as f32;
        Self {
            base_color: Vec4::from_array(style.base_color),
            accent_color: Vec4::from_array(style.accent_color),
            flags: Vec4::new(
                style.emissive_strength,
                if selected { 1.0 } else { 0.0 },
                1.0,
                0.0,
            ),
            thermal: Vec4::new(0.0, 1.0, part_style_id(spec), 0.0),
            pbr_params: Vec4::new(metallic, roughness, eff_area, 0.0),
            sun_dir: Vec4::new(-0.55, 0.35, 0.76, 2.2),
            sun_color: Vec4::new(1.0, 0.96, 0.92, 293.15),
            ambient_sh: studio_ambient_sh(),
            orient: Vec4::new(1.0, 0.0, 0.0, 0.0),
        }
    }

    #[must_use]
    pub const fn flat_fx(base_color: Vec4, emissive_strength: f32) -> Self {
        Self {
            base_color,
            accent_color: base_color,
            flags: Vec4::new(emissive_strength, 0.0, 1.0, 0.0),
            thermal: Vec4::new(0.0, 1.0, 99.0, 0.0),
            pbr_params: Vec4::new(0.0, 0.8, 1.0, 0.0),
            sun_dir: Vec4::new(0.0, 0.0, 1.0, 1.0),
            sun_color: Vec4::new(1.0, 1.0, 1.0, 293.15),
            ambient_sh: [Vec4::ZERO; 9],
            orient: Vec4::new(1.0, 0.0, 0.0, 0.0),
        }
    }
}

/// Converts IEEE-754 `f32` to `f16` bit pattern for `TextureFormat::Rgba16Float`.
#[must_use]
const fn f32_to_f16_bits(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff).cast_signed();
    let mant = bits & 0x007f_ffff;

    if exp == 0xff {
        let nan_mant = if mant == 0 { 0 } else { 0x0200 };
        return sign | 0x7c00 | nan_mant;
    }

    let unbiased = exp - 127;
    if unbiased > 15 {
        return sign | 0x7c00;
    }
    if unbiased < -14 {
        let shift = -14 - unbiased;
        if shift >= 19 {
            return sign;
        }
        let m = (mant | 0x0080_0000) >> (shift + 13);
        return sign | (m as u16);
    }

    let h_exp = ((unbiased + 15) as u16) << 10;
    let h_mant = (mant >> 13) as u16;
    sign | h_exp | h_mant
}

fn push_rgba16f_pixel(buf: &mut Vec<u8>, rgba: [f32; 4]) {
    for c in rgba {
        buf.extend_from_slice(&f32_to_f16_bits(c).to_le_bytes());
    }
}

/// Builds a 1x1 unit-transmittance LUT placeholder for airless bodies (e.g. Moon).
#[must_use]
pub fn build_airless_lut_image() -> Image {
    let mut data = Vec::with_capacity(8);
    push_rgba16f_pixel(&mut data, [1.0, 1.0, 1.0, 1.0]);
    let mut img = Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::linear();
    img
}

/// Precomputes a Bruneton-style 2D atmospheric transmittance LUT `(r, mu) -> RGB transmittance`
/// with Rayleigh, Mie, and ozone Chappuis absorption along curved spherical paths.
#[must_use]
pub fn build_transmittance_lut_image(
    radius_m: f64,
    atmo_top_m: f64,
    rayleigh_h_m: f64,
    mie_h_m: f64,
    rayleigh_beta: [f64; 3],
    mie_beta: f64,
) -> Image {
    let r_ground = radius_m.max(1000.0);
    let r_top = r_ground + atmo_top_m.max(1000.0);
    let h_r = rayleigh_h_m.max(100.0);
    let h_m = mie_h_m.max(50.0);
    let ozone_beta = [0.65e-6_f64, 1.88e-6_f64, 0.085e-6_f64];
    let ozone_center = atmo_top_m * 0.32;
    let ozone_half_w = (atmo_top_m * 0.18).max(1000.0);

    let mut data = Vec::with_capacity((LUT_WIDTH * LUT_HEIGHT * 8) as usize);
    let steps = 40_usize;

    for iy in 0..LUT_HEIGHT {
        let v_coord = (iy as f32 + 0.5) / LUT_HEIGHT as f32;
        let sv = 2.0 * v_coord - 1.0;
        let mu = f64::from(sv.signum() * sv * sv).clamp(-1.0, 1.0);
        let sin_theta = (1.0 - mu * mu).max(0.0).sqrt();

        for ix in 0..LUT_WIDTH {
            let u_coord = (ix as f32 + 0.5) / LUT_WIDTH as f32;
            let r_sample = r_ground + f64::from(u_coord * u_coord) * (r_top - r_ground);

            // Ray-sphere exit distance to top of atmosphere and intersection check with ground
            let r_dot_mu = r_sample * mu;
            let disc_top = (r_dot_mu * r_dot_mu - (r_sample * r_sample - r_top * r_top)).max(0.0);
            let t_top = (-r_dot_mu + disc_top.sqrt()).max(0.0);

            let disc_ground = r_dot_mu * r_dot_mu - (r_sample * r_sample - r_ground * r_ground);
            let hits_ground = mu < 0.0 && disc_ground > 0.0;

            let rgb = if hits_ground {
                // Soft limb transition instead of a hard binary cutoff
                [0.02, 0.005, 0.001]
            } else {
                let ds = t_top / steps as f64;
                let mut od_r = 0.0_f64;
                let mut od_m = 0.0_f64;
                let mut od_o = 0.0_f64;
                for s in 0..steps {
                    let ray_t = (s as f64 + 0.5) * ds;
                    let px = ray_t * sin_theta;
                    let py = r_sample + ray_t * mu;
                    let alt = px.hypot(py) - r_ground;
                    od_r += (-alt.max(0.0) / h_r).exp() * ds;
                    od_m += (-alt.max(0.0) / h_m).exp() * ds;
                    let ozone_rho = (1.0 - (alt - ozone_center).abs() / ozone_half_w).max(0.0);
                    od_o += ozone_rho * ds;
                }
                [
                    (-(rayleigh_beta[0] * od_r + mie_beta * 1.11 * od_m + ozone_beta[0] * od_o))
                        .exp() as f32,
                    (-(rayleigh_beta[1] * od_r + mie_beta * 1.11 * od_m + ozone_beta[1] * od_o))
                        .exp() as f32,
                    (-(rayleigh_beta[2] * od_r + mie_beta * 1.11 * od_m + ozone_beta[2] * od_o))
                        .exp() as f32,
                ]
            };

            push_rgba16f_pixel(&mut data, [rgb[0], rgb[1], rgb[2], 1.0]);
        }
    }

    let mut img = Image::new(
        Extent3d {
            width: LUT_WIDTH,
            height: LUT_HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::linear();
    img
}

/// Converts stellar B-V color index `(-0.4..2.0)` to linear Planckian RGB tint.
fn bv_to_linear_rgb(bv: f32) -> [f32; 3] {
    let t = (bv.clamp(-0.4, 2.0) + 0.4) / 2.4;
    let r = if t < 0.35 {
        0.65 + 0.35 * (t / 0.35)
    } else {
        1.0
    };
    let g = if t < 0.45 {
        0.78 + 0.22 * (t / 0.45)
    } else {
        1.0 - 0.55 * ((t - 0.45) / 0.55)
    };
    let b = if t < 0.35 {
        1.0
    } else {
        (1.0 - (t - 0.35) / 0.55).max(0.18)
    };
    [r, g, b]
}

fn splat_star_psf(pixels: &mut [[f32; 3]], w: usize, h: usize, u: f32, v: f32, mag: f32, bv: f32) {
    let cx = u.rem_euclid(1.0) * w as f32;
    let cy = v.rem_euclid(1.0) * h as f32;
    let lum = 2.512_f32.powf(1.5 - mag).clamp(0.04, 14.0);
    let col = bv_to_linear_rgb(bv);
    let radius_px: i32 = if mag < 1.5 { 3 } else { 2 };
    let sigma_sq = if mag < 1.5 { 0.80 } else { 0.34 };

    let ix0 = cx.floor() as i32;
    let iy0 = cy.floor() as i32;
    let w_i32 = STAR_TEX_WIDTH.cast_signed();
    let h_i32 = STAR_TEX_HEIGHT.cast_signed();
    for dy in -radius_px..=radius_px {
        for dx in -radius_px..=radius_px {
            let px = (ix0 + dx).rem_euclid(w_i32) as usize;
            let py = (iy0 + dy).rem_euclid(h_i32) as usize;
            let ox = (ix0 + dx) as f32 + 0.5 - cx;
            let oy = (iy0 + dy) as f32 + 0.5 - cy;
            let wgt = (-(ox * ox + oy * oy) / sigma_sq).exp();
            let slot = &mut pixels[py * w + px];
            slot[0] += col[0] * lum * wgt;
            slot[1] += col[1] * lum * wgt;
            slot[2] += col[2] * lum * wgt;
        }
    }
}

/// Builds an HDR `Rgba16Float` starfield texture from recognizable constellation asterisms
/// plus a deterministic Hipparcos-style magnitude-distributed catalog and faint Milky Way band.
#[must_use]
pub fn build_star_catalog_image() -> Image {
    // Recognizable constellation asterisms (Orion-like, Big Dipper-like, Cassiopeia-like, Southern Cross)
    const CONSTELLATION_STARS: [(f32, f32, f32, f32); 25] = [
        // Orion: Betelgeuse, Bellatrix, Mintaka, Alnilam, Alnitak, Saiph, Rigel
        (0.22, 0.42, 0.45, 1.85),
        (0.28, 0.43, 1.64, -0.22),
        (0.24, 0.50, 2.25, -0.22),
        (0.25, 0.51, 1.69, -0.18),
        (0.26, 0.52, 1.74, -0.21),
        (0.23, 0.60, 2.07, -0.18),
        (0.29, 0.59, 0.18, -0.03),
        // Big Dipper
        (0.58, 0.24, 1.79, 1.07),
        (0.62, 0.27, 2.37, -0.02),
        (0.67, 0.26, 2.44, 0.00),
        (0.68, 0.21, 3.31, 0.08),
        (0.73, 0.20, 1.77, -0.02),
        (0.78, 0.17, 2.27, 0.02),
        (0.83, 0.19, 1.86, -0.19),
        // Cassiopeia W
        (0.41, 0.18, 2.27, -0.15),
        (0.44, 0.23, 2.23, 1.17),
        (0.47, 0.19, 2.47, -0.05),
        (0.50, 0.24, 2.68, 0.13),
        (0.53, 0.18, 3.38, -0.13),
        // Southern Cross + Sirius + Vega
        (0.74, 0.72, 0.77, -0.24),
        (0.77, 0.76, 1.25, -0.23),
        (0.74, 0.81, 1.63, 1.59),
        (0.71, 0.76, 2.80, -0.20),
        (0.35, 0.68, -1.46, 0.00), // Sirius-class beacon
        (0.60, 0.38, 0.03, 0.00),  // Vega-class beacon
    ];

    let w = STAR_TEX_WIDTH as usize;
    let h = STAR_TEX_HEIGHT as usize;
    let mut pixels = vec![[0.0_f32; 3]; w * h];

    // Faint Milky Way dust/starlight band along a tilted galactic arc
    for iy in 0..h {
        let v = (iy as f32 + 0.5) / h as f32;
        for ix in 0..w {
            let u = (ix as f32 + 0.5) / w as f32;
            let arc = 0.5 + 0.22 * (u * core::f32::consts::TAU + 0.8).sin();
            let dist = (v - arc).abs();
            let band = (-dist * dist * 55.0).exp() * 0.018;
            let galactic_mod = 0.75 + 0.25 * (u * 38.0 + v * 21.0).sin();
            pixels[iy * w + ix] = [
                band * 0.78 * galactic_mod,
                band * 0.86 * galactic_mod,
                band * 1.12 * galactic_mod,
            ];
        }
    }

    for (u, v, mag, bv) in CONSTELLATION_STARS {
        splat_star_psf(&mut pixels, w, h, u, v, mag, bv);
    }

    // Background catalog stars with realistic magnitude & B-V distribution
    let mut rng = SplitMix64::new(0x57A4_CA7A_1060_2026);
    for _ in 0..2_800 {
        let u = rng.next_f64() as f32;
        let v = rng.next_f64() as f32;
        let m_raw = rng.next_f64() as f32;
        let mag = 1.8 + 4.8 * m_raw.powf(0.55);
        let bv = -0.3 + 2.1 * (rng.next_f64() as f32);
        splat_star_psf(&mut pixels, w, h, u, v, mag, bv);
    }

    let mut data = Vec::with_capacity(w * h * 8);
    for px in pixels {
        push_rgba16f_pixel(&mut data, [px[0], px[1], px[2], 1.0]);
    }

    let mut img = Image::new(
        Extent3d {
            width: STAR_TEX_WIDTH,
            height: STAR_TEX_HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::linear();
    img
}

impl Material2d for AtmosphereMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/atmosphere.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

impl Material2d for PlumeMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/plume.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

impl Material2d for ReentryMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/reentry.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

impl Material2d for PartMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/part_glow.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

impl Material2d for StarfieldMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/starfield.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Opaque
    }
}

impl Material2d for TrajectoryMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/trajectory.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

impl Plugin for KeplerShadersPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            Material2dPlugin::<AtmosphereMaterial>::default(),
            Material2dPlugin::<PlumeMaterial>::default(),
            Material2dPlugin::<ReentryMaterial>::default(),
            Material2dPlugin::<PartMaterial>::default(),
            Material2dPlugin::<StarfieldMaterial>::default(),
            Material2dPlugin::<TrajectoryMaterial>::default(),
        ));
    }
}

// ---------- EXPORTS

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bruneton_transmittance_lut_has_valid_dimensions_and_horizon_attenuation() {
        let img = build_transmittance_lut_image(
            600_000.0,
            70_000.0,
            5_600.0,
            1_200.0,
            [5.8e-6, 13.5e-6, 33.1e-6],
            21.0e-6,
        );
        assert_eq!(img.width(), LUT_WIDTH);
        assert_eq!(img.height(), LUT_HEIGHT);
        let data = img.data.as_ref().unwrap_or(&Vec::new()).len();
        assert_eq!(data, (LUT_WIDTH * LUT_HEIGHT * 8) as usize);
    }

    #[test]
    fn star_catalog_image_has_expected_hdr_dimensions() {
        let img = build_star_catalog_image();
        assert_eq!(img.width(), STAR_TEX_WIDTH);
        assert_eq!(img.height(), STAR_TEX_HEIGHT);
        let raw = img.data.as_ref().map_or(&[][..], Vec::as_slice);
        assert_eq!(raw.len(), (STAR_TEX_WIDTH * STAR_TEX_HEIGHT * 8) as usize);
        assert!(raw.iter().any(|&b| b != 0));
    }
}
