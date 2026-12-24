//! @file parts.rs
//!
//! @version 1.6.1
//! @author BleckWolf25
//! @license MIT
//!
//! @summary Categorized rocket part specifications, SRB Booster shape, mirroring, and `CoP` analysis
//!
//! @description
//! Defines part categories, procedural shapes (`RoundedRect`, `Cone`, `Nozzle`, `Fin`, `Dome`,
//! `LandingStrut`, `Booster`, `HeatShield`), mounting diameters, propellant chemistry,
//! power and comms budgets,
//! throttle and deploy envelopes, thermal and impact failure limits, SRBs, RCS, landing struts,
//! nosecones, probe cores, tree-structured blueprints with rotation/mirroring/reparenting helpers,
//! Center of Pressure, and pre-flight engineering validation checks.
//!
//! @since 21/11/2026
//! @updated 24/12/2026
// The project header uses bare author metadata rather than doc-markdown code formatting.
#![allow(clippy::doc_markdown)]

// ---------- IMPORTS

use crate::body::KEPLER_PRIME_SURFACE_G;
use crate::math::{DVec2, G0, normalize_angle};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

// ---------- CONSTANTS

/// Torque threshold (N*m) above which the editor emits an asymmetric tip-over warning.
pub const TIP_OVER_TORQUE_WARN_NM: f64 = 120.0;

