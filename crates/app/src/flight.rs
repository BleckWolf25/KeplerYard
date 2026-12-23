//! @file flight.rs
//!
//! @version 1.8.2
//! @author BleckWolf25
//! @license MIT
//!
//! @summary Flight simulation coordinator with SFS part shaders, throat glow, FX, HUD, and save/load
//!
//! @description
//! Orchestrates live flight over `SimWorld`: spawns mirrored part meshes with archetype style IDs,
//! updates live engine nozzle incandescence and pressure-responsive plumes, drives physical vs
//! orbital warp limits, SAS hold modes, RCS translation, maneuver nodes, `[F5]`/`[F9]` quickloads,
//! parallax starfield/launchpad FX, and the 2D Navball HUD.
//!
//! @since 21/11/2026
//! @updated 23/12/2026
// The project header uses bare author metadata rather than doc-markdown code formatting.
#![allow(clippy::doc_markdown)]

// ---------- IMPORTS
use crate::camera::{CameraZoomState, MainCamera, is_pointer_over_interactive_ui};
use crate::flight_fx::{
    BurstSpec, FlightFxMarker, FxMeshCache, spawn_burst_ring_and_sparks, spawn_environment_fx,
    update_environment_and_particles,
};
use crate::flight_hud::{
    FlightMapBadge, FlightMissionFeedbackText, HudSyncQueries, MissionChecklistState,
    draw_navball_gizmo, spawn_flight_hud_ui, style_flight_buttons_on_change,
    style_flight_buttons_on_release, update_flight_hud_and_badges, update_mission_checklist,
};
use crate::part_icons::PartIconRegistry;
use crate::procedural_mesh::{
    build_deployed_chute_mesh, build_part_mesh, build_plume_quad, build_reentry_quad,
    build_trajectory_ribbon_mesh,
};
use crate::save_io::{load_quicksave, load_quicksave_slot, save_quicksave, save_quicksave_slot};
use crate::shaders::{
    AtmosphereMaterial, PartMaterial, PlumeMaterial, ReentryMaterial, StarfieldMaterial,
    TrajectoryMaterial, build_airless_lut_image, build_transmittance_lut_image,
};
use crate::state::{
    ActiveBlueprint, ActiveLaunchSystem, AppSettings, AudioCue, AudioCueQueue, CameraFocusState,
    CameraFocusTarget, FlightClock, FloatingOrigin, GameMode, LivePartCatalog, ManeuverDragState,
    ManeuverHandleAxis, PHYSICAL_WARP_MAX_INDEX, PendingFlightLoad, TIME_WARP_LEVELS,
    world_to_render_vec2,
};
use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::picking::hover::HoverMap;
use bevy::prelude::*;
use bevy::ui::Pressed;
use kepler_core::{
    ApsisKind, DVec2, ManeuverPlan, PartKind, PredictionOptions, SasMode, SimWorld,
    TrajectoryPrediction, TransferPlanEstimate, Vessel, VesselId, body::dominant_body,
    compute_hohmann_transfer, compute_part_aero_areas, planet_ambient_sh, sim::SimStepEvent,
    sun_visibility_bodies,
};
use std::collections::{HashMap, HashSet};

// ---------- CONSTANTS

const PREDICTION_REFRESH_FRAMES: u32 = 4;
const ATMOSPHERIC_RADIAL_THRESHOLD_M_S: f64 = 25.0;
const STABLE_ORBIT_ECCENTRICITY: f64 = 0.08;

// ---------- TYPES

#[derive(Resource)]
#[allow(clippy::struct_excessive_bools)]
pub struct FlightSimState {
    pub world: SimWorld,
    pub throttle: f64,
    pub sas_enabled: bool,
    pub sas_mode: SasMode,
    pub rcs_enabled: bool,
    pub maneuver: ManeuverPlan,
    pub transfer_est: Option<TransferPlanEstimate>,
    pub last_prediction: TrajectoryPrediction,
    pub status_banner: String,
    pub pause_menu_open: bool,
    pub recovered_summary: bool,
    pub show_controls_help: bool,
    pub show_telemetry_details: bool,
    pub show_on_screen_controls: bool,
    pub request_revert_pad: bool,
    pub needs_visual_rebuild: bool,
    pub max_altitude_m: f64,
    pub max_speed_m_s: f64,
    pub max_temp_k: f64,
    pub mission_elapsed_s: f64,
    pub mission_phase: u8,
    pub mission_feedback: String,
    pub mission_feedback_timer_s: f64,
    pub show_tutorial: bool,
    pub staging_count: u32,
    pub stage_requested: bool,
    pub throttle_override: Option<f64>,
    pub debug_overlay_mode: u8,
    pred_tick: u32,
}

#[derive(Component)]
pub struct FlightEntity;

#[derive(Component)]
struct FlightBodyQuad {
    body_id: u32,
}

#[derive(Component)]
struct FlightPartVisual {
    vessel_id: VesselId,
    instance_id: u64,
    fuel_cap_kg: f64,
    ablator_cap_kg: f64,
    max_temp_k: f64,
}

#[derive(Component)]
struct FlightPlumeVisual {
    vessel_id: VesselId,
    instance_id: u64,
    nozzle_offset_y: f32,
}

#[derive(Component)]
struct FlightChuteVisual {
    vessel_id: VesselId,
    instance_id: u64,
}

#[derive(Component)]
struct FlightReentryVisual {
    vessel_id: VesselId,
    instance_id: u64,
    width_m: f32,
    height_m: f32,
}

#[derive(Component)]
struct FlightTrajectoryVisual {
    planned: bool,
}

#[derive(Component)]
struct FlightMoonGhost;

#[derive(Clone, Copy)]
struct PartRenderSnapshot {
    pos: Vec2,
    rot: f32,
    fuel_kg: f32,
    ablator_kg: f32,
    throttle: f32,
    gimbal_rad: f32,
    temp_k: f32,
    heat_flux_w_m2: f32,
    shield_occlusion: f32,
    eff_area_m2: f32,
    chute_deployed: bool,
}

type BodyVisualQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static FlightBodyQuad,
        &'static mut Transform,
        &'static MeshMaterial2d<AtmosphereMaterial>,
    ),
>;

type PartVisualQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static FlightPartVisual,
        &'static mut Transform,
        &'static MeshMaterial2d<PartMaterial>,
    ),
    Without<FlightBodyQuad>,
>;

type PlumeVisualQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static FlightPlumeVisual,
        &'static mut Transform,
        &'static MeshMaterial2d<PlumeMaterial>,
    ),
    (Without<FlightBodyQuad>, Without<FlightPartVisual>),
>;

type ChuteVisualQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static FlightChuteVisual,
        &'static mut Transform,
        &'static mut Visibility,
    ),
    (
        Without<FlightBodyQuad>,
        Without<FlightPartVisual>,
        Without<FlightPlumeVisual>,
    ),
>;

type ReentryVisualQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static FlightReentryVisual,
        &'static mut Transform,
        &'static MeshMaterial2d<ReentryMaterial>,
    ),
    (
        Without<FlightBodyQuad>,
        Without<FlightPartVisual>,
        Without<FlightPlumeVisual>,
        Without<FlightChuteVisual>,
        Without<FlightTrajectoryVisual>,
        Without<FlightMoonGhost>,
    ),
>;

type TrajectoryVisualQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static FlightTrajectoryVisual,
        Option<&'static mut Mesh2d>,
        &'static mut Visibility,
        &'static MeshMaterial2d<TrajectoryMaterial>,
    ),
    (
        Without<FlightBodyQuad>,
        Without<FlightPartVisual>,
        Without<FlightPlumeVisual>,
        Without<FlightChuteVisual>,
        Without<FlightReentryVisual>,
        Without<FlightMoonGhost>,
    ),
>;

type MoonGhostQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut Visibility),
    (
        With<FlightMoonGhost>,
        Without<FlightBodyQuad>,
        Without<FlightPartVisual>,
        Without<FlightPlumeVisual>,
        Without<FlightChuteVisual>,
        Without<FlightReentryVisual>,
        Without<FlightTrajectoryVisual>,
    ),
>;

type VesselDynamicEntityQuery<'w, 's> = Query<
    'w,
    's,
    Entity,
    Or<(
        With<FlightPartVisual>,
        With<FlightPlumeVisual>,
        With<FlightChuteVisual>,
        With<FlightReentryVisual>,
    )>,
>;

#[derive(SystemParam)]
struct FlightAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    images: ResMut<'w, Assets<Image>>,
    atmo_mats: ResMut<'w, Assets<AtmosphereMaterial>>,
    part_mats: ResMut<'w, Assets<PartMaterial>>,
    plume_mats: ResMut<'w, Assets<PlumeMaterial>>,
    reentry_mats: ResMut<'w, Assets<ReentryMaterial>>,
    star_mats: ResMut<'w, Assets<StarfieldMaterial>>,
    traj_mats: ResMut<'w, Assets<TrajectoryMaterial>>,
}

#[derive(SystemParam)]
struct FlightReadState<'w, 's> {
    time: Res<'w, Time>,
    flight: Res<'w, FlightSimState>,
    clock: Res<'w, FlightClock>,
    zoom: Res<'w, CameraZoomState>,
    focus: Res<'w, CameraFocusState>,
    windows: Query<'w, 's, &'static Window>,
    cam_q: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<MainCamera>>,
}

