//! @file `flight_fx.rs`
//!
//! @version 1.3.0
//! @author `BleckWolf25`
//! @license MIT
//!
//! @summary Catalog starfield + HDR Sun sky quad, launchpad complex, and staging/impact bursts
//!
//! @description
//! Spawns an HDR starfield sky pass backed by a precomputed constellation/magnitude catalog texture
//! and HDR Sun disk, renders a layered procedural launchpad complex (apron, flame trench, mount,
//! lattice tower, service arms, fuel farm, bunker) at the primary body's north pole, and drives
//! transient glowing shockwave rings and spark/dust particles.
//!
//! @since 21/11/2026
//! @updated 23/12/2026

// ---------- IMPORTS

use crate::camera::CameraZoomState;
use crate::flight::FlightSimState;
use crate::procedural_mesh::{build_quad_mesh, build_ring_mesh};
use crate::shaders::{PartMaterial, StarfieldMaterial, build_star_catalog_image};
use crate::state::{FloatingOrigin, world_to_render_vec2};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use kepler_core::{DVec2, KEPLER_PRIME_RADIUS_M, SplitMix64};
use std::collections::HashMap;

// ---------- CONSTANTS

// ---------- TYPES

#[derive(Component)]
pub struct FlightFxMarker;

#[derive(Component)]
pub struct SkyBackgroundQuad;

#[derive(Component)]
pub struct LaunchpadStructure {
    local_offset_m: DVec2,
    local_rot_rad: f32,
}

/// One flat-coloured rectangle of the procedural launchpad model, in pad-local metres.
#[derive(Clone, Copy)]
struct PadPiece {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rot: f32,
    color: [f32; 4],
    glow: f32,
    z: f32,
}

#[derive(Component)]
pub struct BurstParticle {
    world_pos: DVec2,
    vel_world: DVec2,
    age_s: f32,
    max_age_s: f32,
    start_size: f32,
    end_size: f32,
    base_color: Vec4,
}

#[derive(Resource, Default)]
pub struct FxMeshCache {
    pub quad: Option<Handle<Mesh>>,
    pub ring: Option<Handle<Mesh>>,
}

pub struct BurstSpec {
    pub world_pos: DVec2,
    pub base_vel: DVec2,
    pub color: Vec4,
    pub count: usize,
    pub seed: u64,
}

type BurstParticleQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut BurstParticle,
        &'static mut Transform,
        &'static MeshMaterial2d<PartMaterial>,
    ),
    (Without<SkyBackgroundQuad>, Without<LaunchpadStructure>),
>;

#[derive(SystemParam)]
#[allow(clippy::struct_field_names)]
pub struct FxQueries<'w, 's> {
    sky_q: Query<
        'w,
        's,
        (
            &'static mut Transform,
            &'static MeshMaterial2d<StarfieldMaterial>,
        ),
        With<SkyBackgroundQuad>,
    >,
    pad_q: Query<
        'w,
        's,
        (
            &'static LaunchpadStructure,
            &'static mut Transform,
            &'static mut Visibility,
        ),
        Without<SkyBackgroundQuad>,
    >,
    burst_q: BurstParticleQuery<'w, 's>,
}

// ---------- DECLARATIONS / IMPLEMENTATION

pub fn spawn_environment_fx(
    commands: &mut Commands<'_, '_>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<PartMaterial>,
    star_mats: &mut Assets<StarfieldMaterial>,
    images: &mut Assets<Image>,
) {
    let quad = meshes.add(build_quad_mesh(1.0, 1.0));
    let ring = meshes.add(build_ring_mesh(0.75, 1.0, 24));
    commands.insert_resource(FxMeshCache {
        quad: Some(quad.clone()),
        ring: Some(ring),
    });

    let star_tex = images.add(build_star_catalog_image());
    let star_mat = star_mats.add(StarfieldMaterial {
        view_params: Vec4::new(0.0, 0.0, 0.9, 20.0),
        sun_params: Vec4::new(-0.26, 0.26, 0.0055, 1.6),
        star_tex,
    });
    commands.spawn((
        FlightFxMarker,
        SkyBackgroundQuad,
        Mesh2d(quad.clone()),
        MeshMaterial2d(star_mat),
        Transform::from_xyz(0.0, 0.0, -15.0).with_scale(Vec3::new(4000.0, 4000.0, 1.0)),
    ));

    spawn_launchpad(commands, &quad, materials);
}