// ---------- TYPES

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PartCategory {
    Command,
    Propulsion,
    FuelTanks,
    AeroAndThermal,
    Structural,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PartShape {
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

/// Propellant chemistry stored by tanks, engines, and thrusters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Propellant {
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

impl Propellant {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LoxRp1 => "LOX/RP-1",
            Self::LoxCh4 => "LOX/CH4",
            Self::LoxLh2 => "LOX/LH2",
            Self::MmhNto => "MMH/NTO",
            Self::Hydrazine => "N2H4",
            Self::ColdGas => "Cold gas",
            Self::Apcp => "APCP",
            Self::None => "-",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PodSpec {
    pub reaction_torque_nm: f64,
    pub wheel_saturation_nms: f64,
    pub crewed: bool,
    pub power_draw_w: f64,
    pub battery_wh: f64,
    pub comms_range_km: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TankSpec {
    pub fuel_capacity_kg: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineSpec {
    pub max_thrust_n: f64,
    pub isp_s: f64,
    pub gimbal_range_rad: f64,
    pub sea_level_thrust_n: Option<f64>,
    pub sea_level_isp_s: Option<f64>,
    pub vacuum_isp_s: Option<f64>,
    pub min_throttle: f64,
    pub restarts: u32,
}

impl EngineSpec {
    /// Vacuum Isp, falling back to the existing Isp field for catalog compatibility.
    #[must_use]
    pub fn vacuum_isp_s(self) -> f64 {
        self.vacuum_isp_s.unwrap_or(self.isp_s).max(0.0)
    }

    /// Sea-level Isp, falling back to the vacuum Isp.
    #[must_use]
    pub fn sea_level_isp_s(self) -> f64 {
        self.sea_level_isp_s
            .unwrap_or_else(|| self.vacuum_isp_s())
            .max(0.0)
    }

    /// Sea-level thrust, falling back to the existing maximum-thrust field.
    #[must_use]
    pub fn sea_level_thrust_n(self) -> f64 {
        self.sea_level_thrust_n
            .unwrap_or(self.max_thrust_n)
            .max(0.0)
    }

    /// Linearly interpolates sea-level-to-vacuum thrust for ambient pressure.
    #[must_use]
    pub fn thrust_at_pressure_n(self, ambient_pressure_pa: f64) -> f64 {
        let sea = self.sea_level_thrust_n();
        let vacuum = self.max_thrust_n.max(0.0);
        let fraction = (ambient_pressure_pa / 101_325.0).clamp(0.0, 1.0);
        vacuum + (sea - vacuum) * fraction
    }

    /// Linearly interpolates sea-level-to-vacuum Isp for ambient pressure.
    #[must_use]
    pub fn isp_at_pressure_s(self, ambient_pressure_pa: f64) -> f64 {
        let sea = self.sea_level_isp_s();
        let vacuum = self.vacuum_isp_s();
        let fraction = (ambient_pressure_pa / 101_325.0).clamp(0.0, 1.0);
        vacuum + (sea - vacuum) * fraction
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SrbSpec {
    pub max_thrust_n: f64,
    pub isp_s: f64,
    pub fuel_capacity_kg: f64,
    pub vacuum_isp_s: f64,
    pub throttleable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecouplerSpec {
    pub ejection_impulse_ns: f64,
    pub crossfeed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinSpec {
    pub lift_area_m2: f64,
    pub actuated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RcsSpec {
    pub thrust_n: f64,
    pub isp_s: f64,
    pub nozzle_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParachuteSpec {
    pub deployed_drag_area_m2: f64,
    pub max_deploy_mach: f64,
    pub max_deploy_q_pa: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatShieldSpec {
    pub ablator_kg: f64,
    pub wake_shield_factor: f64,
    pub ablation_onset_k: f64,
    pub max_heat_flux_mw_m2: f64,
    pub max_heat_load_mj_m2: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandingLegSpec {
    pub impact_tolerance_m_s: f64,
    pub crush_core_limit_m_s: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoseConeSpec {
    pub drag_reduction: f64,
    pub fineness_ratio: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PartKind {
    CommandPod(PodSpec),
    Tank(TankSpec),
    Engine(EngineSpec),
    SolidBooster(SrbSpec),
    Decoupler(DecouplerSpec),
    Fin(FinSpec),
    Rcs(RcsSpec),
    Parachute(ParachuteSpec),
    HeatShield(HeatShieldSpec),
    LandingLeg(LandingLegSpec),
    NoseCone(NoseConeSpec),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PartSpec {
    pub id: String,
    pub display_name: String,
    pub category: PartCategory,
    pub dry_mass_kg: f64,
    pub shape: PartShape,
    pub kind: PartKind,
    pub diameter_m: f64,
    pub propellant: Propellant,
    pub stack_top: bool,
    pub stack_bottom: bool,
    pub radial_attach: bool,
    pub drag_coeff: f64,
    pub max_impact_m_s: f64,
    pub max_temp_k: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachKind {
    Root,
    StackTop,
    StackBottom,
    RadialLeft,
    RadialRight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedPart {
    pub instance_id: u64,
    pub spec_id: String,
    pub parent_id: Option<u64>,
    pub attach_kind: AttachKind,
    pub local_pos: DVec2,
    pub local_rot: f64,
    pub stage: u32,
    pub crossfeed: bool,
    pub mirrored: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VesselBlueprint {
    pub name: String,
    pub parts: Vec<PlacedPart>,
    pub next_instance_id: u64,
}

#[derive(Clone, Debug, Default)]
pub struct PartCatalog {
    specs: BTreeMap<String, PartSpec>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StageSummary {
    pub stage: u32,
    pub wet_mass_kg: f64,
    pub dry_mass_kg: f64,
    pub fuel_kg: f64,
    pub thrust_n: f64,
    pub twr_surface: f64,
    pub delta_v_m_s: f64,
    pub has_decoupler: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlueprintAnalysis {
    pub wet_mass_kg: f64,
    pub dry_mass_kg: f64,
    pub fuel_mass_kg: f64,
    pub com_local: DVec2,
    pub cop_local: DVec2,
    pub aero_unstable: bool,
    pub moi_kg_m2: f64,
    pub net_thrust_torque_nm: f64,
    pub tip_over_warning: bool,
    pub total_delta_v_m_s: f64,
    pub stages: Vec<StageSummary>,
    pub warnings: Vec<String>,
}

// ---------- DECLARATIONS / IMPLEMENTATION

impl PartCategory {
    pub const ALL: [Self; 5] = [
        Self::Command,
        Self::Propulsion,
        Self::FuelTanks,
        Self::AeroAndThermal,
        Self::Structural,
    ];

    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Command => "CMD",
            Self::Propulsion => "ENG",
            Self::FuelTanks => "FUEL",
            Self::AeroAndThermal => "AERO",
            Self::Structural => "STR",
        }
    }
}

impl PartShape {
    #[must_use]
    pub const fn bounding_size(&self) -> DVec2 {
        match *self {
            Self::RoundedRect { width, height, .. }
            | Self::Dome { width, height }
            | Self::HeatShield { width, height } => DVec2::new(width, height),
            Self::Cone {
                bottom_width,
                top_width,
                height,
            } => DVec2::new(bottom_width.max(top_width), height),
            Self::Nozzle {
                mount_width,
                bell_width,
                height,
                ..
            } => DVec2::new(mount_width.max(bell_width), height),
            Self::Fin {
                root_chord, span, ..
            } => DVec2::new(span, root_chord),
            Self::LandingStrut {
                width,
                height,
                foot_span,
            } => DVec2::new(width.max(foot_span), height),
            Self::Booster {
                width,
                height,
                nozzle_width,
            } => DVec2::new(width.max(nozzle_width), height),
        }
    }

    #[must_use]
    pub fn top_offset(&self) -> DVec2 {
        DVec2::new(0.0, 0.5 * self.bounding_size().y)
    }

    #[must_use]
    pub fn bottom_offset(&self) -> DVec2 {
        DVec2::new(0.0, -0.5 * self.bounding_size().y)
    }

    #[must_use]
    pub fn radial_left_offset(&self) -> DVec2 {
        DVec2::new(-0.5 * self.bounding_size().x, 0.0)
    }

    #[must_use]
    pub fn radial_right_offset(&self) -> DVec2 {
        DVec2::new(0.5 * self.bounding_size().x, 0.0)
    }

    #[must_use]
    pub fn unit_moi(&self) -> f64 {
        let size = self.bounding_size();
        (size.x * size.x + size.y * size.y) / 12.0
    }

    #[must_use]
    pub fn contact_half_extent(&self) -> DVec2 {
        self.bounding_size() * 0.5
    }
}

impl PartSpec {
    #[must_use]
    pub fn full_mass_kg(&self) -> f64 {
        match self.kind {
            PartKind::Tank(t) => self.dry_mass_kg + t.fuel_capacity_kg,
            PartKind::SolidBooster(s) => self.dry_mass_kg + s.fuel_capacity_kg,
            _ => self.dry_mass_kg,
        }
    }

    #[must_use]
    pub const fn fuel_capacity_kg(&self) -> f64 {
        match self.kind {
            PartKind::Tank(t) => t.fuel_capacity_kg,
            PartKind::SolidBooster(s) => s.fuel_capacity_kg,
            _ => 0.0,
        }
    }
}

impl PartCatalog {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, spec: PartSpec) {
        self.specs.insert(spec.id.clone(), spec);
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&PartSpec> {
        self.specs.get(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &PartSpec> {
        self.specs.values()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.specs.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.specs.is_empty()
    }
}

impl VesselBlueprint {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            parts: Vec::new(),
            next_instance_id: 1,
        }
    }

    pub fn add_root(&mut self, spec_id: impl Into<String>, stage: u32) -> u64 {
        let id = self.next_instance_id;
        self.next_instance_id += 1;
        self.parts.push(PlacedPart {
            instance_id: id,
            spec_id: spec_id.into(),
            parent_id: None,
            attach_kind: AttachKind::Root,
            local_pos: DVec2::ZERO,
            local_rot: 0.0,
            stage,
            crossfeed: false,
            mirrored: false,
        });
        id
    }

    pub fn attach_child(
        &mut self,
        parent_id: u64,
        spec_id: impl Into<String>,
        attach_kind: AttachKind,
        local_pos: DVec2,
        local_rot: f64,
        stage: u32,
    ) -> u64 {
        let id = self.next_instance_id;
        self.next_instance_id += 1;
        self.parts.push(PlacedPart {
            instance_id: id,
            spec_id: spec_id.into(),
            parent_id: Some(parent_id),
            attach_kind,
            local_pos,
            local_rot,
            stage,
            crossfeed: false,
            mirrored: attach_kind == AttachKind::RadialRight,
        });
        id
    }

    pub fn set_part_crossfeed(&mut self, part_id: u64, crossfeed: bool) {
        if let Some(p) = self.parts.iter_mut().find(|p| p.instance_id == part_id) {
            p.crossfeed = crossfeed;
        }
    }

    pub fn rotate_part(&mut self, part_id: u64, delta_rad: f64) {
        if let Some(p) = self.parts.iter_mut().find(|p| p.instance_id == part_id) {
            p.local_rot = normalize_angle(p.local_rot + delta_rad);
        }
    }

    pub fn toggle_part_mirrored(&mut self, part_id: u64) {
        if let Some(p) = self.parts.iter_mut().find(|p| p.instance_id == part_id) {
            p.mirrored = !p.mirrored;
        }
    }

    /// Detaches direct children of `part_id` up to `part_id`'s parent so `part_id` can move alone.
    pub fn reparent_children_to_parent(&mut self, part_id: u64) {
        let grand_parent = self
            .parts
            .iter()
            .find(|p| p.instance_id == part_id)
            .and_then(|p| p.parent_id);
        let Some(gp) = grand_parent else {
            return;
        };
        for p in &mut self.parts {
            if p.parent_id == Some(part_id) {
                p.parent_id = Some(gp);
            }
        }
    }

    pub fn remove_subtree(&mut self, target_id: u64) -> bool {
        let Some(target) = self.parts.iter().find(|p| p.instance_id == target_id) else {
            return false;
        };
        if target.parent_id.is_none() {
            return false;
        }
        let mut to_remove = HashSet::new();
        let mut queue = VecDeque::new();
        to_remove.insert(target_id);
        queue.push_back(target_id);
        while let Some(curr) = queue.pop_front() {
            for part in &self.parts {
                if part.parent_id == Some(curr) && to_remove.insert(part.instance_id) {
                    queue.push_back(part.instance_id);
                }
            }
        }
        self.parts.retain(|p| !to_remove.contains(&p.instance_id));
        true
    }

    pub fn duplicate_subtree(&mut self, target_id: u64, offset: DVec2) -> Option<u64> {
        let root = self
            .parts
            .iter()
            .find(|p| p.instance_id == target_id)?
            .clone();
        root.parent_id?;

        let mut order = Vec::new();
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        visited.insert(target_id);
        queue.push_back(target_id);

        while let Some(curr) = queue.pop_front() {
            if let Some(p) = self.parts.iter().find(|p| p.instance_id == curr) {
                order.push(p.clone());
                for c in &self.parts {
                    if c.parent_id == Some(curr) && visited.insert(c.instance_id) {
                        queue.push_back(c.instance_id);
                    }
                }
            }
        }

        let mut remap = HashMap::new();
        for orig in &order {
            let new_id = self.next_instance_id;
            self.next_instance_id += 1;
            remap.insert(orig.instance_id, new_id);
        }

        let new_root_id = remap.get(&target_id).copied()?;
        for orig in order {
            let new_id = remap.get(&orig.instance_id).copied()?;
            let new_parent = if orig.instance_id == target_id {
                orig.parent_id
            } else {
                orig.parent_id.and_then(|pid| remap.get(&pid).copied())
            };
            self.parts.push(PlacedPart {
                instance_id: new_id,
                spec_id: orig.spec_id,
                parent_id: new_parent,
                attach_kind: orig.attach_kind,
                local_pos: orig.local_pos + offset,
                local_rot: orig.local_rot,
                stage: orig.stage,
                crossfeed: orig.crossfeed,
                mirrored: orig.mirrored,
            });
        }
        Some(new_root_id)
    }

    #[must_use]
    pub fn find_mirror_twin(&self, part_id: u64) -> Option<u64> {
        let target = self.parts.iter().find(|p| p.instance_id == part_id)?;
        let opposite = match target.attach_kind {
            AttachKind::RadialLeft => AttachKind::RadialRight,
            AttachKind::RadialRight => AttachKind::RadialLeft,
            _ => return None,
        };
        self.parts
            .iter()
            .find(|p| {
                p.instance_id != part_id
                    && p.parent_id == target.parent_id
                    && p.spec_id == target.spec_id
                    && p.attach_kind == opposite
                    && (p.local_pos.y - target.local_pos.y).abs() < 0.08
            })
            .map(|p| p.instance_id)
    }

    #[must_use]
    pub fn is_in_subtree(&self, target_id: u64, candidate_id: u64) -> bool {
        let mut queue = VecDeque::new();
        let mut visited = HashSet::new();
        queue.push_back(target_id);
        visited.insert(target_id);
        while let Some(curr) = queue.pop_front() {
            if curr == candidate_id {
                return true;
            }
            for p in &self.parts {
                if p.parent_id == Some(curr) && visited.insert(p.instance_id) {
                    queue.push_back(p.instance_id);
                }
            }
        }
        false
    }

    pub fn translate_subtree(&mut self, target_id: u64, delta: DVec2) {
        let mut queue = VecDeque::new();
        let mut ids = HashSet::new();
        queue.push_back(target_id);
        ids.insert(target_id);
        while let Some(curr) = queue.pop_front() {
            for p in &self.parts {
                if p.parent_id == Some(curr) && ids.insert(p.instance_id) {
                    queue.push_back(p.instance_id);
                }
            }
        }
        for p in &mut self.parts {
            if ids.contains(&p.instance_id) {
                p.local_pos += delta;
            }
        }
    }
}

#[must_use]
#[allow(clippy::too_many_lines)]
pub fn default_part_catalog() -> PartCatalog {
    let mut cat = PartCatalog::new();
    cat.insert(PartSpec {
        id: String::from("cm_1a"),
        display_name: String::from("CM-1A Crew Capsule"),
        category: PartCategory::Command,
        dry_mass_kg: 950.0,
        shape: PartShape::Cone {
            bottom_width: 1.25,
            top_width: 0.55,
            height: 1.20,
        },
        kind: PartKind::CommandPod(PodSpec {
            reaction_torque_nm: 5.0,
            wheel_saturation_nms: 12.0,
            crewed: true,
            power_draw_w: 120.0,
            battery_wh: 1_200.0,
            comms_range_km: 2_500.0,
        }),
        diameter_m: 1.25,
        propellant: Propellant::None,
        stack_top: true,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.28,
        max_impact_m_s: 15.0,
        max_temp_k: 1_200.0,
    });
    cat.insert(PartSpec {
        id: String::from("iu_125"),
        display_name: String::from("IU-125 Avionics Ring"),
        category: PartCategory::Command,
        dry_mass_kg: 70.0,
        shape: PartShape::RoundedRect {
            width: 1.10,
            height: 0.42,
            corner_radius: 0.05,
        },
        kind: PartKind::CommandPod(PodSpec {
            reaction_torque_nm: 1.2,
            wheel_saturation_nms: 6.0,
            crewed: false,
            power_draw_w: 45.0,
            battery_wh: 360.0,
            comms_range_km: 15_000.0,
        }),
        diameter_m: 1.10,
        propellant: Propellant::None,
        stack_top: true,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.25,
        max_impact_m_s: 9.0,
        max_temp_k: 700.0,
    });
    cat.insert(PartSpec {
        id: String::from("rec_220"),
        display_name: String::from("REC-220 Main Canopy"),
        category: PartCategory::AeroAndThermal,
        dry_mass_kg: 40.0,
        shape: PartShape::Dome {
            width: 0.60,
            height: 0.34,
        },
        kind: PartKind::Parachute(ParachuteSpec {
            deployed_drag_area_m2: 240.0,
            max_deploy_mach: 0.7,
            max_deploy_q_pa: 8_000.0,
        }),
        diameter_m: 0.60,
        propellant: Propellant::None,
        stack_top: false,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.22,
        max_impact_m_s: 12.0,
        max_temp_k: 1_650.0,
    });
    cat.insert(PartSpec {
        id: String::from("tps_125"),
        display_name: String::from("TPS-125 Ablative Shield"),
        category: PartCategory::AeroAndThermal,
        dry_mass_kg: 55.0,
        shape: PartShape::HeatShield {
            width: 1.38,
            height: 0.24,
        },
        kind: PartKind::HeatShield(HeatShieldSpec {
            ablator_kg: 115.0,
            wake_shield_factor: 0.04,
            ablation_onset_k: 1_600.0,
            max_heat_flux_mw_m2: 18.0,
            max_heat_load_mj_m2: 350.0,
        }),
        diameter_m: 1.38,
        propellant: Propellant::None,
        stack_top: true,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.85,
        max_impact_m_s: 20.0,
        max_temp_k: 3_000.0,
    });
    cat.insert(PartSpec {
        id: String::from("nc_125"),
        display_name: String::from("NC-125 Tangent-Ogive Cap"),
        category: PartCategory::AeroAndThermal,
        dry_mass_kg: 40.0,
        shape: PartShape::Cone {
            bottom_width: 1.25,
            top_width: 0.14,
            height: 0.95,
        },
        kind: PartKind::NoseCone(NoseConeSpec {
            drag_reduction: 0.45,
            fineness_ratio: 2.0,
        }),
        diameter_m: 1.25,
        propellant: Propellant::None,
        stack_top: false,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.09,
        max_impact_m_s: 14.0,
        max_temp_k: 950.0,
    });
    cat.insert(PartSpec {
        id: String::from("rpx_1200"),
        display_name: String::from("RPX-1200 Upper Tank"),
        category: PartCategory::FuelTanks,
        dry_mass_kg: 110.0,
        shape: PartShape::RoundedRect {
            width: 1.25,
            height: 1.80,
            corner_radius: 0.08,
        },
        kind: PartKind::Tank(TankSpec {
            fuel_capacity_kg: 1_200.0,
        }),
        diameter_m: 1.25,
        propellant: Propellant::LoxRp1,
        stack_top: true,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.32,
        max_impact_m_s: 12.0,
        max_temp_k: 1_250.0,
    });
    cat.insert(PartSpec {
        id: String::from("rpx_3600"),
        display_name: String::from("RPX-3600 Core Tank"),
        category: PartCategory::FuelTanks,
        dry_mass_kg: 250.0,
        shape: PartShape::RoundedRect {
            width: 1.65,
            height: 3.40,
            corner_radius: 0.10,
        },
        kind: PartKind::Tank(TankSpec {
            fuel_capacity_kg: 3_600.0,
        }),
        diameter_m: 1.65,
        propellant: Propellant::LoxRp1,
        stack_top: true,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.34,
        max_impact_m_s: 12.0,
        max_temp_k: 1_250.0,
    });
    cat.insert(PartSpec {
        id: String::from("rpx_8200"),
        display_name: String::from("RPX-8200 Heavy Tank"),
        category: PartCategory::FuelTanks,
        dry_mass_kg: 500.0,
        shape: PartShape::RoundedRect {
            width: 2.20,
            height: 4.40,
            corner_radius: 0.12,
        },
        kind: PartKind::Tank(TankSpec {
            fuel_capacity_kg: 8_200.0,
        }),
        diameter_m: 2.20,
        propellant: Propellant::LoxRp1,
        stack_top: true,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.36,
        max_impact_m_s: 12.0,
        max_temp_k: 1_250.0,
    });
    cat.insert(PartSpec {
        id: String::from("h_28v"),
        display_name: String::from("H-28V Upper-Stage Engine"),
        category: PartCategory::Propulsion,
        dry_mass_kg: 85.0,
        shape: PartShape::Nozzle {
            mount_width: 1.15,
            throat_width: 0.48,
            bell_width: 0.98,
            height: 1.05,
        },
        kind: PartKind::Engine(EngineSpec {
            max_thrust_n: 28_000.0,
            isp_s: 330.0,
            gimbal_range_rad: 0.061,
            sea_level_thrust_n: Some(24_000.0),
            sea_level_isp_s: Some(220.0),
            vacuum_isp_s: Some(330.0),
            min_throttle: 0.30,
            restarts: 5,
        }),
        diameter_m: 1.15,
        propellant: Propellant::MmhNto,
        stack_top: true,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.42,
        max_impact_m_s: 10.0,
        max_temp_k: 1_550.0,
    });
    cat.insert(PartSpec {
        id: String::from("k_110s"),
        display_name: String::from("K-110S Gas-Generator Booster"),
        category: PartCategory::Propulsion,
        dry_mass_kg: 180.0,
        shape: PartShape::Nozzle {
            mount_width: 1.55,
            throat_width: 0.68,
            bell_width: 1.38,
            height: 1.45,
        },
        kind: PartKind::Engine(EngineSpec {
            max_thrust_n: 122_000.0,
            isp_s: 310.0,
            gimbal_range_rad: 0.061,
            sea_level_thrust_n: Some(110_000.0),
            sea_level_isp_s: Some(278.0),
            vacuum_isp_s: Some(310.0),
            min_throttle: 0.55,
            restarts: 2,
        }),
        diameter_m: 1.55,
        propellant: Propellant::LoxRp1,
        stack_top: true,
        stack_bottom: false,
        radial_attach: false,
        drag_coeff: 0.45,
        max_impact_m_s: 10.0,
        max_temp_k: 1_650.0,
    });
    cat.insert(PartSpec {
        id: String::from("sc_240s"),
        display_name: String::from("SC-240S Staged-Combustion Booster"),
        category: PartCategory::Propulsion,
        dry_mass_kg: 380.0,
        shape: PartShape::Nozzle {
            mount_width: 2.05,
            throat_width: 0.92,
            bell_width: 1.88,
            height: 1.75,
        },
        kind: PartKind::Engine(EngineSpec {
            max_thrust_n: 265_000.0,
            isp_s: 335.0,
            gimbal_range_rad: 0.070,
            sea_level_thrust_n: Some(240_000.0),
            sea_level_isp_s: Some(310.0),
            vacuum_isp_s: Some(335.0),
            min_throttle: 0.45,
            restarts: 2,
        }),
        diameter_m: 2.05,
        propellant: Propellant::LoxRp1,
        stack_top: true,
        stack_bottom: false,
        radial_attach: false,
        drag_coeff: 0.48,
        max_impact_m_s: 10.0,
        max_temp_k: 1_750.0,
    });
    cat.insert(PartSpec {
        id: String::from("srm_135"),
        display_name: String::from("SRM-135 Solid Strap-On"),
        category: PartCategory::Propulsion,
        dry_mass_kg: 380.0,
        shape: PartShape::Booster {
            width: 0.95,
            height: 3.60,
            nozzle_width: 0.86,
        },
        kind: PartKind::SolidBooster(SrbSpec {
            max_thrust_n: 135_000.0,
            isp_s: 240.0,
            fuel_capacity_kg: 1_950.0,
            vacuum_isp_s: 272.0,
            throttleable: false,
        }),
        diameter_m: 0.95,
        propellant: Propellant::Apcp,
        stack_top: true,
        stack_bottom: false,
        radial_attach: true,
        drag_coeff: 0.34,
        max_impact_m_s: 11.0,
        max_temp_k: 1_550.0,
    });
    cat.insert(PartSpec {
        id: String::from("rcs_4x250"),
        display_name: String::from("RCS-4x250 Thruster Quad"),
        category: PartCategory::Propulsion,
        dry_mass_kg: 14.0,
        shape: PartShape::RoundedRect {
            width: 0.36,
            height: 0.46,
            corner_radius: 0.06,
        },
        kind: PartKind::Rcs(RcsSpec {
            thrust_n: 1_000.0,
            isp_s: 290.0,
            nozzle_count: 4,
        }),
        diameter_m: 0.36,
        propellant: Propellant::MmhNto,
        stack_top: false,
        stack_bottom: false,
        radial_attach: true,
        drag_coeff: 0.18,
        max_impact_m_s: 12.0,
        max_temp_k: 1_500.0,
    });
    cat.insert(PartSpec {
        id: String::from("sep_125"),
        display_name: String::from("SEP-125 Interstage / Clampband"),
        category: PartCategory::Structural,
        dry_mass_kg: 60.0,
        shape: PartShape::RoundedRect {
            width: 1.35,
            height: 0.36,
            corner_radius: 0.04,
        },
        kind: PartKind::Decoupler(DecouplerSpec {
            ejection_impulse_ns: 900.0,
            crossfeed: false,
        }),
        diameter_m: 1.35,
        propellant: Propellant::None,
        stack_top: true,
        stack_bottom: true,
        radial_attach: false,
        drag_coeff: 0.30,
        max_impact_m_s: 14.0,
        max_temp_k: 1_350.0,
    });
    cat.insert(PartSpec {
        id: String::from("bsm_38"),
        display_name: String::from("BSM-38 Separation Strut Kit"),
        category: PartCategory::Structural,
        dry_mass_kg: 40.0,
        shape: PartShape::RoundedRect {
            width: 0.32,
            height: 0.90,
            corner_radius: 0.04,
        },
        kind: PartKind::Decoupler(DecouplerSpec {
            ejection_impulse_ns: 700.0,
            crossfeed: false,
        }),
        diameter_m: 0.32,
        propellant: Propellant::None,
        stack_top: false,
        stack_bottom: false,
        radial_attach: true,
        drag_coeff: 0.25,
        max_impact_m_s: 14.0,
        max_temp_k: 1_350.0,
    });
    cat.insert(PartSpec {
        id: String::from("lg_125"),
        display_name: String::from("LG-125 Telescoping Gear"),
        category: PartCategory::Structural,
        dry_mass_kg: 60.0,
        shape: PartShape::LandingStrut {
            width: 0.65,
            height: 1.45,
            foot_span: 0.95,
        },
        kind: PartKind::LandingLeg(LandingLegSpec {
            impact_tolerance_m_s: 5.0,
            crush_core_limit_m_s: 10.0,
        }),
        diameter_m: 0.95,
        propellant: Propellant::None,
        stack_top: false,
        stack_bottom: false,
        radial_attach: true,
        drag_coeff: 0.20,
        max_impact_m_s: 8.0,
        max_temp_k: 1_650.0,
    });
    cat.insert(PartSpec {
        id: String::from("fin_62"),
        display_name: String::from("FIN-62 Fixed Stabilizer"),
        category: PartCategory::AeroAndThermal,
        dry_mass_kg: 20.0,
        shape: PartShape::Fin {
            root_chord: 1.15,
            tip_chord: 0.42,
            span: 0.78,
            sweep: 0.55,
        },
        kind: PartKind::Fin(FinSpec {
            lift_area_m2: 0.62,
            actuated: false,
        }),
        diameter_m: 0.78,
        propellant: Propellant::None,
        stack_top: false,
        stack_bottom: false,
        radial_attach: true,
        drag_coeff: 0.14,
        max_impact_m_s: 12.0,
        max_temp_k: 1_100.0,
    });
    cat
}

#[must_use]
pub fn starter_two_stage_blueprint(catalog: &PartCatalog) -> VesselBlueprint {
    let mut bp = VesselBlueprint::new("Kepler-I Orbital");
    let pod_id = bp.add_root("cm_1a", 1);

    let pod_bottom = catalog
        .get("cm_1a")
        .map_or(-0.6, |s| s.shape.bottom_offset().y);
    let small_tank_height = catalog
        .get("rpx_1200")
        .map_or(1.8, |s| s.shape.bounding_size().y);
    let small_tank_y = pod_bottom - 0.5 * small_tank_height;
    let small_tank_id = bp.attach_child(
        pod_id,
        "rpx_1200",
        AttachKind::StackBottom,
        DVec2::new(0.0, small_tank_y),
        0.0,
        1,
    );

    let orbital_engine_height = catalog
        .get("h_28v")
        .map_or(1.05, |s| s.shape.bounding_size().y);
    let orbital_engine_y = small_tank_y - 0.5 * small_tank_height - 0.5 * orbital_engine_height;
    let orbital_engine_id = bp.attach_child(
        small_tank_id,
        "h_28v",
        AttachKind::StackBottom,
        DVec2::new(0.0, orbital_engine_y),
        0.0,
        1,
    );

    let stack_decoupler_height = catalog
        .get("sep_125")
        .map_or(0.36, |s| s.shape.bounding_size().y);
    let stack_decoupler_y =
        orbital_engine_y - 0.5 * orbital_engine_height - 0.5 * stack_decoupler_height;
    let stack_decoupler_id = bp.attach_child(
        orbital_engine_id,
        "sep_125",
        AttachKind::StackBottom,
        DVec2::new(0.0, stack_decoupler_y),
        0.0,
        1,
    );

    let large_tank_height = catalog
        .get("rpx_3600")
        .map_or(3.4, |s| s.shape.bounding_size().y);
    let large_tank_width = catalog
        .get("rpx_3600")
        .map_or(1.65, |s| s.shape.bounding_size().x);
    let large_tank_y = stack_decoupler_y - 0.5 * stack_decoupler_height - 0.5 * large_tank_height;
    let large_tank_id = bp.attach_child(
        stack_decoupler_id,
        "rpx_3600",
        AttachKind::StackBottom,
        DVec2::new(0.0, large_tank_y),
        0.0,
        0,
    );

    let fin_span = catalog
        .get("fin_62")
        .map_or(0.78, |s| s.shape.bounding_size().x);
    let fin_y = large_tank_y - 0.30 * large_tank_height;
    bp.attach_child(
        large_tank_id,
        "fin_62",
        AttachKind::RadialLeft,
        DVec2::new(-0.5 * large_tank_width - 0.5 * fin_span, fin_y),
        0.0,
        0,
    );
    bp.attach_child(
        large_tank_id,
        "fin_62",
        AttachKind::RadialRight,
        DVec2::new(0.5 * large_tank_width + 0.5 * fin_span, fin_y),
        0.0,
        0,
    );

    let booster_engine_height = catalog
        .get("k_110s")
        .map_or(1.45, |s| s.shape.bounding_size().y);
    let booster_engine_y = large_tank_y - 0.5 * large_tank_height - 0.5 * booster_engine_height;
    bp.attach_child(
        large_tank_id,
        "k_110s",
        AttachKind::StackBottom,
        DVec2::new(0.0, booster_engine_y),
        0.0,
        0,
    );

    bp
}

#[must_use]
#[allow(clippy::too_many_lines)]
pub fn lunar_capable_blueprint(catalog: &PartCatalog) -> VesselBlueprint {
    let mut bp = VesselBlueprint::new("Moon Explorer III");
    let pod_id = bp.add_root("cm_1a", 3);

    let size_of = |id: &str, fallback: DVec2| -> DVec2 {
        catalog
            .get(id)
            .map_or(fallback, |s| s.shape.bounding_size())
    };

    let pod_sz = size_of("cm_1a", DVec2::new(1.25, 1.20));
    let chute_sz = size_of("rec_220", DVec2::new(0.60, 0.34));
    bp.attach_child(
        pod_id,
        "rec_220",
        AttachKind::StackTop,
        DVec2::new(0.0, 0.5 * pod_sz.y + 0.5 * chute_sz.y),
        0.0,
        3,
    );

    let shield_sz = size_of("tps_125", DVec2::new(1.38, 0.24));
    let shield_y = -0.5 * pod_sz.y - 0.5 * shield_sz.y;
    let shield_id = bp.attach_child(
        pod_id,
        "tps_125",
        AttachKind::StackBottom,
        DVec2::new(0.0, shield_y),
        0.0,
        2,
    );

    let dec_sz = size_of("sep_125", DVec2::new(1.35, 0.36));
    let dec_top_y = shield_y - 0.5 * shield_sz.y - 0.5 * dec_sz.y;
    let dec_top_id = bp.attach_child(
        shield_id,
        "sep_125",
        AttachKind::StackBottom,
        DVec2::new(0.0, dec_top_y),
        0.0,
        2,
    );

    let small_tank_size = size_of("rpx_1200", DVec2::new(1.25, 1.80));
    let small_tank_y = dec_top_y - 0.5 * dec_sz.y - 0.5 * small_tank_size.y;
    let small_tank_id = bp.attach_child(
        dec_top_id,
        "rpx_1200",
        AttachKind::StackBottom,
        DVec2::new(0.0, small_tank_y),
        0.0,
        1,
    );

    let eo_sz = size_of("h_28v", DVec2::new(1.15, 1.05));
    let orbital_engine_y = small_tank_y - 0.5 * small_tank_size.y - 0.5 * eo_sz.y;
    let orbital_engine_id = bp.attach_child(
        small_tank_id,
        "h_28v",
        AttachKind::StackBottom,
        DVec2::new(0.0, orbital_engine_y),
        0.0,
        1,
    );

    let dec_mid_y = orbital_engine_y - 0.5 * eo_sz.y - 0.5 * dec_sz.y;
    let dec_mid_id = bp.attach_child(
        orbital_engine_id,
        "sep_125",
        AttachKind::StackBottom,
        DVec2::new(0.0, dec_mid_y),
        0.0,
        1,
    );

    let heavy_tank_size = size_of("rpx_8200", DVec2::new(2.20, 4.40));
    let heavy_tank_y = dec_mid_y - 0.5 * dec_sz.y - 0.5 * heavy_tank_size.y;
    let heavy_tank_id = bp.attach_child(
        dec_mid_id,
        "rpx_8200",
        AttachKind::StackBottom,
        DVec2::new(0.0, heavy_tank_y),
        0.0,
        0,
    );

    let heavy_engine_size = size_of("sc_240s", DVec2::new(2.05, 1.75));
    let heavy_engine_y = heavy_tank_y - 0.5 * heavy_tank_size.y - 0.5 * heavy_engine_size.y;
    bp.attach_child(
        heavy_tank_id,
        "sc_240s",
        AttachKind::StackBottom,
        DVec2::new(0.0, heavy_engine_y),
        0.0,
        0,
    );

    let fin_sz = size_of("fin_62", DVec2::new(0.78, 1.15));
    let fin_y = heavy_tank_y - 0.34 * heavy_tank_size.y;
    bp.attach_child(
        heavy_tank_id,
        "fin_62",
        AttachKind::RadialLeft,
        DVec2::new(-0.5 * heavy_tank_size.x - 0.5 * fin_sz.x, fin_y),
        0.0,
        0,
    );
    bp.attach_child(
        heavy_tank_id,
        "fin_62",
        AttachKind::RadialRight,
        DVec2::new(0.5 * heavy_tank_size.x + 0.5 * fin_sz.x, fin_y),
        0.0,
        0,
    );

    bp
}

#[must_use]
#[allow(clippy::too_many_lines)]
pub fn analyze_blueprint(bp: &VesselBlueprint, catalog: &PartCatalog) -> BlueprintAnalysis {
    let mut wet_mass = 0.0;
    let mut dry_mass = 0.0;
    let mut fuel_mass = 0.0;
    let mut weighted_pos = DVec2::ZERO;
    let mut cop_weight_sum = 0.0;
    let mut cop_weighted_pos = DVec2::ZERO;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for part in &bp.parts {
        let Some(spec) = catalog.get(&part.spec_id) else {
            continue;
        };
        let m = spec.full_mass_kg();
        wet_mass += m;
        dry_mass += spec.dry_mass_kg;
        fuel_mass += spec.fuel_capacity_kg();
        weighted_pos += part.local_pos * m;

        let sz = spec.shape.bounding_size();
        min_y = min_y.min(part.local_pos.y - 0.5 * sz.y);
        max_y = max_y.max(part.local_pos.y + 0.5 * sz.y);

        let aero_w = match spec.kind {
            PartKind::Fin(f) => f.lift_area_m2 * 3.8,
            _ => spec.drag_coeff * sz.x.max(0.2),
        };
        cop_weight_sum += aero_w;
        cop_weighted_pos += part.local_pos * aero_w;
    }

    let center_of_mass_local = if wet_mass > 1.0e-9 {
        weighted_pos / wet_mass
    } else {
        DVec2::ZERO
    };
    let center_of_pressure_local = if cop_weight_sum > 1.0e-9 {
        cop_weighted_pos / cop_weight_sum
    } else {
        center_of_mass_local
    };

    let mut moi = 0.0;
    for part in &bp.parts {
        let Some(spec) = catalog.get(&part.spec_id) else {
            continue;
        };
        let m = spec.full_mass_kg();
        let d2 = (part.local_pos - center_of_mass_local).length_squared();
        moi += m * (spec.shape.unit_moi() + d2);
    }

    let active_stage = bp
        .parts
        .iter()
        .filter(|p| {
            catalog
                .get(&p.spec_id)
                .is_some_and(|s| matches!(s.kind, PartKind::Engine(_) | PartKind::SolidBooster(_)))
        })
        .map(|p| p.stage)
        .min()
        .unwrap_or(0);

    let mut net_torque = 0.0;
    for part in &bp.parts {
        let Some(spec) = catalog.get(&part.spec_id) else {
            continue;
        };
        if part.stage != active_stage {
            continue;
        }
        let thrust = match spec.kind {
            PartKind::Engine(eng) => eng.max_thrust_n,
            PartKind::SolidBooster(srb) => srb.max_thrust_n,
            _ => 0.0,
        };
        if thrust > 0.0 {
            let r = part.local_pos - center_of_mass_local;
            let force = DVec2::Y.rotate(part.local_rot) * thrust;
            net_torque += r.cross(force);
        }
    }

    let stages = compute_stage_tsiolkovsky(bp, catalog);
    let total_delta_v_m_s = stages.iter().map(|s| s.delta_v_m_s).sum();
    let tip_over_warning = net_torque.abs() > TIP_OVER_TORQUE_WARN_NM;
    let stack_len = (max_y - min_y).max(0.0);
    let aero_unstable =
        stack_len > 2.2 && center_of_pressure_local.y > center_of_mass_local.y + 0.15;

    let warnings = build_preflight_warnings(
        bp,
        catalog,
        &stages,
        tip_over_warning,
        net_torque,
        aero_unstable,
    );

    BlueprintAnalysis {
        wet_mass_kg: wet_mass,
        dry_mass_kg: dry_mass,
        fuel_mass_kg: fuel_mass,
        com_local: center_of_mass_local,
        cop_local: center_of_pressure_local,
        aero_unstable,
        moi_kg_m2: moi.max(1.0),
        net_thrust_torque_nm: net_torque,
        tip_over_warning,
        total_delta_v_m_s,
        stages,
        warnings,
    }
}

fn build_preflight_warnings(
    bp: &VesselBlueprint,
    catalog: &PartCatalog,
    stages: &[StageSummary],
    tip_over_warning: bool,
    net_torque: f64,
    aero_unstable: bool,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if tip_over_warning {
        warnings.push(format!("Tip-over thrust torque ({net_torque:+.0} N*m)"));
    }
    if aero_unstable {
        warnings.push(String::from("CoP is above CoM - add tail fins"));
    }

    if let Some(s0) = stages.first() {
        if s0.thrust_n <= 1.0 {
            warnings.push(String::from("First active stage has no thrust"));
        } else if s0.twr_surface < 1.05 {
            warnings.push(format!("Low liftoff TWR ({:.2} < 1.05)", s0.twr_surface));
        }
    } else {
        warnings.push(String::from("No propulsion stages configured"));
    }

    let alive_all: HashSet<u64> = bp.parts.iter().map(|p| p.instance_id).collect();
    for p in &bp.parts {
        if let Some(spec) = catalog.get(&p.spec_id)
            && matches!(spec.kind, PartKind::Engine(_))
            && reachable_fuel_tanks_blueprint(&bp.parts, &alive_all, p.instance_id, catalog)
                .is_empty()
        {
            warnings.push(format!("{} has no reachable fuel", spec.display_name));
            break;
        }
    }

    let has_crewed_pod = bp.parts.iter().any(|p| {
        catalog
            .get(&p.spec_id)
            .is_some_and(|s| matches!(s.kind, PartKind::CommandPod(pod) if pod.crewed))
    });
    if has_crewed_pod {
        let has_chute = bp.parts.iter().any(|p| {
            catalog
                .get(&p.spec_id)
                .is_some_and(|s| matches!(s.kind, PartKind::Parachute(_)))
        });
        let has_shield = bp.parts.iter().any(|p| {
            catalog
                .get(&p.spec_id)
                .is_some_and(|s| matches!(s.kind, PartKind::HeatShield(_)))
        });
        if !has_chute {
            warnings.push(String::from("Crewed pod lacks a parachute"));
        }
        if !has_shield {
            warnings.push(String::from("Crewed pod lacks a heat shield"));
        }
    }

    warnings
}

#[allow(clippy::too_many_lines)]
fn compute_stage_tsiolkovsky(bp: &VesselBlueprint, catalog: &PartCatalog) -> Vec<StageSummary> {
    if bp.parts.is_empty() {
        return Vec::new();
    }

    let max_stage = bp.parts.iter().map(|p| p.stage).max().unwrap_or(0);
    let mut alive: HashSet<u64> = bp.parts.iter().map(|p| p.instance_id).collect();
    let mut fuel_left: HashMap<u64, f64> = bp
        .parts
        .iter()
        .map(|p| {
            let f = catalog
                .get(&p.spec_id)
                .map_or(0.0, PartSpec::fuel_capacity_kg);
            (p.instance_id, f)
        })
        .collect();

    let mut summaries = Vec::new();

    for st in 0..=max_stage {
        let fired_decouplers: Vec<u64> = bp
            .parts
            .iter()
            .filter(|p| {
                alive.contains(&p.instance_id)
                    && p.stage == st
                    && catalog
                        .get(&p.spec_id)
                        .is_some_and(|s| matches!(s.kind, PartKind::Decoupler(_)))
            })
            .map(|p| p.instance_id)
            .collect();

        let has_decoupler = !fired_decouplers.is_empty();

        for stack_decoupler_id in fired_decouplers {
            let mut queue = VecDeque::new();
            for p in &bp.parts {
                if alive.contains(&p.instance_id) && p.parent_id == Some(stack_decoupler_id) {
                    queue.push_back(p.instance_id);
                }
            }
            while let Some(drop_id) = queue.pop_front() {
                if alive.remove(&drop_id) {
                    for child in &bp.parts {
                        if alive.contains(&child.instance_id) && child.parent_id == Some(drop_id) {
                            queue.push_back(child.instance_id);
                        }
                    }
                }
            }
        }

        let active_engines: Vec<(&PlacedPart, EngineSpec)> = bp
            .parts
            .iter()
            .filter(|p| alive.contains(&p.instance_id) && p.stage == st)
            .filter_map(|p| {
                let spec = catalog.get(&p.spec_id)?;
                if let PartKind::Engine(eng) = spec.kind {
                    Some((p, eng))
                } else {
                    None
                }
            })
            .collect();

        let active_srbs: Vec<(&PlacedPart, SrbSpec)> = bp
            .parts
            .iter()
            .filter(|p| alive.contains(&p.instance_id) && p.stage == st)
            .filter_map(|p| {
                let spec = catalog.get(&p.spec_id)?;
                if let PartKind::SolidBooster(srb) = spec.kind {
                    Some((p, srb))
                } else {
                    None
                }
            })
            .collect();

        let wet_mass: f64 = bp
            .parts
            .iter()
            .filter(|p| alive.contains(&p.instance_id))
            .map(|p| {
                let dry = catalog.get(&p.spec_id).map_or(0.0, |s| s.dry_mass_kg);
                let fuel = fuel_left.get(&p.instance_id).copied().unwrap_or(0.0);
                dry + fuel
            })
            .sum();

        let mut stage_fuel = 0.0;
        let mut total_thrust = 0.0;
        let mut total_mdot = 0.0;

        if !active_engines.is_empty() {
            let mut reachable_tanks = HashSet::new();
            for (eng_part, eng) in &active_engines {
                total_thrust += eng.max_thrust_n;
                if eng.isp_s > 0.0 {
                    total_mdot += eng.max_thrust_n / (eng.isp_s * G0);
                }
                for tank_id in
                    reachable_fuel_tanks_blueprint(&bp.parts, &alive, eng_part.instance_id, catalog)
                {
                    reachable_tanks.insert(tank_id);
                }
            }
            for tank_id in reachable_tanks {
                if let Some(f) = fuel_left.get_mut(&tank_id) {
                    stage_fuel += *f;
                    *f = 0.0;
                }
            }
        }

        for (srb_part, srb) in &active_srbs {
            total_thrust += srb.max_thrust_n;
            if srb.isp_s > 0.0 {
                total_mdot += srb.max_thrust_n / (srb.isp_s * G0);
            }
            if let Some(f) = fuel_left.get_mut(&srb_part.instance_id) {
                stage_fuel += *f;
                *f = 0.0;
            }
        }

        let dry_after_burn = (wet_mass - stage_fuel).max(1.0e-6);
        let isp_eff = if total_mdot > 1.0e-9 {
            total_thrust / (total_mdot * G0)
        } else {
            0.0
        };
        let delta_v = if wet_mass > dry_after_burn && isp_eff > 0.0 {
            isp_eff * G0 * (wet_mass / dry_after_burn).ln()
        } else {
            0.0
        };

        let twr = if wet_mass > 1.0e-6 {
            total_thrust / (wet_mass * KEPLER_PRIME_SURFACE_G)
        } else {
            0.0
        };

        if !active_engines.is_empty() || !active_srbs.is_empty() || has_decoupler {
            summaries.push(StageSummary {
                stage: st,
                wet_mass_kg: wet_mass,
                dry_mass_kg: dry_after_burn,
                fuel_kg: stage_fuel,
                thrust_n: total_thrust,
                twr_surface: twr,
                delta_v_m_s: delta_v,
                has_decoupler,
            });
        }
    }

    summaries
}

fn reachable_fuel_tanks_blueprint(
    parts: &[PlacedPart],
    alive: &HashSet<u64>,
    start_id: u64,
    catalog: &PartCatalog,
) -> Vec<u64> {
    let by_id: HashMap<u64, &PlacedPart> = parts
        .iter()
        .filter(|p| alive.contains(&p.instance_id))
        .map(|p| (p.instance_id, p))
        .collect();

    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    let mut tanks = Vec::new();
    visited.insert(start_id);
    queue.push_back(start_id);

    while let Some(curr) = queue.pop_front() {
        let Some(&curr_part) = by_id.get(&curr) else {
            continue;
        };
        if let Some(spec) = catalog.get(&curr_part.spec_id) {
            if matches!(spec.kind, PartKind::Tank(_)) {
                tanks.push(curr);
            }
            if let PartKind::Decoupler(dec) = spec.kind
                && !(dec.crossfeed || curr_part.crossfeed)
                && curr != start_id
            {
                continue;
            }
        }

        if let Some(pid) = curr_part.parent_id
            && by_id.contains_key(&pid)
            && visited.insert(pid)
        {
            queue.push_back(pid);
        }

        for (&cid, &cpart) in &by_id {
            if cpart.parent_id == Some(curr) && visited.insert(cid) {
                queue.push_back(cid);
            }
        }
    }

    tanks
}

// ---------- TESTS

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_rocket_analysis_matches_two_stage_expectations() {
        let cat = default_part_catalog();
        let bp = starter_two_stage_blueprint(&cat);
        let analysis = analyze_blueprint(&bp, &cat);
        assert!(analysis.total_delta_v_m_s > 4_600.0);
        assert!(!analysis.tip_over_warning);
        assert!(!analysis.aero_unstable);
        assert_eq!(analysis.stages.len(), 2);
        assert!(analysis.stages[0].twr_surface > 1.5);
    }

    #[test]
    fn lunar_rocket_exceeds_moon_transfer_delta_v() {
        let cat = default_part_catalog();
        let bp = lunar_capable_blueprint(&cat);
        let analysis = analyze_blueprint(&bp, &cat);
        assert!(analysis.total_delta_v_m_s > 5_200.0);
        assert!(!analysis.tip_over_warning);
    }

    #[test]
    fn off_axis_engine_triggers_tip_over_torque_warning() {
        let cat = default_part_catalog();
        let mut bp = VesselBlueprint::new("Asymmetric");
        let pod = bp.add_root("cm_1a", 0);
        bp.attach_child(
            pod,
            "h_28v",
            AttachKind::RadialRight,
            DVec2::new(1.2, -0.5),
            0.0,
            0,
        );
        let analysis = analyze_blueprint(&bp, &cat);
        assert!(analysis.tip_over_warning);
        assert!(analysis.net_thrust_torque_nm.abs() > TIP_OVER_TORQUE_WARN_NM);
    }

    #[test]
    fn crossfeed_enabled_radial_decoupler_shares_fuel() {
        let cat = default_part_catalog();
        let mut bp = VesselBlueprint::new("Asparagus");
        let pod = bp.add_root("iu_125", 0);
        let core_tank = bp.attach_child(
            pod,
            "rpx_1200",
            AttachKind::StackBottom,
            DVec2::new(0.0, -1.11),
            0.0,
            0,
        );
        bp.attach_child(
            core_tank,
            "h_28v",
            AttachKind::StackBottom,
            DVec2::new(0.0, -2.53),
            0.0,
            0,
        );
        let pylon = bp.attach_child(
            core_tank,
            "bsm_38",
            AttachKind::RadialLeft,
            DVec2::new(-0.785, -1.11),
            0.0,
            1,
        );
        bp.set_part_crossfeed(pylon, true);
        bp.attach_child(
            pylon,
            "rpx_1200",
            AttachKind::RadialLeft,
            DVec2::new(-1.57, -1.11),
            0.0,
            1,
        );
        let analysis = analyze_blueprint(&bp, &cat);
        assert!((analysis.stages[0].fuel_kg - 2_400.0).abs() < 1.0e-6);
    }

    #[test]
    fn engine_performance_interpolates_sea_level_and_vacuum() {
        let engine = EngineSpec {
            max_thrust_n: 100_000.0,
            isp_s: 300.0,
            gimbal_range_rad: 0.05,
            sea_level_thrust_n: Some(80_000.0),
            sea_level_isp_s: Some(260.0),
            vacuum_isp_s: Some(300.0),
            min_throttle: 0.4,
            restarts: 2,
        };
        assert!((engine.thrust_at_pressure_n(101_325.0) - 80_000.0).abs() < 1.0e-9);
        assert!((engine.thrust_at_pressure_n(0.0) - 100_000.0).abs() < 1.0e-9);
        assert!((engine.isp_at_pressure_s(101_325.0) - 260.0).abs() < 1.0e-9);
        assert!((engine.isp_at_pressure_s(0.0) - 300.0).abs() < 1.0e-9);
        assert!((engine.thrust_at_pressure_n(50_662.5) - 90_000.0).abs() < 1.0e-9);
    }
}