#[derive(SystemParam)]
#[allow(clippy::struct_field_names)]
struct FlightRenderQueries<'w, 's> {
    body_q: BodyVisualQuery<'w, 's>,
    part_q: PartVisualQuery<'w, 's>,
    plume_q: PlumeVisualQuery<'w, 's>,
    chute_q: ChuteVisualQuery<'w, 's>,
    reentry_q: ReentryVisualQuery<'w, 's>,
    traj_q: TrajectoryVisualQuery<'w, 's>,
    moon_ghost_q: MoonGhostQuery<'w, 's>,
}

#[derive(SystemParam)]
struct FlightStepContext<'w> {
    time: Res<'w, Time>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    active_bp: Res<'w, ActiveBlueprint>,
    catalog: Res<'w, LivePartCatalog>,
    launch_system: Res<'w, ActiveLaunchSystem>,
    clock: ResMut<'w, FlightClock>,
    origin: ResMut<'w, FloatingOrigin>,
    focus: ResMut<'w, CameraFocusState>,
    fx_cache: Res<'w, FxMeshCache>,
    audio_cues: ResMut<'w, AudioCueQueue>,
}

type BadgeQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static FlightMapBadge,
        &'static mut Node,
        &'static mut Text,
        &'static mut TextColor,
    ),
    (
        With<FlightMapBadge>,
        Without<crate::flight_hud::FlightHudText>,
        Without<crate::flight_hud::FlightNavText>,
        Without<crate::flight_hud::PauseSummaryText>,
        Without<crate::flight_hud::FlightPauseModal>,
        Without<crate::flight_hud::FlightControlsText>,
        Without<crate::flight_hud::RecoverButtonMarker>,
        Without<FlightMissionFeedbackText>,
        Without<crate::flight_hud::FlightMissionFeedbackLabel>,
        Without<crate::flight_hud::FlightSimBarText>,
        Without<crate::flight_hud::OnScreenControls>,
        Without<crate::flight_hud::RcsPad>,
        Without<crate::flight_hud::FuelGaugeFill>,
    ),
>;

pub struct FlightPlugin;

// ---------- DECLARATIONS / IMPLEMENTATION

fn mission_phase_from_state(
    landed: bool,
    altitude_m: f64,
    atmosphere_top_m: Option<f64>,
    radial_m_s: f64,
    bound: bool,
    eccentricity: f64,
    periapsis_alt_m: f64,
    apoapsis_alt_m: f64,
    previous_phase: u8,
) -> u8 {
    if landed {
        return 5;
    }

    let Some(atmosphere_top_m) = atmosphere_top_m else {
        return if bound && eccentricity < STABLE_ORBIT_ECCENTRICITY {
            2
        } else {
            previous_phase
        };
    };

    if bound
        && eccentricity < STABLE_ORBIT_ECCENTRICITY
        && periapsis_alt_m > atmosphere_top_m
        && apoapsis_alt_m > atmosphere_top_m
    {
        return 2;
    }

    if altitude_m <= atmosphere_top_m {
        if radial_m_s > ATMOSPHERIC_RADIAL_THRESHOLD_M_S {
            return 1;
        }
        if radial_m_s < -ATMOSPHERIC_RADIAL_THRESHOLD_M_S {
            return 4;
        }
        if previous_phase == 1 || previous_phase == 4 {
            return previous_phase;
        }
        return 0;
    }

    if radial_m_s > ATMOSPHERIC_RADIAL_THRESHOLD_M_S {
        3
    } else if radial_m_s < -ATMOSPHERIC_RADIAL_THRESHOLD_M_S {
        4
    } else {
        previous_phase
    }
}

fn enter_flight(
    mut commands: Commands<'_, '_>,
    active_bp: Res<'_, ActiveBlueprint>,
    catalog: Res<'_, LivePartCatalog>,
    icons: Res<'_, PartIconRegistry>,
    launch_system: Res<'_, ActiveLaunchSystem>,
    settings: Res<'_, AppSettings>,
    pending: Option<Res<'_, PendingFlightLoad>>,
    mut clock: ResMut<'_, FlightClock>,
    mut origin: ResMut<'_, FloatingOrigin>,
    mut checklist: ResMut<'_, MissionChecklistState>,
    mut assets: FlightAssets<'_>,
) {
    clock.warp_index = 0;
    clock.paused = false;
    clock.physical_capped = true;
    *checklist = MissionChecklistState::default();

    let (world, pending_maneuver) = pending.map_or_else(
        || {
            let world = match *launch_system {
                ActiveLaunchSystem::EarthMoon => {
                    SimWorld::with_earth_moon_vessel(&active_bp.blueprint, &catalog.sim_catalog)
                }
                ActiveLaunchSystem::KeplerMoon => {
                    SimWorld::with_kepler_system_vessel(&active_bp.blueprint, &catalog.sim_catalog)
                }
            };
            let world = match world {
                Ok(world) => world,
                Err(err) => {
                    error!("Failed to initialize flight simulation: {err}");
                    SimWorld::new()
                }
            };
            (world, ManeuverPlan::default())
        },
        |pending| (pending.world.clone(), pending.maneuver),
    );
    commands.remove_resource::<PendingFlightLoad>();

    if let Some(active) = world.active_vessel() {
        origin.origin_m = active.pos;
    }

    spawn_environment_fx(
        &mut commands,
        &mut assets.meshes,
        &mut assets.part_mats,
        &mut assets.star_mats,
        &mut assets.images,
    );
    spawn_celestial_quads(&mut commands, &world, &mut assets);
    spawn_trajectory_and_ghost_visuals(&mut commands, &mut assets);
    for vessel in &world.vessels {
        spawn_vessel_visuals(&mut commands, vessel, &catalog, *origin, &mut assets);
    }
    spawn_flight_hud_ui(&mut commands, &icons, settings.show_tutorial);

    let pred = world.active_vessel_id.map_or_default(|id| {
        world.predict_trajectory_with_plan(id, PredictionOptions::default(), None)
    });

    commands.insert_resource(FlightSimState {
        world,
        throttle: 1.0,
        sas_enabled: true,
        sas_mode: SasMode::Stability,
        rcs_enabled: false,
        maneuver: pending_maneuver,
        transfer_est: None,
        last_prediction: pred,
        status_banner: format!("Ready on {} launchpad.", launch_system.label()),
        pause_menu_open: false,
        recovered_summary: false,
        show_controls_help: false,
        show_telemetry_details: false,
        show_on_screen_controls: settings.show_on_screen_controls,
        request_revert_pad: false,
        needs_visual_rebuild: false,
        max_altitude_m: 0.0,
        max_speed_m_s: 0.0,
        max_temp_k: 293.15,
        mission_elapsed_s: 0.0,
        mission_phase: 5,
        mission_feedback: String::from("Launch ready"),
        mission_feedback_timer_s: 5.0,
        show_tutorial: settings.show_tutorial,
        staging_count: 0,
        stage_requested: false,
        throttle_override: None,
        debug_overlay_mode: 0,
        pred_tick: 0,
    });
}

fn exit_flight(mut commands: Commands<'_, '_>, query: Query<'_, '_, Entity, With<FlightEntity>>) {
    for e in &query {
        commands.entity(e).despawn();
    }
    commands.remove_resource::<FlightSimState>();
    commands.remove_resource::<FxMeshCache>();
}

fn cleanup_fx_entities(
    mut commands: Commands<'_, '_>,
    q: Query<'_, '_, Entity, With<FlightFxMarker>>,
) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

fn spawn_trajectory_and_ghost_visuals(
    commands: &mut Commands<'_, '_>,
    assets: &mut FlightAssets<'_>,
) {
    // No Mesh2d at spawn: the update system inserts the ribbon mesh on the first
    // frame with at least two trajectory points, so no empty mesh is uploaded.
    let coast_mat = assets.traj_mats.add(TrajectoryMaterial {
        params: Vec4::new(0.0, 0.0, 36.0, 0.14),
        color: Vec4::new(0.24, 0.88, 1.0, 0.85),
    });
    commands.spawn((
        FlightEntity,
        FlightTrajectoryVisual { planned: false },
        MeshMaterial2d(coast_mat),
        Transform::from_xyz(0.0, 0.0, -4.2),
        Visibility::Hidden,
    ));

    let planned_mat = assets.traj_mats.add(TrajectoryMaterial {
        params: Vec4::new(0.0, 1.0, 24.0, 0.22),
        color: Vec4::new(1.0, 0.72, 0.18, 0.92),
    });
    commands.spawn((
        FlightEntity,
        FlightTrajectoryVisual { planned: true },
        MeshMaterial2d(planned_mat),
        Transform::from_xyz(0.0, 0.0, -4.0),
        Visibility::Hidden,
    ));

    let ghost_mesh = assets.meshes.add(Circle::new(1.0));
    let ghost_mat = assets
        .part_mats
        .add(PartMaterial::flat_fx(Vec4::new(1.0, 0.56, 0.18, 0.30), 1.3));
    commands.spawn((
        FlightEntity,
        FlightMoonGhost,
        Mesh2d(ghost_mesh),
        MeshMaterial2d(ghost_mat),
        Transform::from_xyz(0.0, 0.0, -5.0),
        Visibility::Hidden,
    ));
}

/// Half-size of the square quad that covers a body disc plus its atmosphere halo.
fn body_quad_half_span(body: &kepler_core::CelestialBody) -> f32 {
    let atmo_pad = body
        .atmosphere
        .map_or(body.radius_m * 0.006 + 2_000.0, |a| a.max_altitude_m * 1.5);
    ((body.radius_m + atmo_pad) * 1.06) as f32
}