/// Spawns the multi-part launchpad model: apron and deck, flame trench, launch mount with
/// hold-down clamps, steel lattice tower with service arms and cabin, fuel farm and bunker.
#[allow(clippy::too_many_lines)]
fn spawn_launchpad(
    commands: &mut Commands<'_, '_>,
    quad: &Handle<Mesh>,
    materials: &mut Assets<PartMaterial>,
) {
    const CONCRETE_DARK: [f32; 4] = [0.15, 0.17, 0.20, 1.0];
    const CONCRETE: [f32; 4] = [0.26, 0.29, 0.33, 1.0];
    const CONCRETE_LIGHT: [f32; 4] = [0.37, 0.40, 0.45, 1.0];
    const STEEL_DARK: [f32; 4] = [0.12, 0.15, 0.19, 1.0];
    const STEEL: [f32; 4] = [0.31, 0.35, 0.41, 1.0];
    const STEEL_LIGHT: [f32; 4] = [0.55, 0.60, 0.67, 1.0];
    const HAZARD: [f32; 4] = [0.95, 0.60, 0.12, 1.0];
    const WHITE: [f32; 4] = [0.82, 0.84, 0.88, 1.0];
    const TRENCH: [f32; 4] = [0.035, 0.04, 0.05, 1.0];
    const WINDOW: [f32; 4] = [0.36, 0.78, 1.0, 1.0];
    const RED_LIGHT: [f32; 4] = [1.0, 0.15, 0.09, 1.0];

    const Z_GROUND: f32 = -2.95;
    const Z_DECK: f32 = -2.90;
    const Z_MOUNT: f32 = -2.82;
    const Z_BUNKER: f32 = -2.76;
    const Z_TOWER: f32 = -2.70;
    const Z_FUEL: f32 = -2.66;
    const Z_ARMS: f32 = -2.60;
    const Z_CABIN: f32 = -2.55;
    const Z_LIGHTS: f32 = -2.48;

    let pieces = std::cell::RefCell::new(Vec::<PadPiece>::new());
    let rect = |x: f32, y: f32, w: f32, h: f32, color: [f32; 4], glow: f32, z: f32| {
        pieces.borrow_mut().push(PadPiece {
            x,
            y,
            w,
            h,
            rot: 0.0,
            color,
            glow,
            z,
        });
    };

    // Ground apron, concrete deck, edge trim and hazard strips.
    rect(0.0, -1.7, 48.0, 2.6, CONCRETE_DARK, 1.0, Z_GROUND);
    rect(-18.2, -0.55, 6.0, 0.30, CONCRETE, 1.0, Z_GROUND);
    rect(0.0, -0.32, 27.0, 0.62, CONCRETE, 1.0, Z_DECK);
    rect(0.0, -0.62, 27.0, 0.14, CONCRETE_LIGHT, 1.0, Z_DECK);
    rect(-9.9, -0.04, 2.4, 0.12, HAZARD, 1.0, Z_DECK);
    rect(9.9, -0.04, 2.4, 0.12, HAZARD, 1.0, Z_DECK);
    rect(-5.0, -0.20, 4.0, 0.06, STEEL_LIGHT, 1.0, Z_DECK);
    rect(5.0, -0.20, 4.0, 0.06, STEEL_LIGHT, 1.0, Z_DECK);
    // Flame trench slot with bright lips under the rocket.
    rect(0.0, -0.42, 5.8, 0.26, TRENCH, 1.0, Z_DECK);
    rect(-3.05, -0.30, 0.22, 0.18, STEEL_LIGHT, 1.0, Z_DECK);
    rect(3.05, -0.30, 0.22, 0.18, STEEL_LIGHT, 1.0, Z_DECK);
    rect(-3.05, -0.56, 0.22, 0.14, HAZARD, 1.0, Z_DECK);
    rect(3.05, -0.56, 0.22, 0.14, HAZARD, 1.0, Z_DECK);

    // Launch mount: hold-down rails, crossbeam, clamps and exhaust deflector.
    rect(-3.15, 0.42, 0.62, 0.86, STEEL_DARK, 1.0, Z_MOUNT);
    rect(3.15, 0.42, 0.62, 0.86, STEEL_DARK, 1.0, Z_MOUNT);
    rect(-3.65, 0.10, 0.90, 0.20, STEEL, 1.0, Z_MOUNT);
    rect(3.65, 0.10, 0.90, 0.20, STEEL, 1.0, Z_MOUNT);
    rect(0.0, 0.06, 6.9, 0.22, STEEL, 1.0, Z_MOUNT);
    rect(0.0, -0.10, 1.8, 0.34, STEEL_DARK, 1.0, Z_MOUNT);
    rect(0.0, -0.25, 2.6, 0.12, STEEL_LIGHT, 1.0, Z_MOUNT);
    for (x, rot) in [(-1.78_f32, 0.22_f32), (1.78, -0.22)] {
        pieces.borrow_mut().push(PadPiece {
            x,
            y: 0.58,
            w: 0.44,
            h: 0.62,
            rot,
            color: HAZARD,
            glow: 1.0,
            z: Z_MOUNT + 0.01,
        });
    }

    // Steel lattice tower (16 m) with base foot, horizontal beams and diagonal braces.
    let tower_x = -9.5_f32;
    rect(tower_x - 1.4, 10.0, 0.46, 20.0, STEEL_DARK, 1.0, Z_TOWER);
    rect(tower_x + 1.4, 10.0, 0.46, 20.0, STEEL_DARK, 1.0, Z_TOWER);
    rect(tower_x, 0.42, 4.2, 0.86, CONCRETE_LIGHT, 1.0, Z_TOWER);
    for bay in 0..7 {
        let y = 2.0 + bay as f32 * 2.0;
        rect(tower_x, y, 2.9, 0.22, STEEL, 1.0, Z_TOWER);
        let brace_rot = if bay % 2 == 0 { 0.69 } else { -0.69 };
        pieces.borrow_mut().push(PadPiece {
            x: tower_x,
            y: y + 1.0,
            w: 3.62,
            h: 0.16,
            rot: brace_rot,
            color: STEEL_LIGHT,
            glow: 1.0,
            z: Z_TOWER - 0.01,
        });
    }
    rect(tower_x, 16.2, 3.5, 0.38, STEEL, 1.0, Z_TOWER + 0.01);
    rect(tower_x, 18.4, 0.20, 4.0, STEEL_DARK, 1.0, Z_TOWER + 0.01);
    rect(tower_x, 19.5, 1.5, 0.14, STEEL, 1.0, Z_TOWER + 0.01);
    rect(tower_x + 0.75, 20.5, 0.50, 0.50, RED_LIGHT, 3.2, Z_LIGHTS);
    rect(tower_x + 1.7, 16.65, 0.30, 0.30, RED_LIGHT, 2.4, Z_LIGHTS);

    // Crew cabin, crew access arm and umbilical arm.
    rect(tower_x - 0.25, 13.3, 2.5, 2.1, CONCRETE_LIGHT, 1.0, Z_CABIN);
    rect(tower_x - 0.25, 14.45, 2.8, 0.22, STEEL, 1.0, Z_CABIN + 0.01);
    rect(
        tower_x - 0.85,
        13.5,
        0.55,
        0.38,
        WINDOW,
        1.9,
        Z_CABIN + 0.02,
    );
    rect(
        tower_x + 0.35,
        13.5,
        0.55,
        0.38,
        WINDOW,
        1.9,
        Z_CABIN + 0.02,
    );

    rect(-4.5, 10.9, 7.5, 0.42, WHITE, 1.0, Z_ARMS);
    rect(-4.5, 10.66, 7.5, 0.10, STEEL, 1.0, Z_ARMS);
    rect(-0.62, 10.9, 0.46, 0.74, HAZARD, 1.0, Z_ARMS + 0.01);
    rect(-6.1, 10.9, 0.55, 0.16, WINDOW, 1.5, Z_ARMS + 0.01);
    rect(-4.6, 10.9, 0.55, 0.16, WINDOW, 1.5, Z_ARMS + 0.01);
    rect(-5.1, 6.3, 6.6, 0.28, STEEL, 1.0, Z_ARMS);
    rect(-1.55, 6.3, 0.45, 0.48, HAZARD, 1.0, Z_ARMS + 0.01);
    rect(-7.9, 6.3, 0.60, 0.60, STEEL_DARK, 1.0, Z_ARMS + 0.01);

    // Fuel farm on the right side of the deck: two tanks, bands, caps, legs and feed pipes.
    for (tx, cy, tw, th) in [(8.2_f32, 3.1_f32, 3.0_f32, 6.2_f32), (11.6, 2.4, 2.4, 4.8)] {
        rect(tx, cy, tw, th, WHITE, 1.0, Z_FUEL);
        rect(
            tx,
            cy + th * 0.24,
            tw + 0.12,
            0.36,
            HAZARD,
            1.0,
            Z_FUEL + 0.01,
        );
        rect(
            tx,
            cy - th * 0.30,
            tw + 0.12,
            0.30,
            STEEL_DARK,
            1.0,
            Z_FUEL + 0.01,
        );
        rect(
            tx,
            cy + th * 0.5 + 0.16,
            tw * 0.58,
            0.32,
            STEEL,
            1.0,
            Z_FUEL + 0.01,
        );
        let leg_off = tw * 0.5 - 0.26;
        rect(
            tx - leg_off,
            0.26,
            0.20,
            0.52,
            STEEL_DARK,
            1.0,
            Z_FUEL - 0.01,
        );
        rect(
            tx + leg_off,
            0.26,
            0.20,
            0.52,
            STEEL_DARK,
            1.0,
            Z_FUEL - 0.01,
        );
    }
    rect(4.9, 1.0, 4.0, 0.16, STEEL_LIGHT, 1.0, Z_FUEL);
    rect(6.7, 1.9, 0.16, 2.2, STEEL_LIGHT, 1.0, Z_FUEL);
    rect(6.7, 1.9, 3.2, 0.14, HAZARD, 1.0, Z_FUEL + 0.01);

    // Bunker on the far left of the apron.
    rect(-18.2, 1.05, 5.6, 2.6, CONCRETE, 1.0, Z_BUNKER);
    rect(-18.2, 2.50, 6.0, 0.30, CONCRETE_LIGHT, 1.0, Z_BUNKER + 0.01);
    rect(-18.2, 0.80, 1.10, 1.90, STEEL_DARK, 1.0, Z_BUNKER + 0.01);
    rect(-16.9, 1.45, 0.75, 0.45, WINDOW, 1.7, Z_BUNKER + 0.02);
    rect(-20.5, 3.5, 0.10, 2.0, STEEL, 1.0, Z_BUNKER + 0.01);
    rect(-20.5, 4.65, 0.26, 0.26, RED_LIGHT, 2.4, Z_LIGHTS);

    let mut mat_cache: HashMap<[u32; 4], Handle<PartMaterial>> = HashMap::new();
    for piece in pieces.into_inner() {
        let key = [
            piece.color[0].to_bits(),
            piece.color[1].to_bits(),
            piece.color[2].to_bits(),
            piece.glow.to_bits(),
        ];
        let mat_h = mat_cache
            .entry(key)
            .or_insert_with(|| {
                let mut mat = PartMaterial::flat_fx(Vec4::from(piece.color), piece.glow);
                mat.accent_color = Vec4::new(1.0, 0.65, 0.2, 1.0);
                materials.add(mat)
            })
            .clone();
        commands.spawn((
            FlightFxMarker,
            LaunchpadStructure {
                local_offset_m: DVec2::new(f64::from(piece.x), f64::from(piece.y)),
                local_rot_rad: piece.rot,
            },
            Mesh2d(quad.clone()),
            MeshMaterial2d(mat_h),
            Transform::from_xyz(0.0, 0.0, piece.z)
                .with_rotation(Quat::from_rotation_z(piece.rot))
                .with_scale(Vec3::new(piece.w, piece.h, 1.0)),
        ));
    }
}

