//! @file part_catalog.rs
//!
//! @version 1.6.1
//! @author BleckWolf25
//! @license MIT
//!
//! @summary Hot-reloadable RON part asset discovery, loader, and live catalog synchronization
//!
//! @description
//! Discovers all `*.part.ron` files in `assets/parts/` automatically (supporting `Booster` and
//! `LandingStrut` silhouettes) and implements Bevy 0.20 `AssetLoader` for `PartSpecAsset`.
//!
//! @since 21/11/2026
//! @updated 24/12/2026
// The project header uses bare author metadata rather than doc-markdown code formatting.
#![allow(clippy::doc_markdown)]

// ---------- IMPORTS
use crate::state::{ActiveBlueprint, LivePartCatalog, PartVisualStyle};
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use kepler_core::{
    DecouplerSpec, EngineSpec, FinSpec, HeatShieldSpec, LandingLegSpec, NoseConeSpec,
    ParachuteSpec, PartCategory, PartKind, PartShape, PartSpec, PodSpec, Propellant, RcsSpec,
    SrbSpec, TankSpec,
};
use serde::Deserialize;
use std::fmt;
use std::path::{Path, PathBuf};

// ---------- CONSTANTS

const FALLBACK_PART_ASSET_PATHS: [&str; 17] = [
    "parts/cm_1a.part.ron",
    "parts/iu_125.part.ron",
    "parts/rec_220.part.ron",
    "parts/tps_125.part.ron",
    "parts/nc_125.part.ron",
    "parts/rpx_1200.part.ron",
    "parts/rpx_3600.part.ron",
    "parts/rpx_8200.part.ron",
    "parts/h_28v.part.ron",
    "parts/k_110s.part.ron",
    "parts/sc_240s.part.ron",
    "parts/srm_135.part.ron",
    "parts/rcs_4x250.part.ron",
    "parts/sep_125.part.ron",
    "parts/bsm_38.part.ron",
    "parts/lg_125.part.ron",
    "parts/fin_62.part.ron",
];

// ---------- TYPES

#[derive(Deserialize, Clone, Debug)]
#[serde(rename = "PartSpecRon")]
pub struct PartSpecRon {
    pub id: String,
    pub display_name: String,
    pub category: PartCategoryRon,
    pub dry_mass_kg: f64,
    pub shape: PartShapeRon,
    pub kind: PartKindRon,
    pub stack_top: bool,
    pub stack_bottom: bool,
    pub radial_attach: bool,
    pub drag_coeff: f64,
    pub max_impact_m_s: f64,
    pub max_temp_k: f64,
    #[serde(default)]
    pub diameter_m: f64,
    #[serde(default)]
    pub propellant: PropellantRon,
    pub base_color: [f32; 4],
    pub accent_color: [f32; 4],
    pub emissive_strength: f32,
}

#[derive(Deserialize, Clone, Copy, Debug)]
pub enum PartCategoryRon {
    Command,
    Propulsion,
    FuelTanks,
    AeroAndThermal,
    Structural,
}

#[derive(Deserialize, Clone, Debug)]
pub enum PartShapeRon {
    RoundedRect {
        width: f64,
        height: f64,
        corner_radius: f64,
    },
    Cone {
        bottom_width: f64,
        top_width: f64,
        height: f64,
    },
    Nozzle {
        mount_width: f64,
        throat_width: f64,
        bell_width: f64,
        height: f64,
    },
    Fin {
        root_chord: f64,
        tip_chord: f64,
        span: f64,
        sweep: f64,
    },
    Dome {
        width: f64,
        height: f64,
    },
    LandingStrut {
        width: f64,
        height: f64,
        foot_span: f64,
    },
    Booster {
        width: f64,
        height: f64,
        nozzle_width: f64,
    },
    HeatShield {
        width: f64,
        height: f64,
    },
}