fn spawn_celestial_quads(
    commands: &mut Commands<'_, '_>,
    world: &SimWorld,
    assets: &mut FlightAssets<'_>,
) {
    let sun_dir = world.sun.map_or(Vec2::new(-1.0, 0.0), |s| {
        let d = s.pos_world.normalize_or_zero();
        Vec2::new(d.x as f32, d.y as f32)
    });
    let sun_lum = world.sun.map_or(20.0, |s| s.luminance);

    for body in &world.bodies {
        let quad_mesh = assets.meshes.add(Rectangle::new(1.0, 1.0));
        let (surface_color, atmo_color, scale_h, max_atmo, z, lut_handle, rayleigh_beta, mie_beta) =
            if let Some(atmo) = body.atmosphere {
                let sh = atmo.scale_height_m;
                let ma = atmo.max_altitude_m;
                let h_scale = (8_500.0 / sh.max(500.0)).clamp(0.5, 2.0);
                let r_beta = [5.8e-6 * h_scale, 13.5e-6 * h_scale, 33.1e-6 * h_scale];
                let m_beta = 21.0e-6 * h_scale;
                let lut = assets.images.add(build_transmittance_lut_image(
                    body.radius_m,
                    ma,
                    sh,
                    sh * 0.16,
                    r_beta,
                    m_beta,
                ));
                (
                    Vec4::new(0.06, 0.19, 0.40, 1.0),
                    Vec4::new(0.26, 0.60, 1.00, 1.0),
                    sh as f32,
                    ma as f32,
                    -10.0,
                    lut,
                    r_beta,
                    m_beta,
                )
            } else {
                let lut = assets.images.add(build_airless_lut_image());
                (
                    Vec4::new(0.38, 0.40, 0.44, 1.0),
                    Vec4::new(0.76, 0.80, 0.88, 1.0),
                    1.0,
                    0.0,
                    -9.5,
                    lut,
                    [0.0; 3],
                    0.0,
                )
            };

        let mat = assets.atmo_mats.add(AtmosphereMaterial {
            planet_params: Vec4::new(0.0, body.radius_m as f32, 0.0, body.radius_m as f32),
            atmo_params: Vec4::new(scale_h, max_atmo, 0.0, 100.0),
            surface_color,
            atmo_color,
            sun_and_detail: Vec4::new(sun_dir.x, sun_dir.y, body.id as f32, sun_lum),
            rayleigh_beta_h: Vec4::new(
                rayleigh_beta[0] as f32,
                rayleigh_beta[1] as f32,
                rayleigh_beta[2] as f32,
                scale_h,
            ),
            mie_params: Vec4::new(mie_beta as f32, 0.76, scale_h * 0.16, 1.0),
            transmittance_lut: lut_handle,
        });
        let half_span = body_quad_half_span(body);
        commands.spawn((
            FlightEntity,
            FlightBodyQuad { body_id: body.id },
            Mesh2d(quad_mesh),
            MeshMaterial2d(mat),
            Transform::from_xyz(0.0, 0.0, z).with_scale(Vec3::new(
                half_span * 2.0,
                half_span * 2.0,
                1.0,
            )),
        ));
    }
}

#[allow(clippy::too_many_lines)]
fn spawn_vessel_visuals(
    commands: &mut Commands<'_, '_>,
    vessel: &Vessel,
    catalog: &LivePartCatalog,
    origin: FloatingOrigin,
    assets: &mut FlightAssets<'_>,
) {
    for part in &vessel.parts {
        let style = catalog
            .visuals
            .get(&part.spec.id)
            .copied()
            .unwrap_or_default();
        let mesh = assets
            .meshes
            .add(build_part_mesh(&part.spec.shape, part.mirrored));
        let sz = part.spec.shape.bounding_size();

        let fuel_cap = part.spec.fuel_capacity_kg();
        let fuel_frac = if fuel_cap > 0.0 {
            (part.fuel_kg / fuel_cap) as f32
        } else {
            1.0
        };
        let abl_cap = match part.spec.kind {
            PartKind::HeatShield(hs) => hs.ablator_kg,
            _ => 0.0,
        };
        let abl_frac = if abl_cap > 0.0 {
            (part.ablator_kg / abl_cap) as f32
        } else {
            1.0
        };
        let mut part_mat = PartMaterial::for_part(&part.spec, style, false);
        part_mat.flags.z = fuel_frac;
        part_mat.thermal.y = abl_frac;
        let mat = assets.part_mats.add(part_mat);
        let world_p = vessel.part_world_pos(part);
        let pos_2d = world_to_render_vec2(world_p, origin);
        let angle = (vessel.angle + part.local_rot) as f32;

        commands.spawn((
            FlightEntity,
            FlightPartVisual {
                vessel_id: vessel.id,
                instance_id: part.instance_id,
                fuel_cap_kg: fuel_cap,
                ablator_cap_kg: abl_cap,
                max_temp_k: part.spec.max_temp_k,
            },
            Mesh2d(mesh),
            MeshMaterial2d(mat),
            Transform::from_xyz(
                pos_2d.x,
                pos_2d.y,
                if vessel.is_debris { -1.0 } else { 0.0 },
            )
            .with_rotation(Quat::from_rotation_z(angle)),
        ));

        if matches!(
            part.spec.kind,
            PartKind::Engine(_) | PartKind::SolidBooster(_)
        ) {
            let bell_w = sz.x as f32 * 0.92;
            let plume_len = bell_w * 4.8;
            let nozzle_offset_y = -(sz.y as f32) * 0.48;
            let plume_mesh = assets.meshes.add(build_plume_quad(bell_w, plume_len));
            let outer_col = if matches!(part.spec.kind, PartKind::SolidBooster(_)) {
                Vec4::new(1.0, 0.65, 0.20, 1.0)
            } else {
                Vec4::new(1.0, 0.45, 0.10, 1.0)
            };
            let plume_mat = assets.plume_mats.add(PlumeMaterial {
                params: Vec4::new(0.0, 0.0, 1.0, part.instance_id as f32),
                core_color: Vec4::new(0.96, 0.98, 1.0, 1.0),
                outer_color: outer_col,
            });
            commands.spawn((
                FlightEntity,
                FlightPlumeVisual {
                    vessel_id: vessel.id,
                    instance_id: part.instance_id,
                    nozzle_offset_y,
                },
                Mesh2d(plume_mesh),
                MeshMaterial2d(plume_mat),
                Transform::from_xyz(pos_2d.x, pos_2d.y, 1.0)
                    .with_rotation(Quat::from_rotation_z(angle)),
            ));
        }

        if matches!(part.spec.kind, PartKind::Parachute(_)) {
            let canopy_mesh = assets.meshes.add(build_deployed_chute_mesh(5.2, 4.6));
            let mut canopy_mat_val = PartMaterial::flat_fx(Vec4::new(0.96, 0.42, 0.18, 0.94), 1.5);
            canopy_mat_val.accent_color = Vec4::new(1.00, 0.94, 0.78, 1.0);
            canopy_mat_val.thermal = Vec4::new(0.0, 1.0, 13.0, 0.0);
            let canopy_mat = assets.part_mats.add(canopy_mat_val);
            commands.spawn((
                FlightEntity,
                FlightChuteVisual {
                    vessel_id: vessel.id,
                    instance_id: part.instance_id,
                },
                Mesh2d(canopy_mesh),
                MeshMaterial2d(canopy_mat),
                Transform::from_xyz(pos_2d.x, pos_2d.y, 1.5)
                    .with_rotation(Quat::from_rotation_z(angle)),
                Visibility::Hidden,
            ));
        }

        // Per-part reentry plasma shell coupled to heat_flux_w_m2, shield_occlusion, and eff_area_m2
        let part_w = sz.x as f32;
        let part_h = sz.y as f32;
        let reentry_w = (part_w * 2.5).clamp(2.2, 7.5);
        let reentry_l = (part_h * 1.6).clamp(2.8, 9.0);
        let reentry_mesh = assets.meshes.add(build_reentry_quad(reentry_w, reentry_l));
        let reentry_mat = assets.reentry_mats.add(ReentryMaterial {
            params: Vec4::ZERO,
            flow_and_size: Vec4::new(0.0, -1.0, part_w, part_h),
            plasma_color: Vec4::new(1.5, 1.3, 0.9, 1.0),
            wake_color: Vec4::new(0.9, 0.25, 0.05, 1.0),
        });
        commands.spawn((
            FlightEntity,
            FlightReentryVisual {
                vessel_id: vessel.id,
                instance_id: part.instance_id,
                width_m: part_w,
                height_m: part_h,
            },
            Mesh2d(reentry_mesh),
            MeshMaterial2d(reentry_mat),
            Transform::from_xyz(pos_2d.x, pos_2d.y, 2.0),
        ));
    }
}