pub fn spawn_burst_ring_and_sparks(
    commands: &mut Commands<'_, '_>,
    cache: &FxMeshCache,
    materials: &mut Assets<PartMaterial>,
    spec: BurstSpec,
) {
    if let Some(ring_mesh) = &cache.ring {
        let mat = materials.add(PartMaterial::flat_fx(spec.color, 2.8));
        commands.spawn((
            FlightFxMarker,
            BurstParticle {
                world_pos: spec.world_pos,
                vel_world: spec.base_vel,
                age_s: 0.0,
                max_age_s: 0.55,
                start_size: 1.0,
                end_size: 11.0,
                base_color: spec.color,
            },
            Mesh2d(ring_mesh.clone()),
            MeshMaterial2d(mat),
            Transform::from_xyz(0.0, 0.0, 2.5),
        ));
    }

    if let Some(quad_mesh) = &cache.quad {
        let mut rng = SplitMix64::new(spec.seed ^ 0x9E37_79B9);
        for _ in 0..spec.count {
            let ang = rng.range_f64(0.0, core::f64::consts::TAU);
            let spd = rng.range_f64(6.0, 26.0);
            let vel = spec.base_vel + DVec2::new(ang.cos(), ang.sin()) * spd;
            let mat = materials.add(PartMaterial::flat_fx(spec.color, 2.5));
            commands.spawn((
                FlightFxMarker,
                BurstParticle {
                    world_pos: spec.world_pos,
                    vel_world: vel,
                    age_s: 0.0,
                    max_age_s: rng.range_f64(0.35, 0.85) as f32,
                    start_size: 0.55,
                    end_size: 0.08,
                    base_color: spec.color,
                },
                Mesh2d(quad_mesh.clone()),
                MeshMaterial2d(mat),
                Transform::from_xyz(0.0, 0.0, 2.6),
            ));
        }
    }
}