#[derive(Deserialize, Clone, Debug)]
pub enum PartKindRon {
    CommandPod {
        reaction_torque_nm: f64,
        #[serde(default = "default_true")]
        crewed: bool,
        #[serde(default)]
        wheel_saturation_nms: f64,
        #[serde(default)]
        power_draw_w: f64,
        #[serde(default)]
        battery_wh: f64,
        #[serde(default)]
        comms_range_km: f64,
    },
    Tank {
        fuel_capacity_kg: f64,
    },
    Engine {
        max_thrust_n: f64,
        isp_s: f64,
        gimbal_range_rad: f64,
        #[serde(default)]
        sea_level_thrust_n: Option<f64>,
        #[serde(default)]
        sea_level_isp_s: Option<f64>,
        #[serde(default)]
        vacuum_isp_s: Option<f64>,
        #[serde(default)]
        min_throttle: f64,
        #[serde(default)]
        restarts: u32,
    },
    SolidBooster {
        max_thrust_n: f64,
        isp_s: f64,
        fuel_capacity_kg: f64,
        #[serde(default)]
        vacuum_isp_s: f64,
        #[serde(default)]
        throttleable: bool,
    },
    Decoupler {
        ejection_impulse_ns: f64,
        crossfeed: bool,
    },
    Fin {
        lift_area_m2: f64,
        #[serde(default)]
        actuated: bool,
    },
    Rcs {
        thrust_n: f64,
        isp_s: f64,
        #[serde(default)]
        nozzle_count: u32,
    },
    Parachute {
        deployed_drag_area_m2: f64,
        #[serde(default)]
        max_deploy_mach: f64,
        #[serde(default)]
        max_deploy_q_pa: f64,
    },
    HeatShield {
        ablator_kg: f64,
        wake_shield_factor: f64,
        #[serde(default)]
        ablation_onset_k: f64,
        #[serde(default)]
        max_heat_flux_mw_m2: f64,
        #[serde(default)]
        max_heat_load_mj_m2: f64,
    },
    LandingLeg {
        impact_tolerance_m_s: f64,
        #[serde(default)]
        crush_core_limit_m_s: f64,
    },
    NoseCone {
        drag_reduction: f64,
        #[serde(default)]
        fineness_ratio: f64,
    },
}

#[derive(Deserialize, Clone, Copy, Debug, Default)]
pub enum PropellantRon {
    LoxRp1,
    LoxCh4,
    LoxLh2,
    MmhNto,
    Hydrazine,
    ColdGas,
    Apcp,
    #[default]
    None,
}

impl From<PropellantRon> for Propellant {
    fn from(value: PropellantRon) -> Self {
        match value {
            PropellantRon::LoxRp1 => Self::LoxRp1,
            PropellantRon::LoxCh4 => Self::LoxCh4,
            PropellantRon::LoxLh2 => Self::LoxLh2,
            PropellantRon::MmhNto => Self::MmhNto,
            PropellantRon::Hydrazine => Self::Hydrazine,
            PropellantRon::ColdGas => Self::ColdGas,
            PropellantRon::Apcp => Self::Apcp,
            PropellantRon::None => Self::None,
        }
    }
}

#[derive(Asset, TypePath, Clone, Debug)]
pub struct PartSpecAsset {
    pub spec: PartSpec,
    pub style: PartVisualStyle,
}

#[derive(Default, TypePath)]
pub struct PartRonLoader;

#[derive(Debug)]
pub enum PartLoadError {
    Io(std::io::Error),
    Utf8(std::str::Utf8Error),
    Ron(ron::error::SpannedError),
}

#[derive(Resource, Default)]
struct LoadedPartHandles {
    handles: Vec<Handle<PartSpecAsset>>,
}

pub struct PartCatalogPlugin;

// ---------- DECLARATIONS / IMPLEMENTATION

const fn default_true() -> bool {
    true
}

impl fmt::Display for PartLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "failed to read part RON file: {e}"),
            Self::Utf8(e) => write!(f, "part RON file is not valid UTF-8: {e}"),
            Self::Ron(e) => write!(f, "failed to parse part RON: {e}"),
        }
    }
}

impl std::error::Error for PartLoadError {}

impl From<std::io::Error> for PartLoadError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<std::str::Utf8Error> for PartLoadError {
    fn from(value: std::str::Utf8Error) -> Self {
        Self::Utf8(value)
    }
}

impl From<ron::error::SpannedError> for PartLoadError {
    fn from(value: ron::error::SpannedError) -> Self {
        Self::Ron(value)
    }
}

impl From<PartCategoryRon> for PartCategory {
    fn from(value: PartCategoryRon) -> Self {
        match value {
            PartCategoryRon::Command => Self::Command,
            PartCategoryRon::Propulsion => Self::Propulsion,
            PartCategoryRon::FuelTanks => Self::FuelTanks,
            PartCategoryRon::AeroAndThermal => Self::AeroAndThermal,
            PartCategoryRon::Structural => Self::Structural,
        }
    }
}