#[allow(clippy::too_many_lines)]
fn step_flight_controls_and_physics(
    mut commands: Commands<'_, '_>,
    mut ctx: FlightStepContext<'_>,
    mut flight: ResMut<'_, FlightSimState>,
    mut part_mats: ResMut<'_, Assets<PartMaterial>>,
    mut settings: ResMut<'_, AppSettings>,
    rcs_button_q: Query<'_, '_, (&crate::flight_hud::RcsTranslationButton, Has<Pressed>)>,
    steer_button_q: Query<'_, '_, (&crate::flight_hud::SteerButton, Has<Pressed>)>,
) {
    let time = &ctx.time;
    let keys = &ctx.keys;
    let active_bp = &ctx.active_bp;
    let catalog = &ctx.catalog;
    let launch_system = &ctx.launch_system;
    let clock = &mut ctx.clock;
    let origin = &mut ctx.origin;
    let focus = &mut ctx.focus;

    if flight.request_revert_pad {
        flight.request_revert_pad = false;
        let new_world = match **launch_system {
            ActiveLaunchSystem::EarthMoon => {
                SimWorld::with_earth_moon_vessel(&active_bp.blueprint, &catalog.sim_catalog)
            }
            ActiveLaunchSystem::KeplerMoon => {
                SimWorld::with_kepler_system_vessel(&active_bp.blueprint, &catalog.sim_catalog)
            }
        };
        if let Ok(new_world) = new_world {
            flight.world = new_world;
            flight.throttle = 1.0;
            flight.sas_enabled = true;
            flight.sas_mode = SasMode::Stability;
            flight.rcs_enabled = false;
            flight.maneuver = ManeuverPlan::default();
            flight.recovered_summary = false;
            flight.max_altitude_m = 0.0;
            flight.max_speed_m_s = 0.0;
            flight.max_temp_k = 293.15;
            flight.mission_elapsed_s = 0.0;
            flight.mission_phase = 5;
            flight.mission_feedback = String::from("Reverted to launchpad");
            flight.mission_feedback_timer_s = 5.0;
            flight.staging_count = 0;
            flight.needs_visual_rebuild = true;
            flight.status_banner = String::from("Reverted to launchpad.");
            if let Some(v) = flight.world.active_vessel() {
                origin.origin_m = v.pos;
            }
        }
        return;
    }

    if keys.just_pressed(KeyCode::Escape) {
        flight.pause_menu_open = !flight.pause_menu_open;
        return;
    }
    if keys.just_pressed(KeyCode::Slash) {
        flight.show_controls_help = !flight.show_controls_help;
    }
    if keys.just_pressed(KeyCode::F3) {
        flight.debug_overlay_mode = (flight.debug_overlay_mode + 1) % 3;
        flight.status_banner = match flight.debug_overlay_mode {
            1 => String::from("Debug overlay: Part Temperature (K) ramp [F3]"),
            2 => String::from("Debug overlay: Effective Drag Area (m^2) [F3]"),
            _ => String::from("Debug overlay: Off [F3]"),
        };
    }
    if keys.just_pressed(KeyCode::F2) {
        flight.show_on_screen_controls = !flight.show_on_screen_controls;
        settings.show_on_screen_controls = flight.show_on_screen_controls;
        if let Err(err) = crate::save_io::save_settings(
            settings.borderless_fullscreen,
            settings.show_tutorial,
            settings.show_on_screen_controls,
            settings.custom_window_bar,
        ) {
            warn!("Could not save on-screen control preference: {err}");
        }
    }

    if flight.pause_menu_open || flight.recovered_summary {
        return;
    }

    let dt_real = f64::from(time.delta_secs()).min(0.05);

    if let Some(t) = flight.throttle_override.take() {
        flight.throttle = t;
    }
    if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ArrowUp) {
        flight.throttle = (flight.throttle + 0.65 * dt_real).min(1.0);
    }
    if keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ArrowDown) {
        flight.throttle = (flight.throttle - 0.65 * dt_real).max(0.0);
    }
    if keys.just_pressed(KeyCode::KeyZ) {
        flight.throttle = 1.0;
    }
    if keys.just_pressed(KeyCode::KeyX) {
        flight.throttle = 0.0;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        flight.sas_enabled = !flight.sas_enabled;
    }
    if keys.just_pressed(KeyCode::KeyB) {
        flight.sas_mode = flight.sas_mode.next();
        flight.sas_enabled = true;
        flight.status_banner = format!("SAS mode: {}", flight.sas_mode.label());
    }
    if keys.just_pressed(KeyCode::KeyR) {
        flight.rcs_enabled = !flight.rcs_enabled;
        flight.status_banner = if flight.rcs_enabled {
            String::from("RCS ARMED ([H/N] Fore/Aft, [Q/E] Lateral)")
        } else {
            String::from("RCS OFF")
        };
    }

    if (keys.just_pressed(KeyCode::BracketRight) || keys.just_pressed(KeyCode::BracketLeft))
        && let Some(id) = flight.world.cycle_active_vessel()
        && let Some((ctrl, name)) = flight
            .world
            .active_vessel()
            .map(|v| (v.control, v.name.clone()))
    {
        flight.throttle = ctrl.throttle;
        flight.sas_enabled = ctrl.sas_enabled;
        flight.sas_mode = ctrl.sas_mode;
        flight.rcs_enabled = ctrl.rcs_enabled;
        flight.status_banner = format!("Focused {name} (#{id})");
        focus.target = CameraFocusTarget::ActiveVessel;
    }

    let physical_only = flight.world.requires_physical_warp();
    clock.physical_capped = physical_only;
    if keys.just_pressed(KeyCode::Period) {
        let cap = if physical_only {
            PHYSICAL_WARP_MAX_INDEX
        } else {
            TIME_WARP_LEVELS.len() - 1
        };
        clock.warp_index = (clock.warp_index + 1).min(cap);
    }
    if keys.just_pressed(KeyCode::Comma) {
        clock.warp_index = clock.warp_index.saturating_sub(1);
    }
    if physical_only && clock.warp_index > PHYSICAL_WARP_MAX_INDEX {
        clock.warp_index = PHYSICAL_WARP_MAX_INDEX;
    }
    if keys.just_pressed(KeyCode::KeyP) {
        clock.paused = !clock.paused;
    }

    if keys.just_pressed(KeyCode::KeyG) {
        crate::flight_hud::arm_parachutes_for_descent(&mut flight);
    }

    if keys.just_pressed(KeyCode::KeyM)
        && let Some(v) = flight.world.active_vessel()
        && let Some(est) = compute_hohmann_transfer(&flight.world.bodies, v.pos, v.vel, 1)
    {
        flight.maneuver = ManeuverPlan {
            enabled: true,
            lead_time_s: est.lead_time_until_window_s,
            prograde_dv_m_s: est.dv1_m_s,
            radial_dv_m_s: 0.0,
        };
        flight.status_banner = String::from("Planned Hohmann TLI maneuver to Moon.");
    }
    if keys.just_pressed(KeyCode::KeyV) {
        flight.maneuver.enabled = false;
        if flight.sas_mode == SasMode::Maneuver {
            flight.sas_mode = SasMode::Stability;
        }
        flight.status_banner = String::from("Cleared maneuver plan.");
    }
    if flight.maneuver.enabled {
        if keys.pressed(KeyCode::KeyU) {
            flight.maneuver.prograde_dv_m_s += 30.0 * dt_real;
        }
        if keys.pressed(KeyCode::KeyJ) {
            flight.maneuver.prograde_dv_m_s -= 30.0 * dt_real;
        }
        if keys.pressed(KeyCode::KeyO) {
            flight.maneuver.radial_dv_m_s += 25.0 * dt_real;
        }
        if keys.pressed(KeyCode::KeyL) {
            flight.maneuver.radial_dv_m_s -= 25.0 * dt_real;
        }
        if keys.pressed(KeyCode::KeyI) {
            flight.maneuver.lead_time_s += 120.0 * dt_real;
        }
        if keys.pressed(KeyCode::KeyK) {
            flight.maneuver.lead_time_s = (flight.maneuver.lead_time_s - 120.0 * dt_real).max(0.0);
        }
    }

    if keys.just_pressed(KeyCode::F5) {
        match save_quicksave(&flight.world, flight.maneuver) {
            Ok(path) => {
                flight.status_banner = format!("Quicksaved to {}", path.display());
            }
            Err(err) => flight.status_banner = err,
        }
        return;
    }
    for (key, slot) in [(KeyCode::F6, 1), (KeyCode::F7, 2), (KeyCode::F8, 3)] {
        if keys.just_pressed(key) {
            match save_quicksave_slot(slot, &flight.world, flight.maneuver) {
                Ok(path) => flight.status_banner = format!("Saved slot {slot}: {}", path.display()),
                Err(err) => flight.status_banner = err,
            }
            return;
        }
    }
    if keys.just_pressed(KeyCode::F9) {
        match load_quicksave_slot(1).or_else(|_| load_quicksave()) {
            Ok((loaded, plan)) => {
                flight.world = loaded;
                flight.maneuver = plan;
                if let Some((ctrl, pos)) = flight.world.active_vessel().map(|v| (v.control, v.pos))
                {
                    flight.throttle = ctrl.throttle;
                    flight.sas_enabled = ctrl.sas_enabled;
                    flight.sas_mode = ctrl.sas_mode;
                    flight.rcs_enabled = ctrl.rcs_enabled;
                    origin.origin_m = pos;
                }
                flight.needs_visual_rebuild = true;
                flight.pred_tick = PREDICTION_REFRESH_FRAMES;
                flight.status_banner = String::from("Loaded bit-exact save slot 1.");
            }
            Err(err) => flight.status_banner = err,
        }
        return;
    }
    if keys.just_pressed(KeyCode::F10) {
        match load_quicksave_slot(2) {
            Ok((loaded, plan)) => {
                flight.world = loaded;
                flight.maneuver = plan;
                if let Some((ctrl, pos)) = flight.world.active_vessel().map(|v| (v.control, v.pos))
                {
                    flight.throttle = ctrl.throttle;
                    flight.sas_enabled = ctrl.sas_enabled;
                    flight.sas_mode = ctrl.sas_mode;
                    flight.rcs_enabled = ctrl.rcs_enabled;
                    origin.origin_m = pos;
                }
                flight.needs_visual_rebuild = true;
                flight.pred_tick = PREDICTION_REFRESH_FRAMES;
                flight.status_banner = String::from("Loaded bit-exact save slot 2.");
            }
            Err(err) => flight.status_banner = err,
        }
        return;
    }

    let mut steer = 0.0;
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        steer += 1.0;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        steer -= 1.0;
    }
    for (button, pressed) in &steer_button_q {
        if pressed {
            steer += button.0;
        }
    }
    steer = steer.clamp(-1.0, 1.0);
    if steer != 0.0 && flight.sas_enabled {
        flight.sas_enabled = false;
        flight.status_banner = String::from("Manual steering; SAS released.");
    }

    let mut rcs_trans = DVec2::ZERO;
    if keys.pressed(KeyCode::KeyH) {
        rcs_trans.y += 1.0;
    }
    if keys.pressed(KeyCode::KeyN) {
        rcs_trans.y -= 1.0;
    }
    if keys.pressed(KeyCode::KeyQ) {
        rcs_trans.x -= 1.0;
    }
    if keys.pressed(KeyCode::KeyE) {
        rcs_trans.x += 1.0;
    }
    for (button, pressed) in &rcs_button_q {
        if pressed {
            rcs_trans += button.0;
        }
    }
    rcs_trans = rcs_trans.normalize_or_zero();

    let stage_clicked = flight.stage_requested;
    flight.stage_requested = false;
    let stage_input = keys.just_pressed(KeyCode::Space) || stage_clicked;
    if stage_input && clock.warp_factor() < 1.0 {
        flight.status_banner = String::from("Cannot stage while paused.");
    } else if stage_input && let Some(outcome) = flight.world.trigger_active_stage() {
        flight.staging_count += 1;
        flight.status_banner = format!(
            "Stage {} fired ({} eng, {} sep, {} chute).",
            outcome.fired_stage + 1,
            outcome.ignited_engines,
            outcome.fired_decouplers,
            outcome.armed_chutes
        );
        if outcome.fired_decouplers > 0
            && let Some(v) = flight.world.active_vessel()
        {
            ctx.audio_cues.cues.push(AudioCue::StageSeparation);
            spawn_burst_ring_and_sparks(
                &mut commands,
                &ctx.fx_cache,
                &mut part_mats,
                BurstSpec {
                    world_pos: v.pos,
                    base_vel: v.vel,
                    color: Vec4::new(1.0, 0.82, 0.35, 0.92),
                    count: 10,
                    seed: flight.world.next_vessel_id,
                },
            );
        }
    }

    let throttle = flight.throttle;
    let sas_enabled = flight.sas_enabled;
    let sas_mode = flight.sas_mode;
    let rcs_enabled = flight.rcs_enabled;
    if let Some(active) = flight.world.active_vessel_mut() {
        active.control.throttle = throttle;
        active.control.steer = steer;
        active.control.sas_enabled = sas_enabled;
        active.control.sas_mode = sas_mode;
        active.control.rcs_enabled = rcs_enabled;
        active.control.rcs_translate = rcs_trans;
    }

    if flight.maneuver.enabled && flight.maneuver.lead_time_s <= 15.0 && clock.warp_index > 0 {
        clock.warp_index = 0;
        flight.status_banner = String::from("Auto-dropped warp for maneuver node!");
    }

    let sim_dt = dt_real * clock.warp_factor();
    if sim_dt > 0.0 {
        let plan_opt = flight.maneuver.enabled.then_some(flight.maneuver);
        let events = flight.world.step_with_events(sim_dt, plan_opt);
        for ev in events {
            match ev {
                SimStepEvent::PartDestroyed { world_pos, thermal } => {
                    ctx.audio_cues
                        .cues
                        .push(AudioCue::PartDestroyed { thermal });
                    spawn_burst_ring_and_sparks(
                        &mut commands,
                        &ctx.fx_cache,
                        &mut part_mats,
                        BurstSpec {
                            world_pos,
                            base_vel: DVec2::ZERO,
                            color: Vec4::new(1.0, 0.42, 0.14, 0.95),
                            count: 12,
                            seed: (flight.world.time_s * 100.0) as u64,
                        },
                    );
                }
                SimStepEvent::VesselCrashed { world_pos } => {
                    ctx.audio_cues.cues.push(AudioCue::VesselCrashed);
                    spawn_burst_ring_and_sparks(
                        &mut commands,
                        &ctx.fx_cache,
                        &mut part_mats,
                        BurstSpec {
                            world_pos,
                            base_vel: DVec2::ZERO,
                            color: Vec4::new(1.0, 0.25, 0.12, 1.0),
                            count: 24,
                            seed: (flight.world.time_s * 1000.0) as u64,
                        },
                    );
                }
                SimStepEvent::Touchdown {
                    world_pos,
                    speed_m_s,
                } => {
                    ctx.audio_cues.cues.push(AudioCue::Touchdown { speed_m_s });
                    spawn_burst_ring_and_sparks(
                        &mut commands,
                        &ctx.fx_cache,
                        &mut part_mats,
                        BurstSpec {
                            world_pos,
                            base_vel: DVec2::ZERO,
                            color: Vec4::new(0.80, 0.78, 0.72, 0.65),
                            count: 10,
                            seed: (flight.world.time_s * 50.0) as u64,
                        },
                    );
                }
                SimStepEvent::ChuteDeployed { .. } => {
                    ctx.audio_cues.cues.push(AudioCue::ChuteDeploy);
                }
            }
        }
        if flight.maneuver.enabled {
            flight.maneuver.lead_time_s = (flight.maneuver.lead_time_s - sim_dt).max(0.0);
        }
        // Mission time only runs once the craft has actually left its body (relative motion,
        // not barycentric world velocity, so sitting on the pad never counts).
        let vessel_active = flight
            .world
            .active_vessel()
            .is_some_and(|v| !v.landed && !v.crashed);
        if vessel_active {
            flight.mission_elapsed_s += sim_dt;
        }
    }

    if let Some((v_id, peak_t)) = flight
        .world
        .active_vessel()
        .map(|v| (v.id, v.peak_temperature_k()))
    {
        flight.max_temp_k = flight.max_temp_k.max(peak_t);
        if let Some(el) = flight.world.vessel_orbit_elements(v_id) {
            flight.max_altitude_m = flight.max_altitude_m.max(el.altitude_m);
            flight.max_speed_m_s = flight.max_speed_m_s.max(el.speed_m_s);
        }
    }

    if let Some(vessel) = flight.world.active_vessel() {
        let elements = flight
            .world
            .active_vessel_id
            .and_then(|id| flight.world.vessel_orbit_elements(id));
        let nearest_atmosphere = flight
            .world
            .bodies
            .iter()
            .filter_map(|body| {
                let atmosphere = body.atmosphere?;
                let altitude_m = vessel.pos.distance(body.pos) - body.radius_m;
                let relative_velocity = vessel.vel - body.vel;
                let radial_m_s = (vessel.pos - body.pos)
                    .normalize_or_zero()
                    .dot(relative_velocity);
                Some((altitude_m, atmosphere.max_altitude_m, radial_m_s))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));

        let phase = if let Some((altitude_m, top_m, radial_m_s)) = nearest_atmosphere {
            mission_phase_from_state(
                vessel.landed,
                altitude_m,
                Some(top_m),
                radial_m_s,
                elements.is_some_and(|e| e.bound),
                elements.map_or(1.0, |e| e.eccentricity),
                elements.map_or(f64::NEG_INFINITY, |e| e.periapsis_alt_m),
                elements.map_or(f64::NEG_INFINITY, |e| e.apoapsis_alt_m),
                flight.mission_phase,
            )
        } else {
            mission_phase_from_state(
                vessel.landed,
                0.0,
                None,
                vessel.vel.length(),
                elements.is_some_and(|e| e.bound),
                elements.map_or(1.0, |e| e.eccentricity),
                elements.map_or(f64::NEG_INFINITY, |e| e.periapsis_alt_m),
                elements.map_or(f64::NEG_INFINITY, |e| e.apoapsis_alt_m),
                flight.mission_phase,
            )
        };
        if phase != flight.mission_phase {
            let message = match phase {
                1 => "Atmospheric ascent",
                2 => "Stable orbit achieved",
                3 => "Leaving atmosphere",
                4 => "Atmospheric entry",
                5 => "Touchdown",
                _ => "Launchpad",
            };
            flight.mission_feedback = String::from(message);
            flight.mission_feedback_timer_s = 5.0;
            flight.mission_phase = phase;
        }
    }
    if flight.mission_feedback_timer_s > 0.0 {
        flight.mission_feedback_timer_s = (flight.mission_feedback_timer_s - dt_real).max(0.0);
        if flight.mission_feedback_timer_s == 0.0 {
            flight.mission_feedback.clear();
        }
    }

    flight.transfer_est = flight.world.active_vessel().and_then(|v| {
        if v.landed || v.crashed || v.vel.length_squared() <= 0.25 {
            None
        } else {
            compute_hohmann_transfer(&flight.world.bodies, v.pos, v.vel, 1)
        }
    });

    flight.pred_tick += 1;
    if flight.pred_tick >= PREDICTION_REFRESH_FRAMES || flight.maneuver.enabled {
        flight.pred_tick = 0;
        let plan_opt = flight.maneuver.enabled.then_some(flight.maneuver);
        flight.last_prediction = flight.world.active_vessel_id.map_or_default(|id| {
            flight
                .world
                .predict_trajectory_with_plan(id, PredictionOptions::default(), plan_opt)
        });
    }
}

