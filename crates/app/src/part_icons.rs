//! @file part_icons.rs
//!
//! @version 1.0.1
//! @author BleckWolf25
//! @license MIT
//!
//! @summary Creates and manages procedural part preview icons and UI icons for the editor and flight HUD
//!
//! @description
//! Procedurally generates part preview icons for the VAB editor and UI icons for the flight HUD. 
//! The part previews are rendered to offscreen textures using a dedicated 2D camera and 
//! orthographic projection, while the UI icons are rasterized from embedded Lucide SVGs.
//!
//! @since 09/12/2026
//! @updated 23/12/2026
// ---------- IMPORTS
use crate::procedural_mesh::build_part_mesh;
use crate::shaders::PartMaterial;
use crate::state::{GameMode, LivePartCatalog};
use bevy::asset::RenderAssetUsages;
use bevy::camera::RenderTarget;
use bevy::camera::ScalingMode;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use kepler_core::PartCategory;
use lucide_static_svg::Icon;
use resvg::tiny_skia::{Pixmap, Transform as SvgTransform};
use resvg::usvg::{Options, Resolvers, Tree};
use std::collections::HashMap;

const PART_PREVIEW_PX: u32 = 112;
const PART_PREVIEW_WORLD_SPAN: f32 = 4.0;
const PART_PREVIEW_MODEL_SPAN: f32 = 3.2;
const UI_ICON_PX: u32 = 32;
const MENU_ART_WIDTH: u32 = 1600;
const MENU_ART_HEIGHT: u32 = 288;
const UI_ICON_COLOR: [f32; 3] = [1.0, 1.0, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiIconKind {
    All,
    Command,
    Propulsion,
    FuelTanks,
    AeroAndThermal,
    Structural,
    Save,
    Load,
    Launch,
    RocketPreset,
    Home,
    Mission,
    SavedFlights,
    Settings,
    ChecklistComplete,
    ChecklistPending,
    WarpSlower,
    WarpFaster,
    Pause,
    Resume,
    Transfer,
    Clear,
    Vessel,
    Focus,
    Help,
    TouchControls,
    Stage,
    Parachute,
    Sas,
    Rcs,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    TurnLeft,
    TurnRight,
    Expand,
    Collapse,
    Flip,
    Copy,
    Crossfeed,
    Delete,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,
}

impl UiIconKind {
    const ALL: [Self; 46] = [
        Self::All,
        Self::Command,
        Self::Propulsion,
        Self::FuelTanks,
        Self::AeroAndThermal,
        Self::Structural,
        Self::Save,
        Self::Load,
        Self::Launch,
        Self::RocketPreset,
        Self::Home,
        Self::Mission,
        Self::SavedFlights,
        Self::Settings,
        Self::ChecklistComplete,
        Self::ChecklistPending,
        Self::WarpSlower,
        Self::WarpFaster,
        Self::Pause,
        Self::Resume,
        Self::Transfer,
        Self::Clear,
        Self::Vessel,
        Self::Focus,
        Self::Help,
        Self::TouchControls,
        Self::Stage,
        Self::Parachute,
        Self::Sas,
        Self::Rcs,
        Self::ArrowUp,
        Self::ArrowDown,
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::TurnLeft,
        Self::TurnRight,
        Self::Expand,
        Self::Collapse,
        Self::Flip,
        Self::Copy,
        Self::Crossfeed,
        Self::Delete,
        Self::WindowMinimize,
        Self::WindowMaximize,
        Self::WindowRestore,
        Self::WindowClose,
    ];

    pub const fn from_category(category: PartCategory) -> Self {
        match category {
            PartCategory::Command => Self::Command,
            PartCategory::Propulsion => Self::Propulsion,
            PartCategory::FuelTanks => Self::FuelTanks,
            PartCategory::AeroAndThermal => Self::AeroAndThermal,
            PartCategory::Structural => Self::Structural,
        }
    }

    const fn lucide(self) -> Icon {
        match self {
            Self::All | Self::Stage => Icon::Layers,
            Self::Command => Icon::Satellite,
            Self::Propulsion => Icon::Flame,
            Self::FuelTanks => Icon::Cylinder,
            Self::AeroAndThermal => Icon::Shield,
            Self::Structural => Icon::Triangle,
            Self::Save => Icon::Save,
            Self::Load | Self::SavedFlights => Icon::FolderOpen,
            Self::Launch | Self::RocketPreset | Self::Vessel => Icon::Rocket,
            Self::Home => Icon::House,
            Self::Mission => Icon::Target,
            Self::Settings => Icon::Settings,
            Self::ChecklistComplete => Icon::CircleCheck,
            Self::ChecklistPending => Icon::Circle,
            Self::WarpSlower => Icon::CircleMinus,
            Self::WarpFaster => Icon::CirclePlus,
            Self::Pause => Icon::Pause,
            Self::Resume => Icon::Play,
            Self::Transfer => Icon::Orbit,
            Self::Clear => Icon::CircleX,
            Self::Focus => Icon::Focus,
            Self::Help => Icon::CircleQuestionMark,
            Self::TouchControls => Icon::Gamepad2,
            Self::Parachute => Icon::Umbrella,
            Self::Sas => Icon::Compass,
            Self::Rcs => Icon::MoveUp,
            Self::ArrowUp => Icon::ArrowUp,
            Self::ArrowDown => Icon::ArrowDown,
            Self::ArrowLeft => Icon::ArrowLeft,
            Self::ArrowRight => Icon::ArrowRight,
            Self::TurnLeft => Icon::RotateCcw,
            Self::TurnRight => Icon::RotateCw,
            Self::Expand => Icon::ChevronDown,
            Self::Collapse => Icon::ChevronUp,
            Self::Flip => Icon::ArrowLeftRight,
            Self::Copy | Self::WindowRestore => Icon::Copy,
            Self::Crossfeed => Icon::Fuel,
            Self::Delete => Icon::Trash,
            Self::WindowMinimize => Icon::Minus,
            Self::WindowMaximize => Icon::Square,
            Self::WindowClose => Icon::X,
        }
    }
}

#[derive(Resource)]
pub struct PartIconRegistry {
    pub part_previews: HashMap<String, Handle<Image>>,
    pub ui_icons: HashMap<UiIconKind, Handle<Image>>,
    pub app_icon: Handle<Image>,
    pub menu_scene: Handle<Image>,
    last_catalog_len: usize,
}

#[derive(Component)]
struct PartPreviewRenderEntity;

#[derive(Component)]
struct PartPreviewModelAssets {
    mesh: Handle<Mesh>,
    material: Handle<PartMaterial>,
}

pub struct PartIconsPlugin;

impl FromWorld for PartIconRegistry {
    fn from_world(world: &mut World) -> Self {
        let catalog = world.resource::<LivePartCatalog>().clone();
        let mut images = world.resource_mut::<Assets<Image>>();
        let menu_scene = images.add(rasterize_menu_scene());
        let app_icon = images.add(app_icon_image());
        let mut registry = Self {
            part_previews: HashMap::new(),
            ui_icons: HashMap::new(),
            app_icon,
            menu_scene,
            last_catalog_len: 0,
        };
        populate_ui_icons(&mut images, &mut registry);
        rebuild_part_previews(&catalog, &mut images, &mut registry);
        registry
    }
}

fn populate_ui_icons(images: &mut Assets<Image>, registry: &mut PartIconRegistry) {
    for kind in UiIconKind::ALL {
        match rasterize_lucide_icon(kind.lucide(), UI_ICON_PX, UI_ICON_COLOR) {
            Ok(image) => {
                registry.ui_icons.insert(kind, images.add(image));
            }
            Err(err) => error!("Could not rasterize Lucide icon {kind:?}: {err}"),
        }
    }
}

fn refresh_part_icons_on_catalog_change(
    mut commands: Commands<'_, '_>,
    catalog: Res<'_, LivePartCatalog>,
    mut images: ResMut<'_, Assets<Image>>,
    mut registry: ResMut<'_, PartIconRegistry>,
    mut meshes: ResMut<'_, Assets<Mesh>>,
    mut materials: ResMut<'_, Assets<PartMaterial>>,
    state: Res<'_, State<GameMode>>,
    render_entities: Query<
        '_,
        '_,
        (Entity, Option<&PartPreviewModelAssets>),
        With<PartPreviewRenderEntity>,
    >,
) {
    if catalog.is_changed() || registry.last_catalog_len != catalog.sim_catalog.len() {
        rebuild_part_previews(&catalog, &mut images, &mut registry);
        if *state.get() == GameMode::Editor {
            despawn_part_preview_scene(
                &mut commands,
                &render_entities,
                &mut meshes,
                &mut materials,
            );
            spawn_part_preview_scene(
                &mut commands,
                &catalog,
                &registry,
                &mut meshes,
                &mut materials,
            );
        }
    }
}

fn rebuild_part_previews(
    catalog: &LivePartCatalog,
    images: &mut Assets<Image>,
    registry: &mut PartIconRegistry,
) {
    registry.part_previews.retain(|part_id, handle| {
        let remains_in_catalog = catalog.sim_catalog.iter().any(|spec| spec.id == *part_id);
        if !remains_in_catalog {
            images.remove(handle.id());
        }
        remains_in_catalog
    });

    registry.last_catalog_len = catalog.sim_catalog.len();
    for spec in catalog.sim_catalog.iter() {
        registry
            .part_previews
            .entry(spec.id.clone())
            .or_insert_with(|| {
                images.add(Image::new_target_texture(
                    PART_PREVIEW_PX,
                    PART_PREVIEW_PX,
                    TextureFormat::Rgba8UnormSrgb,
                    None,
                ))
            });
    }
}

fn setup_part_preview_scene(
    mut commands: Commands<'_, '_>,
    catalog: Res<'_, LivePartCatalog>,
    registry: Res<'_, PartIconRegistry>,
    mut meshes: ResMut<'_, Assets<Mesh>>,
    mut materials: ResMut<'_, Assets<PartMaterial>>,
) {
    spawn_part_preview_scene(
        &mut commands,
        &catalog,
        &registry,
        &mut meshes,
        &mut materials,
    );
}

fn cleanup_part_preview_scene(
    mut commands: Commands<'_, '_>,
    render_entities: Query<
        '_,
        '_,
        (Entity, Option<&PartPreviewModelAssets>),
        With<PartPreviewRenderEntity>,
    >,
    mut meshes: ResMut<'_, Assets<Mesh>>,
    mut materials: ResMut<'_, Assets<PartMaterial>>,
) {
    despawn_part_preview_scene(&mut commands, &render_entities, &mut meshes, &mut materials);
}

fn despawn_part_preview_scene(
    commands: &mut Commands<'_, '_>,
    render_entities: &Query<
        '_,
        '_,
        (Entity, Option<&PartPreviewModelAssets>),
        With<PartPreviewRenderEntity>,
    >,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<PartMaterial>,
) {
    for (entity, assets) in render_entities.iter() {
        if let Some(assets) = assets {
            meshes.remove(assets.mesh.id());
            materials.remove(assets.material.id());
        }
        commands.entity(entity).despawn();
    }
}

fn spawn_part_preview_scene(
    commands: &mut Commands<'_, '_>,
    catalog: &LivePartCatalog,
    registry: &PartIconRegistry,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<PartMaterial>,
) {
    for (layer_index, spec) in catalog.sim_catalog.iter().enumerate() {
        let Some(target) = registry.part_previews.get(&spec.id) else {
            error!("No image target registered for part preview {}", spec.id);
            continue;
        };
        let mesh = build_part_mesh(&spec.shape, false);
        let Some(transform) = part_preview_transform(&mesh) else {
            error!("Could not determine preview bounds for part {}", spec.id);
            continue;
        };
        let mesh = meshes.add(mesh);
        let style = catalog.visuals.get(&spec.id).copied().unwrap_or_default();
        let material = materials.add(PartMaterial::for_part(spec, style, false));
        let layer = RenderLayers::layer(layer_index + 1);

        commands.spawn((
            PartPreviewRenderEntity,
            Camera2d,
            Camera {
                clear_color: ClearColorConfig::Custom(Color::srgba(0.0, 0.0, 0.0, 0.0)),
                ..default()
            },
            RenderTarget::Image(target.clone().into()),
            Projection::Orthographic(OrthographicProjection {
                scaling_mode: ScalingMode::Fixed {
                    width: PART_PREVIEW_WORLD_SPAN,
                    height: PART_PREVIEW_WORLD_SPAN,
                },
                ..OrthographicProjection::default_2d()
            }),
            layer.clone(),
        ));
        commands.spawn((
            PartPreviewRenderEntity,
            PartPreviewModelAssets {
                mesh: mesh.clone(),
                material: material.clone(),
            },
            Mesh2d(mesh),
            MeshMaterial2d(material),
            transform,
            layer,
        ));
    }
}

fn part_preview_transform(mesh: &Mesh) -> Option<Transform> {
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let first = *positions.first()?;
    let (min, max) = positions.iter().skip(1).fold(
        (Vec2::new(first[0], first[1]), Vec2::new(first[0], first[1])),
        |(min, max), position| {
            let point = Vec2::new(position[0], position[1]);
            (min.min(point), max.max(point))
        },
    );
    let bounds = max - min;
    let largest_dimension = bounds.max_element();
    if !largest_dimension.is_finite() || largest_dimension <= f32::EPSILON {
        return None;
    }

    let scale = PART_PREVIEW_MODEL_SPAN / largest_dimension;
    let center = (min + max) * 0.5;
    Some(Transform {
        translation: Vec3::new(-center.x * scale, -center.y * scale, 0.0),
        scale: Vec3::splat(scale),
        ..default()
    })
}

fn rasterize_lucide_icon(icon: Icon, size: u32, color: [f32; 3]) -> Result<Image, String> {
    let svg = icon.svg_str().replace("currentColor", &svg_color(color));
    rasterize_svg_image(&svg, size)
}

fn rasterize_svg_image(svg: &str, size: u32) -> Result<Image, String> {
    let tree = Tree::from_str(svg, &Options::default(), &Resolvers::default())
        .map_err(|err| format!("invalid embedded SVG: {err}"))?;
    let mut pixmap = Pixmap::new(size, size)
        .ok_or_else(|| format!("could not allocate {size}x{size} icon texture"))?;
    let svg_size = tree.size();
    let transform = SvgTransform::from_scale(
        size as f32 / svg_size.width(),
        size as f32 / svg_size.height(),
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut pixels = pixmap.data().to_vec();
    let (rgba_pixels, _) = pixels.as_chunks_mut::<4>();
    for pixel in rgba_pixels {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            if let Some(unpremultiplied) = (u16::from(*channel) * 255).checked_div(alpha) {
                *channel = unpremultiplied.min(255) as u8;
            }
        }
    }

    Ok(Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    ))
}