impl From<PartShapeRon> for PartShape {
    fn from(value: PartShapeRon) -> Self {
        match value {
            PartShapeRon::RoundedRect {
                width,
                height,
                corner_radius,
            } => Self::RoundedRect {
                width,
                height,
                corner_radius,
            },
            PartShapeRon::Cone {
                bottom_width,
                top_width,
                height,
            } => Self::Cone {
                bottom_width,
                top_width,
                height,
            },
            PartShapeRon::Nozzle {
                mount_width,
                throat_width,
                bell_width,
                height,
            } => Self::Nozzle {
                mount_width,
                throat_width,
                bell_width,
                height,
            },
            PartShapeRon::Fin {
                root_chord,
                tip_chord,
                span,
                sweep,
            } => Self::Fin {
                root_chord,
                tip_chord,
                span,
                sweep,
            },
            PartShapeRon::Dome { width, height } => Self::Dome { width, height },
            PartShapeRon::LandingStrut {
                width,
                height,
                foot_span,
            } => Self::LandingStrut {
                width,
                height,
                foot_span,
            },
            PartShapeRon::Booster {
                width,
                height,
                nozzle_width,
            } => Self::Booster {
                width,
                height,
                nozzle_width,
            },
            PartShapeRon::HeatShield { width, height } => Self::HeatShield { width, height },
        }
    }
}

impl From<PartKindRon> for PartKind {
    fn from(value: PartKindRon) -> Self {
        match value {
            PartKindRon::CommandPod {
                reaction_torque_nm,
                crewed,
                wheel_saturation_nms,
                power_draw_w,
                battery_wh,
                comms_range_km,
            } => Self::CommandPod(PodSpec {
                reaction_torque_nm,
                wheel_saturation_nms,
                crewed,
                power_draw_w,
                battery_wh,
                comms_range_km,
            }),
            PartKindRon::Tank { fuel_capacity_kg } => Self::Tank(TankSpec { fuel_capacity_kg }),
            PartKindRon::Engine {
                max_thrust_n,
                isp_s,
                gimbal_range_rad,
                sea_level_thrust_n,
                sea_level_isp_s,
                vacuum_isp_s,
                min_throttle,
                restarts,
            } => Self::Engine(EngineSpec {
                max_thrust_n,
                isp_s,
                gimbal_range_rad,
                sea_level_thrust_n,
                sea_level_isp_s,
                vacuum_isp_s,
                min_throttle,
                restarts,
            }),
            PartKindRon::SolidBooster {
                max_thrust_n,
                isp_s,
                fuel_capacity_kg,
                vacuum_isp_s,
                throttleable,
            } => Self::SolidBooster(SrbSpec {
                max_thrust_n,
                isp_s,
                fuel_capacity_kg,
                vacuum_isp_s,
                throttleable,
            }),
            PartKindRon::Decoupler {
                ejection_impulse_ns,
                crossfeed,
            } => Self::Decoupler(DecouplerSpec {
                ejection_impulse_ns,
                crossfeed,
            }),
            PartKindRon::Fin {
                lift_area_m2,
                actuated,
            } => Self::Fin(FinSpec {
                lift_area_m2,
                actuated,
            }),
            PartKindRon::Rcs {
                thrust_n,
                isp_s,
                nozzle_count,
            } => Self::Rcs(RcsSpec {
                thrust_n,
                isp_s,
                nozzle_count,
            }),
            PartKindRon::Parachute {
                deployed_drag_area_m2,
                max_deploy_mach,
                max_deploy_q_pa,
            } => Self::Parachute(ParachuteSpec {
                deployed_drag_area_m2,
                max_deploy_mach,
                max_deploy_q_pa,
            }),
            PartKindRon::HeatShield {
                ablator_kg,
                wake_shield_factor,
                ablation_onset_k,
                max_heat_flux_mw_m2,
                max_heat_load_mj_m2,
            } => Self::HeatShield(HeatShieldSpec {
                ablator_kg,
                wake_shield_factor,
                ablation_onset_k,
                max_heat_flux_mw_m2,
                max_heat_load_mj_m2,
            }),
            PartKindRon::LandingLeg {
                impact_tolerance_m_s,
                crush_core_limit_m_s,
            } => Self::LandingLeg(LandingLegSpec {
                impact_tolerance_m_s,
                crush_core_limit_m_s,
            }),
            PartKindRon::NoseCone {
                drag_reduction,
                fineness_ratio,
            } => Self::NoseCone(NoseConeSpec {
                drag_reduction,
                fineness_ratio,
            }),
        }
    }
}

impl AssetLoader for PartRonLoader {
    type Asset = PartSpecAsset;
    type Settings = ();
    type Error = PartLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let text = core::str::from_utf8(&bytes)?;
        let parsed: PartSpecRon = ron::from_str(text)?;
        let spec = PartSpec {
            id: parsed.id,
            display_name: parsed.display_name,
            category: parsed.category.into(),
            dry_mass_kg: parsed.dry_mass_kg,
            shape: parsed.shape.into(),
            kind: parsed.kind.into(),
            diameter_m: parsed.diameter_m,
            propellant: parsed.propellant.into(),
            stack_top: parsed.stack_top,
            stack_bottom: parsed.stack_bottom,
            radial_attach: parsed.radial_attach,
            drag_coeff: parsed.drag_coeff,
            max_impact_m_s: parsed.max_impact_m_s,
            max_temp_k: parsed.max_temp_k,
        };
        let style = PartVisualStyle {
            base_color: parsed.base_color,
            accent_color: parsed.accent_color,
            emissive_strength: parsed.emissive_strength,
        };
        Ok(PartSpecAsset { spec, style })
    }

    fn extensions(&self) -> &[&str] {
        &["part.ron", "ron"]
    }
}