fn sync_or_rebuild_vessel_visuals(
    mut commands: Commands<'_, '_>,
    catalog: Res<'_, LivePartCatalog>,
    origin: Res<'_, FloatingOrigin>,
    mut flight: ResMut<'_, FlightSimState>,
    existing_parts: Query<'_, '_, &FlightPartVisual>,
    all_vessel_vis: VesselDynamicEntityQuery<'_, '_>,
    mut assets: FlightAssets<'_>,
) {
    if flight.needs_visual_rebuild {
        flight.needs_visual_rebuild = false;
        for e in &all_vessel_vis {
            commands.entity(e).despawn();
        }
        for vessel in &flight.world.vessels {
            spawn_vessel_visuals(&mut commands, vessel, &catalog, *origin, &mut assets);
        }
        return;
    }

    let spawned_vessels: HashSet<VesselId> = existing_parts.iter().map(|v| v.vessel_id).collect();
    for vessel in &flight.world.vessels {
        if !spawned_vessels.contains(&vessel.id) {
            spawn_vessel_visuals(&mut commands, vessel, &catalog, *origin, &mut assets);
        }
    }
}

/// Computes unit `(prograde_render, radial_out_render)` axes at `maneuver_world_pos`
/// using the coast trajectory tangent around the node (falling back to circular prograde).
fn maneuver_node_axes(flight: &FlightSimState, mpos: DVec2) -> (Vec2, Vec2) {
    let primary_pos = flight.world.bodies.first().map_or(DVec2::ZERO, |b| b.pos);
    let radial_d = (mpos - primary_pos).normalize_or_zero();
    let radial = Vec2::new(radial_d.x as f32, radial_d.y as f32).normalize_or(Vec2::Y);

    let pts = &flight.last_prediction.points_world;
    if pts.len() >= 2 {
        let mut best_idx = 0_usize;
        let mut best_d2 = f64::INFINITY;
        for (i, &p) in pts.iter().enumerate() {
            let d2 = (p - mpos).length_squared();
            if d2 < best_d2 {
                best_d2 = d2;
                best_idx = i;
            }
        }
        let a = pts[best_idx.saturating_sub(1)];
        let b = pts[(best_idx + 1).min(pts.len() - 1)];
        let tangent = b - a;
        if tangent.length_squared() > 1.0e-4 {
            let t = tangent.normalize_or_zero();
            return (Vec2::new(t.x as f32, t.y as f32), radial);
        }
    }

    let pro_fallback = Vec2::new(-radial.y, radial.x);
    (pro_fallback, radial)
}