fn app_icon_image() -> Image {
    Image::new(
        Extent3d {
            width: crate::WINDOW_ICON_SIZE,
            height: crate::WINDOW_ICON_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        crate::WINDOW_ICON_RGBA.to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

fn svg_color(color: [f32; 3]) -> String {
    let [red, green, blue] = color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0) as u8);
    format!("#{red:02x}{green:02x}{blue:02x}")
}

fn rasterize_menu_scene() -> Image {
    let mut data = vec![0_u8; (MENU_ART_WIDTH * MENU_ART_HEIGHT * 4) as usize];
    let planet_center = Vec2::new(1220.0, 144.0);
    let planet_radius = 96.0;
    let orbit_center = Vec2::new(1220.0, 144.0);
    let orbit_radii = Vec2::new(390.0, 104.0);
    let light = Vec3::new(-0.55, -0.45, 0.70).normalize();

    for py in 0..MENU_ART_HEIGHT {
        for px in 0..MENU_ART_WIDTH {
            let x = px as f32 + 0.5;
            let y = py as f32 + 0.5;
            let u = x / MENU_ART_WIDTH as f32;
            let v = y / MENU_ART_HEIGHT as f32;
            let glow = (-(u - 0.76).powi(2) * 12.0 - (v - 0.50).powi(2) * 5.0).exp();
            let mut color = Vec3::new(0.008, 0.017, 0.036) + Vec3::new(0.012, 0.035, 0.070) * glow;
            let left_shade = 0.45 + (u / 0.70).clamp(0.0, 1.0) * 0.55;
            color *= left_shade;

            let orbit =
                ((x - orbit_center.x) / orbit_radii.x).hypot((y - orbit_center.y) / orbit_radii.y);
            if (orbit - 1.0).abs() < 0.012 {
                color = color.lerp(Vec3::new(1.0, 0.55, 0.20), 0.44);
            }

            let planet_offset = (Vec2::new(x, y) - planet_center) / planet_radius;
            let radius_squared = planet_offset.length_squared();
            if radius_squared <= 1.0 {
                let normal = Vec3::new(
                    planet_offset.x,
                    -planet_offset.y,
                    (1.0 - radius_squared).max(0.0).sqrt(),
                );
                let diffuse = normal.dot(light).max(0.0);
                let bands = (planet_offset.y * 22.0 + (planet_offset.x * 7.0).sin() * 0.8).sin()
                    * 0.5
                    + 0.5;
                let terrain = (planet_offset.x * 10.0 + (planet_offset.y * 8.0).sin()).sin()
                    * (planet_offset.y * 11.0).cos();
                let ocean = Vec3::new(0.055, 0.24, 0.39);
                let surface = Vec3::new(0.14, 0.34, 0.42) * (0.72 + bands * 0.16 + terrain * 0.08);
                let limb = (1.0 - radius_squared).sqrt().clamp(0.0, 1.0);
                color = ocean.lerp(surface, (terrain * 0.5 + 0.5).clamp(0.0, 1.0));
                color *= 0.22 + diffuse * 0.82;
                color += Vec3::new(0.045, 0.16, 0.22) * limb.powf(7.0);
            }

            let moon_offset = Vec2::new(x - 890.0, y - 80.0);
            let moon_radius = 24.0;
            if moon_offset.length_squared() <= moon_radius * moon_radius {
                let normal = Vec3::new(
                    moon_offset.x / moon_radius,
                    -moon_offset.y / moon_radius,
                    (1.0 - moon_offset.length_squared() / moon_radius.powi(2))
                        .max(0.0)
                        .sqrt(),
                );
                let shade = (0.22 + normal.dot(light).max(0.0) * 0.78).clamp(0.0, 1.0);
                color = Vec3::new(0.44, 0.49, 0.54) * shade;
            }

            let star_hash = px
                .wrapping_mul(73_856_093)
                .wrapping_add(py.wrapping_mul(19_349_663))
                .wrapping_add(px.wrapping_mul(py).wrapping_mul(83_492_791));
            if star_hash.is_multiple_of(997) {
                color = color.lerp(Vec3::new(0.78, 0.84, 0.92), 0.88);
            }

            let idx = ((py * MENU_ART_WIDTH + px) * 4) as usize;
            put_pixel(&mut data, idx, color.x, color.y, color.z, 1.0);
        }
    }

    Image::new(
        Extent3d {
            width: MENU_ART_WIDTH,
            height: MENU_ART_HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

pub fn menu_banner_cover_rect(container_size: Vec2) -> Option<Rect> {
    if container_size.x <= 0.0 || container_size.y <= 0.0 {
        return None;
    }

    let image_width = MENU_ART_WIDTH as f32;
    let image_height = MENU_ART_HEIGHT as f32;
    let image_aspect = image_width / image_height;
    let container_aspect = container_size.x / container_size.y;

    if container_aspect > image_aspect {
        let cropped_height = image_width / container_aspect;
        let top = (image_height - cropped_height) * 0.5;
        Some(Rect::new(0.0, top, image_width, top + cropped_height))
    } else {
        let cropped_width = image_height * container_aspect;
        let left = (image_width - cropped_width) * 0.5;
        Some(Rect::new(left, 0.0, left + cropped_width, image_height))
    }
}

fn put_pixel(buf: &mut [u8], idx: usize, r: f32, g: f32, b: f32, a: f32) {
    if let Some(slot) = buf.get_mut(idx..idx + 4) {
        slot[0] = (r.clamp(0.0, 1.0) * 255.0) as u8;
        slot[1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
        slot[2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
        slot[3] = (a.clamp(0.0, 1.0) * 255.0) as u8;
    }
}

impl Plugin for PartIconsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PartIconRegistry>()
            .add_systems(OnEnter(GameMode::Editor), setup_part_preview_scene)
            .add_systems(OnExit(GameMode::Editor), cleanup_part_preview_scene)
            .add_systems(Update, refresh_part_icons_on_catalog_change);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_scene_has_a_wide_banner_aspect_ratio() {
        let image = rasterize_menu_scene();
        let size = image.texture_descriptor.size;

        assert!(size.width >= size.height * 5);
    }

    #[test]
    fn menu_banner_cover_crops_vertical_edges_on_ultrawide_frames() {
        let frame = Vec2::new(1200.0, 160.0);
        let crop = menu_banner_cover_rect(frame).expect("positive frame dimensions");

        assert_eq!(crop.min.x, 0.0);
        assert_eq!(crop.max.x, MENU_ART_WIDTH as f32);
        assert!((crop.width() / crop.height() - frame.x / frame.y).abs() < 0.001);
    }

    #[test]
    fn menu_banner_cover_crops_horizontal_edges_on_narrower_frames() {
        let frame = Vec2::new(900.0, 220.0);
        let crop = menu_banner_cover_rect(frame).expect("positive frame dimensions");

        assert_eq!(crop.min.y, 0.0);
        assert_eq!(crop.max.y, MENU_ART_HEIGHT as f32);
        assert!((crop.width() / crop.height() - frame.x / frame.y).abs() < 0.001);
    }

    #[test]
    fn lucide_ui_icons_rasterize_visible_pixels() -> Result<(), String> {
        for kind in UiIconKind::ALL {
            let image = rasterize_lucide_icon(kind.lucide(), UI_ICON_PX, UI_ICON_COLOR)?;
            assert!(
                image.data.as_ref().is_some_and(|pixels| {
                    pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 0)
                }),
                "{kind:?} icon should contain visible pixels"
            );
        }
        Ok(())
    }

    #[test]
    fn catalog_mesh_previews_center_and_scale_each_part() -> Result<(), String> {
        let catalog = LivePartCatalog::default();
        for spec in catalog.sim_catalog.iter() {
            let mesh = build_part_mesh(&spec.shape, false);
            let transform = part_preview_transform(&mesh)
                .ok_or_else(|| format!("{} should have valid mesh bounds", spec.id))?;
            let positions = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .and_then(|attribute| attribute.as_float3())
                .ok_or_else(|| format!("{} should have mesh positions", spec.id))?;
            let mut min = Vec2::splat(f32::INFINITY);
            let mut max = Vec2::splat(f32::NEG_INFINITY);
            for position in positions {
                let point = Vec2::new(position[0], position[1]) * transform.scale.x
                    + transform.translation.truncate();
                min = min.min(point);
                max = max.max(point);
            }

            assert!(
                (min + max).length() < 1e-4,
                "{} should be centered",
                spec.id
            );
            assert!(
                ((max - min).max_element() - PART_PREVIEW_MODEL_SPAN).abs() < 1e-4,
                "{} should fit the preview frame",
                spec.id
            );
        }
        Ok(())
    }
}