fn discover_part_asset_paths() -> Vec<String> {
    let mut dirs: Vec<PathBuf> = vec![
        PathBuf::from("assets/parts"),
        PathBuf::from("crates/app/assets/parts"),
    ];
    if let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") {
        dirs.push(Path::new(manifest_dir).join("assets").join("parts"));
    }

    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut found = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if let Some(name) = path.file_name().and_then(|s| s.to_str())
                    && name.ends_with(".part.ron")
                {
                    found.push(format!("parts/{name}"));
                }
            }
            if !found.is_empty() {
                found.sort();
                return found;
            }
        }
    }

    FALLBACK_PART_ASSET_PATHS
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

fn load_part_ron_assets(mut commands: Commands<'_, '_>, asset_server: Res<'_, AssetServer>) {
    let paths = discover_part_asset_paths();
    let handles = paths
        .into_iter()
        .map(|path| asset_server.load::<PartSpecAsset>(path))
        .collect();
    commands.insert_resource(LoadedPartHandles { handles });
}

fn sync_hot_reloaded_parts(
    mut events: MessageReader<'_, '_, AssetEvent<PartSpecAsset>>,
    assets: Res<'_, Assets<PartSpecAsset>>,
    handles: Res<'_, LoadedPartHandles>,
    mut catalog: ResMut<'_, LivePartCatalog>,
    mut active_bp: ResMut<'_, ActiveBlueprint>,
) {
    let mut updated = false;
    for ev in events.read() {
        match ev {
            AssetEvent::Added { id }
            | AssetEvent::Modified { id }
            | AssetEvent::LoadedWithDependencies { id } => {
                if let Some(asset) = assets.get(*id) {
                    catalog.visuals.insert(asset.spec.id.clone(), asset.style);
                    catalog.sim_catalog.insert(asset.spec.clone());
                    updated = true;
                }
            }
            AssetEvent::Removed { .. } | AssetEvent::Unused { .. } => {}
        }
    }

    if !updated {
        for handle in &handles.handles {
            if let Some(asset) = assets.get(handle)
                && catalog.sim_catalog.get(&asset.spec.id) != Some(&asset.spec)
            {
                catalog.visuals.insert(asset.spec.id.clone(), asset.style);
                catalog.sim_catalog.insert(asset.spec.clone());
                updated = true;
            }
        }
    }

    if updated {
        active_bp.dirty = true;
    }
}

impl Plugin for PartCatalogPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<PartSpecAsset>()
            .init_asset_loader::<PartRonLoader>()
            .init_resource::<LoadedPartHandles>()
            .add_systems(Startup, load_part_ron_assets)
            .add_systems(Update, sync_hot_reloaded_parts);
    }
}

#[cfg(test)]
mod tests {
    use super::PartSpecRon;
    use kepler_core::parts::default_part_catalog;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn ron_parts_match_default_catalog() -> Result<(), Box<dyn std::error::Error>> {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let parts_dir = manifest_dir.join("assets/parts");

        let mut ron_specs = HashMap::new();
        for entry in fs::read_dir(&parts_dir)? {
            let path = entry?.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("ron") {
                let raw = fs::read_to_string(&path)?;
                let spec: PartSpecRon = ron::from_str(&raw)?;
                assert!(
                    ron_specs.insert(spec.id.clone(), spec).is_none(),
                    "duplicate part id in {}",
                    path.display()
                );
            }
        }

        let rust_catalog = default_part_catalog();
        assert_eq!(
            ron_specs.len(),
            rust_catalog.len(),
            "part count mismatch between assets/parts/*.part.ron and default_part_catalog()"
        );

        for rust_part in rust_catalog.iter() {
            let ron_part = ron_specs.get(&rust_part.id).ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("missing .part.ron file for '{}'", rust_part.id),
                )
            })?;

            assert_eq!(
                ron_part.display_name, rust_part.display_name,
                "name mismatch on {}",
                rust_part.id
            );
            assert!(
                (ron_part.dry_mass_kg - rust_part.dry_mass_kg).abs() < 1e-6,
                "mass mismatch on {}",
                rust_part.id
            );
        }

        Ok(())
    }
}