fn handle_maneuver_node_drag(
    mut flight: ResMut<'_, FlightSimState>,
    mut drag_state: ResMut<'_, ManeuverDragState>,
    origin: Res<'_, FloatingOrigin>,
    zoom: Res<'_, CameraZoomState>,
    mouse_buttons: Res<'_, ButtonInput<MouseButton>>,
    hover_map: Res<'_, HoverMap>,
    ui_nodes: Query<'_, '_, Option<&'static Pickable>, With<Node>>,
    windows: Query<'_, '_, &'static Window>,
    cam_q: Query<'_, '_, (&'static Camera, &'static GlobalTransform), With<MainCamera>>,
) {
    if !flight.maneuver.enabled || flight.pause_menu_open || flight.recovered_summary {
        drag_state.active_axis = None;
        return;
    }
    let Some(mpos) = flight.last_prediction.maneuver_world_pos else {
        drag_state.active_axis = None;
        return;
    };
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(cursor_px) = window.cursor_position() else {
        return;
    };
    let Ok((camera, cam_xform)) = cam_q.single() else {
        return;
    };
    let Ok(cursor_world) = camera.viewport_to_world_2d(cam_xform, cursor_px) else {
        return;
    };

    let ortho_scale = zoom.log_scale.exp();
    let mp = world_to_render_vec2(mpos, *origin);
    let (pro_dir, rad_dir) = maneuver_node_axes(&flight, mpos);
    let px_per_dv = 0.14_f32;
    let base_len = 26.0 * ortho_scale;
    let pro_len =
        base_len + (flight.maneuver.prograde_dv_m_s.max(0.0) as f32) * px_per_dv * ortho_scale;
    let retro_len =
        base_len + ((-flight.maneuver.prograde_dv_m_s).max(0.0) as f32) * px_per_dv * ortho_scale;
    let rad_len = base_len + (flight.maneuver.radial_dv_m_s.abs() as f32) * px_per_dv * ortho_scale;

    if mouse_buttons.just_pressed(MouseButton::Left)
        && !is_pointer_over_interactive_ui(&hover_map, &ui_nodes)
    {
        let hit_r = 18.0 * ortho_scale;
        let pro_tip = mp + pro_dir * pro_len;
        let retro_tip = mp - pro_dir * retro_len;
        let rad_tip = mp + rad_dir * rad_len;

        let d_pro = cursor_world.distance(pro_tip);
        let d_retro = cursor_world.distance(retro_tip);
        let d_rad = cursor_world.distance(rad_tip);
        let min_d = d_pro.min(d_retro).min(d_rad);
        if min_d <= hit_r {
            drag_state.active_axis = if (min_d - d_pro).abs() < 1.0e-4 {
                Some(ManeuverHandleAxis::Prograde)
            } else if (min_d - d_retro).abs() < 1.0e-4 {
                Some(ManeuverHandleAxis::Retrograde)
            } else {
                Some(ManeuverHandleAxis::RadialOut)
            };
        }
    }

    if mouse_buttons.pressed(MouseButton::Left)
        && let Some(axis) = drag_state.active_axis
    {
        let delta = cursor_world - mp;
        match axis {
            ManeuverHandleAxis::Prograde => {
                let proj = delta.dot(pro_dir) / ortho_scale.max(1.0e-5);
                let dv = ((proj - 26.0) / px_per_dv).clamp(-2_500.0, 2_500.0);
                flight.maneuver.prograde_dv_m_s = f64::from(dv);
            }
            ManeuverHandleAxis::Retrograde => {
                let proj = delta.dot(-pro_dir) / ortho_scale.max(1.0e-5);
                let dv = -((proj - 26.0) / px_per_dv).clamp(-2_500.0, 2_500.0);
                flight.maneuver.prograde_dv_m_s = f64::from(dv);
            }
            ManeuverHandleAxis::RadialOut => {
                let proj = delta.dot(rad_dir) / ortho_scale.max(1.0e-5);
                let dv = ((proj.abs() - 26.0).max(0.0) * proj.signum() / px_per_dv)
                    .clamp(-1_500.0, 1_500.0);
                flight.maneuver.radial_dv_m_s = f64::from(dv);
            }
        }
    } else if !mouse_buttons.pressed(MouseButton::Left) {
        drag_state.active_axis = None;
    }
}