pub fn update_environment_and_particles(
    mut commands: Commands<'_, '_>,
    time: Res<'_, Time>,
    origin: Res<'_, FloatingOrigin>,
    zoom: Res<'_, CameraZoomState>,
    flight: Res<'_, FlightSimState>,
    windows: Query<'_, '_, &Window>,
    mut fx: FxQueries<'_, '_>,
    mut materials: ResMut<'_, Assets<PartMaterial>>,
    mut star_mats: ResMut<'_, Assets<StarfieldMaterial>>,
) {
    let ortho_scale = zoom.log_scale.exp();
    // Size the sky quad to the visible viewport at every zoom, with a small margin so parallax
    // and rounding never expose an edge. Ortho scale is metres per pixel.
    let (win_w, win_h) = windows
        .single()
        .map_or((1520.0_f32, 940.0_f32), |w| (w.width(), w.height()));
    let aspect = (win_w / win_h.max(1.0)).max(0.1);
    let margin = 1.06;
    let sky_w = ortho_scale * win_w * margin;
    let sky_h = ortho_scale * win_h * margin;
    let sun_dir = flight.world.sun.map_or(Vec2::new(-1.0, 0.0), |s| {
        let d = (s.pos_world - origin.origin_m).normalize_or_zero();
        Vec2::new(d.x as f32, d.y as f32)
    });
    let sun_lum = flight.world.sun.map_or(20.0, |s| s.luminance);

    for (mut tf, mat_h) in &mut fx.sky_q {
        tf.translation.x = 0.0;
        tf.translation.y = 0.0;
        tf.scale = Vec3::new(sky_w, sky_h, 1.0);
        if let Some(mut mat) = star_mats.get_mut(&mat_h.0) {
            let parallax = 2.5e-11_f64;
            mat.view_params = Vec4::new(
                (origin.origin_m.x * parallax).rem_euclid(1.0) as f32,
                (origin.origin_m.y * parallax).rem_euclid(1.0) as f32,
                0.9,
                sun_lum,
            );
            // Place Sun disk on the celestial backdrop along sun_dir (inside visible frame)
            mat.sun_params = Vec4::new(sun_dir.x * 0.38, sun_dir.y * 0.38, 0.0055, aspect);
        }
    }

    let (p_pos, p_radius) = flight
        .world
        .bodies
        .first()
        .map_or((DVec2::ZERO, KEPLER_PRIME_RADIUS_M), |b| {
            (b.pos, b.radius_m)
        });
    let pole_world = p_pos + DVec2::new(0.0, p_radius);
    let near_pad = pole_world.distance(origin.origin_m) < 40_000.0;
    for (pad, mut tf, mut vis) in &mut fx.pad_q {
        if near_pad {
            *vis = Visibility::Visible;
            let rp = world_to_render_vec2(pole_world + pad.local_offset_m, *origin);
            tf.translation.x = rp.x;
            tf.translation.y = rp.y;
            tf.rotation = Quat::from_rotation_z(pad.local_rot_rad);
        } else {
            *vis = Visibility::Hidden;
        }
    }

    let dt = time.delta_secs().min(0.05);
    for (entity, mut p, mut tf, mat_h) in &mut fx.burst_q {
        p.age_s += dt;
        if p.age_s >= p.max_age_s {
            commands.entity(entity).despawn();
            continue;
        }
        let step_dp = p.vel_world * f64::from(dt);
        p.world_pos += step_dp;
        let t = (p.age_s / p.max_age_s).clamp(0.0, 1.0);
        let sz = p.start_size + (p.end_size - p.start_size) * t;
        let rp = world_to_render_vec2(p.world_pos, *origin);
        tf.translation.x = rp.x;
        tf.translation.y = rp.y;
        tf.scale = Vec3::splat(sz);
        if let Some(mut mat) = materials.get_mut(&mat_h.0) {
            mat.base_color.w = p.base_color.w * (1.0 - t);
        }
    }
}

// ---------- EXPORTS
