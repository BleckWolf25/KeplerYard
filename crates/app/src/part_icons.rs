//! Lucide controls and rendered part previews, rasterized into Bevy images before use.

use crate::state::{LivePartCatalog, PartVisualStyle};
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use kepler_core::{PartCategory, PartKind, PartShape, PartSpec};
use lucide_static_svg::Icon;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};
use std::collections::HashMap;

const PART_PREVIEW_PX: u32 = 112;
const UI_ICON_PX: u32 = 32;
const MENU_ART_WIDTH: u32 = 512;
const MENU_ART_HEIGHT: u32 = 384;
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
}

impl UiIconKind {
    const ALL: [Self; 42] = [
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
            Self::Copy => Icon::Copy,
            Self::Crossfeed => Icon::Fuel,
            Self::Delete => Icon::Trash,
        }
    }
}

#[derive(Resource)]
pub struct PartIconRegistry {
    pub part_previews: HashMap<String, Handle<Image>>,
    pub ui_icons: HashMap<UiIconKind, Handle<Image>>,
    pub menu_scene: Handle<Image>,
    last_catalog_len: usize,
}

pub struct PartIconsPlugin;

impl FromWorld for PartIconRegistry {
    fn from_world(world: &mut World) -> Self {
        let catalog = world.resource::<LivePartCatalog>().clone();
        let mut images = world.resource_mut::<Assets<Image>>();
        let menu_scene = images.add(rasterize_menu_scene());
        let mut registry = Self {
            part_previews: HashMap::new(),
            ui_icons: HashMap::new(),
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
    catalog: Res<'_, LivePartCatalog>,
    mut images: ResMut<'_, Assets<Image>>,
    mut registry: ResMut<'_, PartIconRegistry>,
) {
    if catalog.is_changed() || registry.last_catalog_len != catalog.sim_catalog.len() {
        rebuild_part_previews(&catalog, &mut images, &mut registry);
    }
}

fn rebuild_part_previews(
    catalog: &LivePartCatalog,
    images: &mut Assets<Image>,
    registry: &mut PartIconRegistry,
) {
    registry.last_catalog_len = catalog.sim_catalog.len();
    for spec in catalog.sim_catalog.iter() {
        let style = catalog.visuals.get(&spec.id).copied().unwrap_or_default();
        match rasterize_part_preview(spec, style) {
            Ok(image) => {
                registry
                    .part_previews
                    .insert(spec.id.clone(), images.add(image));
            }
            Err(err) => error!("Could not render part preview for {}: {err}", spec.id),
        }
    }
}

fn rasterize_part_preview(spec: &PartSpec, style: PartVisualStyle) -> Result<Image, String> {
    let accent = svg_color([
        style.accent_color[0],
        style.accent_color[1],
        style.accent_color[2],
    ]);
    let base = svg_color([
        style.base_color[0],
        style.base_color[1],
        style.base_color[2],
    ]);
    rasterize_svg_image(&part_preview_svg(spec, &base, &accent), PART_PREVIEW_PX)
}

fn part_preview_svg(spec: &PartSpec, base: &str, accent: &str) -> String {
    let size = spec.shape.bounding_size();
    let scale = 72.0 / size.x.max(size.y).max(0.1);
    let negative_scale = -scale;
    let shape = match spec.shape.clone() {
        PartShape::RoundedRect {
            width,
            height,
            corner_radius,
        } => format!(
            r##"<rect x="{:.4}" y="{:.4}" width="{width:.4}" height="{height:.4}" rx="{corner_radius:.4}" fill="url(#body)"/>"##,
            -width * 0.5,
            -height * 0.5
        ),
        PartShape::Cone {
            bottom_width,
            top_width,
            height,
        } => format!(
            r##"<path d="M {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} Z" fill="url(#body)"/>"##,
            -bottom_width * 0.5,
            -height * 0.5,
            -top_width * 0.5,
            height * 0.5,
            top_width * 0.5,
            height * 0.5,
            bottom_width * 0.5,
            -height * 0.5,
        ),
        PartShape::Nozzle {
            mount_width,
            throat_width,
            bell_width,
            height,
        } => format!(
            r##"<path d="M {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} Z" fill="url(#body)"/>"##,
            -mount_width * 0.5,
            height * 0.5,
            mount_width * 0.5,
            height * 0.5,
            throat_width * 0.5,
            height * 0.12,
            bell_width * 0.5,
            -height * 0.5,
            -bell_width * 0.5,
            -height * 0.5,
            -throat_width * 0.5,
            height * 0.12,
            -mount_width * 0.5,
            height * 0.5,
        ),
        PartShape::Fin {
            root_chord,
            tip_chord,
            span,
            sweep,
        } => format!(
            r##"<path d="M {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} Z" fill="url(#body)"/>"##,
            -root_chord * 0.5,
            -span * 0.5,
            root_chord * 0.5,
            -span * 0.5,
            sweep + tip_chord * 0.5,
            span * 0.5,
            sweep - tip_chord * 0.5,
            span * 0.5,
        ),
        PartShape::Dome { width, height } => format!(
            r##"<path d="M {:.4} {:.4} L {:.4} {:.4} C {:.4} {:.4} {:.4} {:.4} {:.4} {:.4} Z" fill="url(#body)"/>"##,
            -width * 0.5,
            -height * 0.5,
            width * 0.5,
            -height * 0.5,
            width * 0.44,
            height * 0.1,
            width * 0.2,
            height * 0.5,
            0.0,
            height * 0.5,
        ),
        PartShape::LandingStrut {
            width,
            height,
            foot_span,
        } => format!(
            r##"<path d="M {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} Z" fill="url(#body)"/>"##,
            -width * 0.5,
            -height * 0.5,
            -width * 0.5,
            height * 0.5,
            width * 0.5,
            height * 0.5,
            width * 0.5,
            -height * 0.5,
            foot_span * 0.5,
            -height * 0.5,
            foot_span * 0.5,
            -height * 0.5 - height * 0.12,
            -foot_span * 0.5,
            -height * 0.5 - height * 0.12,
            -foot_span * 0.5,
            -height * 0.5,
        ),
        PartShape::Booster {
            width,
            height,
            nozzle_width,
        } => format!(
            r##"<rect x="{:.4}" y="{:.4}" width="{width:.4}" height="{height:.4}" rx="{:.4}" fill="url(#body)"/><path d="M {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} L {:.4} {:.4} Z" fill="#222a34"/>"##,
            -width * 0.5,
            -height * 0.5,
            width * 0.12,
            -nozzle_width * 0.5,
            -height * 0.5,
            -nozzle_width * 0.34,
            -height * 0.5 - height * 0.12,
            nozzle_width * 0.34,
            -height * 0.5 - height * 0.12,
            nozzle_width * 0.5,
            -height * 0.5,
        ),
    };
    let detail = match spec.kind {
        PartKind::CommandPod(pod) => {
            let window = if pod.crewed { 0.17 } else { 0.11 };
            format!(
                r##"<circle cx="0" cy="0.08" r="{window:.3}" fill="#101a25" stroke="#d8e6ed" stroke-width="0.045"/><path d="M -0.22 -0.22 H 0.22" stroke="{accent}" stroke-width="0.06"/>"##
            )
        }
        PartKind::Tank(_) => {
            let height = size.y;
            format!(
                r##"<path d="M -0.5 {:.4} H 0.5 M -0.5 0 H 0.5 M -0.5 {:.4} H 0.5" stroke="#edf2f5" stroke-width="0.045" opacity="0.76"/><path d="M -0.5 {:.4} H 0.5 M -0.5 {:.4} H 0.5" stroke="{accent}" stroke-width="0.075"/><path d="M 0.22 {:.4} V {:.4}" stroke="#ffffff" stroke-width="0.055" opacity="0.42"/>"##,
                height * 0.30,
                -height * 0.30,
                height * 0.43,
                -height * 0.43,
                height * 0.22,
                -height * 0.22
            )
        }
        PartKind::Engine(_) | PartKind::SolidBooster(_) => {
            format!(
                r##"<path d="M -0.24 0.26 H 0.24 M -0.18 0.18 H 0.18 M -0.18 -0.28 Q 0 -0.12 0.18 -0.28" stroke="{accent}" stroke-width="0.07"/><path d="M -0.13 -0.12 Q 0 -0.02 0.13 -0.12" fill="none" stroke="#f4b154" stroke-width="0.05"/>"##
            )
        }
        PartKind::Decoupler(_) => {
            format!(
                r##"<path d="M -0.5 0.15 H 0.5 M -0.5 -0.15 H 0.5" stroke="{accent}" stroke-width="0.09"/><circle cx="-0.28" cy="0" r="0.045" fill="#e7edf1"/><circle cx="0.28" cy="0" r="0.045" fill="#e7edf1"/>"##
            )
        }
        PartKind::Fin(_) => {
            format!(
                r##"<path d="M -0.32 -0.30 L 0.28 0.30" stroke="#e9f0f3" stroke-width="0.05" opacity="0.8"/><path d="M -0.42 -0.20 L -0.18 -0.20" stroke="{accent}" stroke-width="0.07"/>"##
            )
        }
        PartKind::Rcs(_) => {
            format!(
                r##"<circle cx="-0.22" cy="0.12" r="0.09" fill="#18212b" stroke="{accent}" stroke-width="0.055"/><circle cx="0.22" cy="-0.12" r="0.09" fill="#18212b" stroke="{accent}" stroke-width="0.055"/>"##
            )
        }
        PartKind::Parachute(_) => {
            format!(
                r##"<path d="M -0.28 0.22 L 0 0.39 L 0.28 0.22 M -0.28 0 L 0 0.17 L 0.28 0" fill="none" stroke="{accent}" stroke-width="0.075"/><path d="M 0 0.18 V -0.25" stroke="#d9e2e8" stroke-width="0.05"/>"##
            )
        }
        PartKind::HeatShield(_) => {
            format!(
                r##"<path d="M -0.36 0.12 Q 0 0.34 0.36 0.12 M -0.4 -0.04 Q 0 0.18 0.4 -0.04 M -0.34 -0.20 Q 0 0.02 0.34 -0.20" fill="none" stroke="{accent}" stroke-width="0.06"/>"##
            )
        }
        PartKind::LandingLeg(_) => {
            format!(
                r##"<path d="M -0.36 -0.27 H 0.36 M -0.3 0.22 L 0 0.04 L 0.3 0.22" fill="none" stroke="{accent}" stroke-width="0.07"/>"##
            )
        }
        PartKind::NoseCone(_) => {
            format!(
                r##"<path d="M -0.28 -0.2 Q 0 0.12 0.28 -0.2" fill="none" stroke="{accent}" stroke-width="0.06"/><path d="M 0 0.12 V 0.3" stroke="#f2f5f7" stroke-width="0.045"/>"##
            )
        }
    };

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 112 112">
<defs><linearGradient id="body" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="{base}"/><stop offset="0.55" stop-color="#f3f5f6"/><stop offset="1" stop-color="{base}"/></linearGradient></defs>
<ellipse cx="56" cy="98" rx="23" ry="3" fill="#070d14" opacity="0.55"/>
<g transform="translate(56 56) scale({scale:.4} {negative_scale:.4})" stroke="#303b46" stroke-width="0.055" stroke-linejoin="round" stroke-linecap="round">
{shape}
{detail}
<path d="M -0.42 0.34 V -0.34" stroke="#ffffff" stroke-width="0.04" opacity="0.44"/>
</g>
<path d="M 9 101 H 103" stroke="{accent}" stroke-width="1.25" opacity="0.72"/>
</svg>"##
    )
}

fn rasterize_lucide_icon(icon: Icon, size: u32, color: [f32; 3]) -> Result<Image, String> {
    let svg = icon.svg_str().replace("currentColor", &svg_color(color));
    rasterize_svg_image(&svg, size)
}

fn rasterize_svg_image(svg: &str, size: u32) -> Result<Image, String> {
    let tree = Tree::from_str(&svg, &Options::default(), &Resolvers::default())
        .map_err(|err| format!("invalid embedded SVG: {err}"))?;
    let mut pixmap = Pixmap::new(size, size)
        .ok_or_else(|| format!("could not allocate {size}x{size} icon texture"))?;
    let svg_size = tree.size();
    let transform = Transform::from_scale(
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

fn svg_color(color: [f32; 3]) -> String {
    let [red, green, blue] = color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0) as u8);
    format!("#{red:02x}{green:02x}{blue:02x}")
}

fn rasterize_menu_scene() -> Image {
    let mut data = vec![0_u8; (MENU_ART_WIDTH * MENU_ART_HEIGHT * 4) as usize];
    let planet_center = Vec2::new(350.0, 194.0);
    let planet_radius = 126.0;
    let orbit_center = Vec2::new(316.0, 194.0);
    let orbit_radii = Vec2::new(184.0, 70.0);
    let light = Vec3::new(-0.55, -0.45, 0.70).normalize();

    for py in 0..MENU_ART_HEIGHT {
        for px in 0..MENU_ART_WIDTH {
            let x = px as f32 + 0.5;
            let y = py as f32 + 0.5;
            let u = x / MENU_ART_WIDTH as f32;
            let v = y / MENU_ART_HEIGHT as f32;
            let glow = (-(u - 0.70).powi(2) * 7.0 - (v - 0.50).powi(2) * 4.0).exp();
            let mut color = Vec3::new(0.008, 0.017, 0.036) + Vec3::new(0.012, 0.035, 0.070) * glow;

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

            let moon_offset = Vec2::new(x - 118.0, y - 116.0);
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
            .add_systems(Update, refresh_part_icons_on_catalog_change);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn part_catalog_icons_rasterize_visible_pixels() -> Result<(), String> {
        let catalog = LivePartCatalog::default();
        for spec in catalog.sim_catalog.iter() {
            let style = catalog.visuals.get(&spec.id).copied().unwrap_or_default();
            let image = rasterize_part_preview(spec, style)?;
            assert!(
                image.data.as_ref().is_some_and(|pixels| {
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|pixel| pixel[3] > 0)
                        .count()
                        > 100
                }),
                "{} preview should contain a visible rendered part",
                spec.id
            );
        }
        Ok(())
    }
}