#[allow(clippy::too_many_lines)]
fn sync_flight_visuals_and_hud(
    state: FlightReadState<'_, '_>,
    mut origin: ResMut<'_, FloatingOrigin>,
    mut commands: Commands<'_, '_>,
    mut gizmos: Gizmos<'_, '_>,
    mut assets: FlightAssets<'_>,
    mut queries: FlightRenderQueries<'_, '_>,
    hud_ctx: (HudSyncQueries<'_, '_>, BadgeQuery<'_, '_>),
) {
    let (hud_queries, badge_q) = hud_ctx;

    match state.focus.target {
        CameraFocusTarget::ActiveVessel => {
            if let Some(active) = state.flight.world.active_vessel() {
                origin.origin_m = active.pos + state.zoom.flight_pan_m;
            }
        }
        CameraFocusTarget::Body(id) => {
            if let Some(body) = state.flight.world.bodies.iter().find(|b| b.id == id) {
                origin.origin_m = body.pos + state.zoom.flight_pan_m;
            }
        }
    }

    let elapsed = state.time.elapsed_secs();
    let ortho_scale = state.zoom.log_scale.exp();
    // Orthographic scale is metres per pixel, so the visible half-height is scale * height / 2.
    let view_half_m = ortho_scale * state.windows.single().map_or(1030.0_f32, Window::height) * 0.5;
    let sun_opt = state.flight.world.sun;
    let sun_lum = sun_opt.map_or(20.0, |s| s.luminance);
    let sun_rgb = sun_opt.map_or([1.0, 0.96, 0.90], |s| s.color_rgb);

    for (b_quad, mut tf, mat_handle) in &mut queries.body_q {
        let Some(body) = state
            .flight
            .world
            .bodies
            .iter()
            .find(|b| b.id == b_quad.body_id)
        else {
            continue;
        };
        let body_render = world_to_render_vec2(body.pos, *origin);
        tf.translation.x = body_render.x;
        tf.translation.y = body_render.y;
        let half_span = body_quad_half_span(body);
        tf.scale = Vec3::new(half_span * 2.0, half_span * 2.0, 1.0);

        let u_rel = origin.origin_m - body.pos;
        let r_cam = u_rel.length();
        let h_origin = r_cam - body.radius_m;
        let sun_dir_body = sun_opt.map_or(DVec2::new(-1.0, 0.0), |s| {
            (s.pos_world - body.pos).normalize_or_zero()
        });
        if let Some(mut mat) = assets.atmo_mats.get_mut(&mat_handle.0) {
            mat.planet_params = Vec4::new(
                u_rel.x as f32,
                u_rel.y as f32,
                h_origin as f32,
                body.radius_m as f32,
            );
            let (sh, ma) = body.atmosphere.map_or((1.0_f32, 0.0_f32), |a| {
                (a.scale_height_m as f32, a.max_altitude_m as f32)
            });
            mat.atmo_params = Vec4::new(sh, ma, elapsed, view_half_m);
            mat.sun_and_detail = Vec4::new(
                sun_dir_body.x as f32,
                sun_dir_body.y as f32,
                body.id as f32,
                sun_lum * 0.12,
            );
        }
    }

    let mut part_lookup: HashMap<(VesselId, u64), PartRenderSnapshot> = HashMap::new();
    let mut vessel_pressure_ratio: HashMap<VesselId, f32> = HashMap::new();
    let mut vessel_rel_vel: HashMap<VesselId, Vec2> = HashMap::new();
    let mut vessel_lighting: HashMap<VesselId, (Vec4, [Vec4; 9])> = HashMap::new();

    for vessel in &state.flight.world.vessels {
        let p_ratio = if let Some(primary) = state.flight.world.bodies.first()
            && let Some(atmo) = primary.atmosphere
        {
            let alt = vessel.pos.distance(primary.pos) - primary.radius_m;
            let rho = atmo.density_at(alt);
            (rho / atmo.sea_level_density_kg_m3.max(0.01)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        vessel_pressure_ratio.insert(vessel.id, p_ratio);

        let dom = dominant_body(&state.flight.world.bodies, vessel.pos);
        let dom_vel = dom.map_or(DVec2::ZERO, |b| b.vel);
        let rv = vessel.vel - dom_vel;
        vessel_rel_vel.insert(vessel.id, Vec2::new(rv.x as f32, rv.y as f32));

        let sun_dir_d = sun_opt.map_or(DVec2::new(-1.0, 0.0), |s| {
            (s.pos_world - vessel.pos).normalize_or_zero()
        });
        let sun_vis = sun_opt.map_or(1.0, |s| {
            sun_visibility_bodies(vessel.pos, &state.flight.world.bodies, s.pos_world)
        });
        let planet_dir = dom.map_or(DVec2::new(0.0, -1.0), |b| {
            (b.pos - vessel.pos).normalize_or_zero()
        });
        let (planet_albedo, sky_tint) = if dom.is_some_and(|b| b.atmosphere.is_some()) {
            ([0.24, 0.44, 0.68], [0.22, 0.56, 0.96])
        } else {
            ([0.38, 0.40, 0.44], [0.06, 0.07, 0.10])
        };
        let sh9 = planet_ambient_sh(planet_dir, sun_dir_d, planet_albedo, sky_tint, sun_vis)
            .map(Vec4::from_array);
        let sun_vec4 = Vec4::new(
            sun_dir_d.x as f32,
            sun_dir_d.y as f32,
            0.48,
            (sun_lum * 0.14) * sun_vis,
        );
        vessel_lighting.insert(vessel.id, (sun_vec4, sh9));

        let part_areas = compute_part_aero_areas(vessel, &state.flight.world.bodies);

        for part in &vessel.parts {
            let world_p = vessel.part_world_pos(part);
            let render_p = world_to_render_vec2(world_p, *origin);
            let rot = (vessel.angle + part.local_rot) as f32;
            let throttle = if part.engine_active {
                part.active_throttle as f32
            } else {
                0.0
            };
            let eff_area = part_areas
                .get(&part.instance_id)
                .copied()
                .unwrap_or_else(|| part.spec.shape.bounding_size().x)
                as f32;
            part_lookup.insert(
                (vessel.id, part.instance_id),
                PartRenderSnapshot {
                    pos: render_p,
                    rot,
                    fuel_kg: part.fuel_kg as f32,
                    ablator_kg: part.ablator_kg as f32,
                    throttle,
                    gimbal_rad: part.active_gimbal_rad as f32,
                    temp_k: part.temperature_k as f32,
                    heat_flux_w_m2: part.heat_flux_w_m2 as f32,
                    shield_occlusion: part.shield_occlusion as f32,
                    eff_area_m2: eff_area,
                    chute_deployed: part.chute_deployed,
                },
            );
        }
    }

    for (entity, vis, mut tf, mat_h) in &mut queries.part_q {
        let Some(&snap) = part_lookup.get(&(vis.vessel_id, vis.instance_id)) else {
            commands.entity(entity).despawn();
            continue;
        };
        tf.translation.x = snap.pos.x;
        tf.translation.y = snap.pos.y;
        tf.rotation = Quat::from_rotation_z(snap.rot + snap.gimbal_rad * 0.5);
        if let Some(mut mat) = assets.part_mats.get_mut(&mat_h.0) {
            if vis.fuel_cap_kg > 0.0 {
                mat.flags.z = (snap.fuel_kg / vis.fuel_cap_kg as f32).clamp(0.0, 1.0);
            }
            let heat_ratio =
                ((snap.temp_k - 360.0) / (vis.max_temp_k as f32 - 360.0)).clamp(0.0, 1.0);
            mat.thermal.x = heat_ratio;
            if vis.ablator_cap_kg > 0.0 {
                mat.thermal.y = (snap.ablator_kg / vis.ablator_cap_kg as f32).clamp(0.0, 1.0);
            }
            mat.thermal.w = snap.throttle;
            mat.flags.w = elapsed;
            mat.pbr_params.z = snap.eff_area_m2;
            mat.pbr_params.w = f32::from(state.flight.debug_overlay_mode);
            mat.sun_color = Vec4::new(sun_rgb[0], sun_rgb[1], sun_rgb[2], snap.temp_k);
            mat.orient = Vec4::new(snap.rot.cos(), snap.rot.sin(), 0.0, 0.0);
            if let Some(&(s_dir, sh9)) = vessel_lighting.get(&vis.vessel_id) {
                mat.sun_dir = s_dir;
                mat.ambient_sh = sh9;
            }
        }
    }

    for (entity, vis, mut tf, mat_h) in &mut queries.plume_q {
        let Some(&snap) = part_lookup.get(&(vis.vessel_id, vis.instance_id)) else {
            commands.entity(entity).despawn();
            continue;
        };
        let nozzle_exit =
            snap.pos + Vec2::from_angle(snap.rot).rotate(Vec2::new(0.0, vis.nozzle_offset_y));
        tf.translation.x = nozzle_exit.x;
        tf.translation.y = nozzle_exit.y;
        tf.rotation = Quat::from_rotation_z(snap.rot + snap.gimbal_rad);
        if let Some(mut mat) = assets.plume_mats.get_mut(&mat_h.0) {
            mat.params.x = snap.throttle;
            mat.params.y = elapsed;
            mat.params.z = vessel_pressure_ratio
                .get(&vis.vessel_id)
                .copied()
                .unwrap_or(0.5);
        }
    }

    for (entity, vis, mut tf, mut visibility) in &mut queries.chute_q {
        let Some(&snap) = part_lookup.get(&(vis.vessel_id, vis.instance_id)) else {
            commands.entity(entity).despawn();
            continue;
        };
        if snap.chute_deployed {
            *visibility = Visibility::Visible;
            let vel = vessel_rel_vel
                .get(&vis.vessel_id)
                .copied()
                .unwrap_or(Vec2::Y);
            let up_dir = (-vel).normalize_or_zero();
            let canopy_rot = if up_dir.length_squared() > 0.01 {
                (-up_dir.x).atan2(up_dir.y)
            } else {
                0.0
            };
            tf.translation.x = snap.pos.x;
            tf.translation.y = snap.pos.y;
            tf.rotation = Quat::from_rotation_z(canopy_rot);
        } else {
            *visibility = Visibility::Hidden;
        }
    }

    for (entity, vis, mut tf, mat_h) in &mut queries.reentry_q {
        let Some(&snap) = part_lookup.get(&(vis.vessel_id, vis.instance_id)) else {
            commands.entity(entity).despawn();
            continue;
        };
        let vel = vessel_rel_vel
            .get(&vis.vessel_id)
            .copied()
            .unwrap_or(Vec2::ZERO);
        let flow_dir = vel.normalize_or(Vec2::NEG_Y);
        let vel_ang = if vel.length_squared() > 1.0 {
            (-vel.x).atan2(vel.y)
        } else {
            snap.rot
        };
        tf.translation.x = snap.pos.x;
        tf.translation.y = snap.pos.y;
        tf.rotation = Quat::from_rotation_z(vel_ang);
        if let Some(mut mat) = assets.reentry_mats.get_mut(&mat_h.0) {
            mat.params = Vec4::new(
                snap.heat_flux_w_m2,
                snap.shield_occlusion,
                elapsed,
                snap.eff_area_m2,
            );
            mat.flow_and_size = Vec4::new(flow_dir.x, flow_dir.y, vis.width_m, vis.height_m);
        }
    }

    // Update shader-driven trajectory ribbons (comet highlight + dashed coast)
    let pred = &state.flight.last_prediction;
    // Keep the ribbon ~3 px wide on screen at every zoom level so close-up views do not
    // turn the orbit line into a thick beam behind the vessel.
    let ribbon_hw = (1.6 * ortho_scale).max(0.005);
    for (entity, traj_vis, mesh_h, mut visibility, mat_h) in &mut queries.traj_q {
        let pts = if traj_vis.planned {
            &pred.planned_points_world
        } else {
            &pred.points_world
        };
        if pts.len() >= 2 {
            let new_mesh = build_trajectory_ribbon_mesh(pts, *origin, ribbon_hw);
            let new_handle = assets.meshes.add(new_mesh);
            if let Some(mut mesh_h) = mesh_h {
                let old = std::mem::replace(&mut mesh_h.0, new_handle);
                assets.meshes.remove(old.id());
            } else {
                commands.entity(entity).insert(Mesh2d(new_handle));
            }
            *visibility = Visibility::Visible;
            if let Some(mut mat) = assets.traj_mats.get_mut(&mat_h.0) {
                mat.params.x = elapsed;
            }
        } else {
            *visibility = Visibility::Hidden;
            if let Some(mesh_h) = mesh_h {
                commands.entity(entity).remove::<Mesh2d>();
                assets.meshes.remove(mesh_h.0.id());
            }
        }
    }

    // Update translucent orange Moon ghost mesh
    for (mut tf, mut visibility) in &mut queries.moon_ghost_q {
        if let (Some(ghost_m), Some(moon)) = (
            pred.planned_moon_ghost_pos.or(pred.moon_ghost_pos),
            state.flight.world.bodies.get(1),
        ) && ghost_clear_of_moon(ghost_m, moon)
        {
            let gp = world_to_render_vec2(ghost_m, *origin);
            *visibility = Visibility::Visible;
            tf.translation.x = gp.x;
            tf.translation.y = gp.y;
            tf.scale = Vec3::splat(moon.radius_m as f32);
        } else {
            *visibility = Visibility::Hidden;
        }
    }

    draw_orbital_and_transfer_gizmos(&state.flight, *origin, ortho_scale, &mut gizmos);

    if let Ok(window) = state.windows.single() {
        draw_navball_gizmo(&state.flight, window, ortho_scale, &mut gizmos);
        if let Ok(cam) = state.cam_q.single() {
            update_flight_hud_and_badges(
                &state.flight,
                &state.clock,
                *origin,
                cam,
                window,
                hud_queries,
                badge_q,
            );
        }
    }
}

fn draw_dashed_circle_gizmo(
    center: Vec2,
    radius: f32,
    segments: usize,
    color: Color,
    gizmos: &mut Gizmos<'_, '_>,
) {
    let segs = segments.max(12);
    for i in (0..segs).step_by(2) {
        let a0 = (i as f32 / segs as f32) * core::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * core::f32::consts::TAU;
        let p0 = center + Vec2::new(a0.cos(), a0.sin()) * radius;
        let p1 = center + Vec2::new(a1.cos(), a1.sin()) * radius;
        gizmos.line_2d(p0, p1, color);
    }
}

fn draw_gizmo_arrow(
    start: Vec2,
    end: Vec2,
    head_size: f32,
    color: Color,
    gizmos: &mut Gizmos<'_, '_>,
) {
    gizmos.line_2d(start, end, color);
    let dir = (end - start).normalize_or_zero();
    if dir.length_squared() > 0.01 {
        let perp = Vec2::new(-dir.y, dir.x);
        gizmos.line_2d(
            end,
            end - dir * head_size + perp * (head_size * 0.55),
            color,
        );
        gizmos.line_2d(
            end,
            end - dir * head_size - perp * (head_size * 0.55),
            color,
        );
    }
}

fn draw_orbital_and_transfer_gizmos(
    flight: &FlightSimState,
    origin: FloatingOrigin,
    ortho_scale: f32,
    gizmos: &mut Gizmos<'_, '_>,
) {
    if let (Some(planet), Some(moon)) = (flight.world.bodies.first(), flight.world.bodies.get(1)) {
        let p_pos = world_to_render_vec2(planet.pos, origin);
        let orbit_r = planet.pos.distance(moon.pos) as f32;
        gizmos.circle_2d(p_pos, orbit_r, Color::srgba(0.55, 0.62, 0.78, 0.25));
    }

    let pred = &flight.last_prediction;
    draw_markers(&pred.markers, origin, ortho_scale, gizmos);

    if !pred.planned_points_world.is_empty() {
        draw_markers(&pred.planned_markers, origin, ortho_scale, gizmos);
    }

    if let Some(mpos) = pred.maneuver_world_pos {
        let mp = world_to_render_vec2(mpos, origin);
        let r = (10.0 * ortho_scale).max(0.5);
        gizmos.circle_2d(mp, r, Color::srgb(1.0, 0.45, 0.92));

        // 3-axis maneuver handles: Prograde (green), Retrograde (red), Radial Out (blue)
        // Arrow length scales visibly with delta-v magnitude.
        let (pro_dir, rad_dir) = maneuver_node_axes(flight, mpos);
        let px_per_dv = 0.14_f32;
        let base_len = 26.0 * ortho_scale;
        let head = 7.0 * ortho_scale;
        let pro_len =
            base_len + (flight.maneuver.prograde_dv_m_s.max(0.0) as f32) * px_per_dv * ortho_scale;
        let retro_len = base_len
            + ((-flight.maneuver.prograde_dv_m_s).max(0.0) as f32) * px_per_dv * ortho_scale;
        let rad_len =
            base_len + (flight.maneuver.radial_dv_m_s.abs() as f32) * px_per_dv * ortho_scale;

        let pro_tip = mp + pro_dir * pro_len;
        let retro_tip = mp - pro_dir * retro_len;
        let rad_tip = mp + rad_dir * rad_len;

        let pro_col = Color::srgb(0.25, 0.98, 0.45);
        let retro_col = Color::srgb(1.00, 0.28, 0.26);
        let rad_col = Color::srgb(0.32, 0.70, 1.00);
        draw_gizmo_arrow(mp, pro_tip, head, pro_col, gizmos);
        draw_gizmo_arrow(mp, retro_tip, head, retro_col, gizmos);
        draw_gizmo_arrow(mp, rad_tip, head, rad_col, gizmos);
        gizmos.circle_2d(pro_tip, 4.5 * ortho_scale, pro_col);
        gizmos.circle_2d(retro_tip, 4.5 * ortho_scale, retro_col);
        gizmos.circle_2d(rad_tip, 4.5 * ortho_scale, rad_col);
    }

    if let (Some(ghost_m), Some(planet), Some(moon)) = (
        pred.planned_moon_ghost_pos.or(pred.moon_ghost_pos),
        flight.world.bodies.first(),
        flight.world.bodies.get(1),
    ) && ghost_clear_of_moon(ghost_m, moon)
    {
        let gp = world_to_render_vec2(ghost_m, origin);
        gizmos.circle_2d(
            gp,
            moon.radius_m as f32,
            Color::srgba(1.0, 0.62, 0.20, 0.75),
        );
        let soi_r = moon.soi_radius_around(planet) as f32;
        draw_dashed_circle_gizmo(gp, soi_r, 64, Color::srgba(1.0, 0.68, 0.25, 0.55), gizmos);
    }

    if ortho_scale > 8.0
        && let Some(v) = flight.world.active_vessel()
    {
        let vp = world_to_render_vec2(v.pos, origin);
        let mr = 7.0 * ortho_scale;
        gizmos.circle_2d(vp, mr, Color::srgb(0.38, 0.96, 1.0));
    }
}

/// The encounter ghost marks where the Moon will be at closest approach. When that point
/// overlaps the Moon's current disc, the orange ghost only tints the real Moon, so skip it.
fn ghost_clear_of_moon(ghost_pos: DVec2, moon: &kepler_core::CelestialBody) -> bool {
    (ghost_pos - moon.pos).length() > moon.radius_m
}

fn draw_markers(
    markers: &[kepler_core::ApsisMarker],
    origin: FloatingOrigin,
    ortho_scale: f32,
    gizmos: &mut Gizmos<'_, '_>,
) {
    let marker_radius = (8.0 * ortho_scale).max(0.4);
    for m in markers {
        let p = world_to_render_vec2(m.world_pos, origin);
        let color = match m.kind {
            ApsisKind::Apoapsis => Color::srgb(0.25, 0.98, 0.60),
            ApsisKind::Periapsis => Color::srgb(0.35, 0.72, 1.00),
            ApsisKind::Impact => Color::srgb(1.00, 0.28, 0.24),
            ApsisKind::MoonEncounter => Color::srgb(1.00, 0.85, 0.22),
            ApsisKind::ClosestApproach => Color::srgb(0.95, 0.45, 0.98),
        };
        gizmos.circle_2d(p, marker_radius, color);
        if m.kind == ApsisKind::Impact {
            let crosshair = (marker_radius * 1.8).max(3.0);
            gizmos.circle_2d(p, crosshair, color);
            gizmos.line_2d(p - Vec2::X * crosshair, p + Vec2::X * crosshair, color);
            gizmos.line_2d(p - Vec2::Y * crosshair, p + Vec2::Y * crosshair, color);
        }
    }
}

impl Plugin for FlightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MissionChecklistState>()
            .add_systems(OnEnter(GameMode::Flight), enter_flight)
            .add_systems(OnExit(GameMode::Flight), (exit_flight, cleanup_fx_entities))
            .add_systems(
                Update,
                handle_maneuver_node_drag
                    .before(crate::camera::CameraControlSet)
                    .run_if(in_state(GameMode::Flight)),
            )
            .add_systems(
                Update,
                (
                    style_flight_buttons_on_change,
                    style_flight_buttons_on_release,
                    step_flight_controls_and_physics,
                    sync_or_rebuild_vessel_visuals,
                    sync_flight_visuals_and_hud,
                    update_mission_checklist,
                    crate::flight_hud::sync_throttle_slider,
                    update_environment_and_particles,
                )
                    .chain()
                    .run_if(in_state(GameMode::Flight)),
            );
    }
}

// ---------- EXPORTS

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_altitude_ascent_is_never_leaving_atmosphere() {
        let phase = mission_phase_from_state(
            false,
            9_000.0,
            Some(100_000.0),
            700.0,
            false,
            1.0,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            5,
        );
        assert_eq!(phase, 1);
    }

    #[test]
    fn atmospheric_descent_requires_inward_velocity() {
        let phase = mission_phase_from_state(
            false,
            9_000.0,
            Some(100_000.0),
            -700.0,
            false,
            1.0,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            1,
        );
        assert_eq!(phase, 4);
    }

    #[test]
    fn leaving_atmosphere_requires_crossing_the_top() {
        let phase = mission_phase_from_state(
            false,
            101_000.0,
            Some(100_000.0),
            700.0,
            false,
            1.0,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            1,
        );
        assert_eq!(phase, 3);

        let still_in_atmosphere = mission_phase_from_state(
            false,
            99_000.0,
            Some(100_000.0),
            700.0,
            false,
            1.0,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            1,
        );
        assert_eq!(still_in_atmosphere, 1);
    }
}
