//! @file flight_hud.rs
//!
//! @version 1.3.0
//! @author BleckWolf25
//! @license MIT
//!
//! @summary Flight HUD, 2D Navball attitude ring, SAS mode selector, map badges, and pause/recover UI
//!
//! @description
//! Renders the ASCII-safe interactive flight telemetry panel, clickable SAS mode buttons, RCS,
//! vessel/focus controls, screen-projected map badges, 2D Navball attitude ring gizmo, and the
//! Escape pause, revert-to-launch, revert-to-VAB, and vessel recovery summary modal.
//!
//! @since 21/11/2026
//! @updated 22/11/2026
// The project header uses bare author metadata rather than doc-markdown code formatting.
#![allow(clippy::doc_markdown)]

// ---------- IMPORTS

use crate::camera::CameraZoomState;
use crate::flight::{FlightEntity, FlightSimState};
use crate::part_icons::{PartIconRegistry, UiIconKind};
use crate::state::{
    CameraFocusState, CameraFocusTarget, FlightClock, FloatingOrigin, GameMode, uniform_border,
    world_to_render_vec2,
};
use crate::ui_kit::{
    BORDER_SELECTED, BTN_BG, BTN_BG_HOVER, BTN_BG_PRESSED, BTN_BORDER, CARD_BG, MODAL_BACKDROP,
    PANEL_BG, PANEL_BG_DEEP, TRACK_BG, Tooltip, UI_ACCENT, UI_DIM, UI_OK, UI_TEXT,
};
use crate::window_bar::WindowTopInset;
use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{
    Activate, Button, Slider, SliderOrientation, SliderRange, SliderThumb, SliderValue, ValueChange,
};
use kepler_core::{ApsisKind, DVec2, SasMode, body::dominant_body, compute_hohmann_transfer};

// ---------- CONSTANTS

const BADGE_SLOTS: usize = 7;

// ---------- TYPES

#[derive(Component)]
pub struct FlightHudText;

#[derive(Component)]
pub struct FlightMissionFeedbackText;

#[derive(Component)]
pub struct FlightMissionFeedbackLabel;

#[derive(Component)]
pub struct MissionChecklistPanel;

#[derive(Resource, Default)]
pub struct MissionChecklistState {
    completed: [bool; MissionGoal::ALL.len()],
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct MissionChecklistIcon(MissionGoal);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub struct MissionChecklistText(MissionGoal);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MissionGoal {
    Launch,
    Orbit,
    Transfer,
    MoonOrbit,
    Recover,
}

impl MissionGoal {
    const ALL: [Self; 5] = [
        Self::Launch,
        Self::Orbit,
        Self::Transfer,
        Self::MoonOrbit,
        Self::Recover,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Launch => "Launch from the pad",
            Self::Orbit => "Reach a stable low orbit",
            Self::Transfer => "Plan a TLI transfer to Moon",
            Self::MoonOrbit => "Enter lunar orbit",
            Self::Recover => "Land and recover",
        }
    }

    const fn icon(complete: bool) -> UiIconKind {
        if complete {
            UiIconKind::ChecklistComplete
        } else {
            UiIconKind::ChecklistPending
        }
    }
}

fn mission_goal_completion(flight: &FlightSimState) -> [bool; MissionGoal::ALL.len()] {
    let active_vessel = flight.world.active_vessel();
    let moon_orbit = flight
        .world
        .active_vessel_id
        .and_then(|id| flight.world.vessel_orbit_elements(id))
        .is_some_and(|elements| {
            flight.mission_phase == 2
                && elements.bound
                && flight
                    .world
                    .bodies
                    .iter()
                    .any(|body| body.id == elements.body_id && body.name == "Moon")
        });

    [
        mission_has_launched(
            flight.mission_phase,
            active_vessel.is_some_and(|vessel| !vessel.landed),
        ),
        flight.mission_phase == 2,
        flight.maneuver.enabled,
        moon_orbit,
        flight.recovered_summary,
    ]
}

fn mission_has_launched(mission_phase: u8, airborne: bool) -> bool {
    (1..=4).contains(&mission_phase) || airborne
}

fn latch_mission_progress(
    completed: &mut [bool; MissionGoal::ALL.len()],
    current: [bool; MissionGoal::ALL.len()],
    reset: bool,
) {
    if reset {
        completed.fill(false);
    } else {
        for (complete, achieved) in completed.iter_mut().zip(current) {
            *complete |= achieved;
        }
    }
}

fn spawn_mission_checklist(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    enabled: bool,
) {
    parent
        .spawn((
            MissionChecklistPanel,
            Pickable::IGNORE,
            Node {
                display: if enabled {
                    Display::Flex
                } else {
                    Display::None
                },
                flex_direction: FlexDirection::Column,
                row_gap: px(7.0),
                padding: UiRect::top(px(4.0)),
                ..default()
            },
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("MISSION OBJECTIVES"),
                TextFont::from_font_size(10.0),
                TextColor(UI_ACCENT),
                Pickable::IGNORE,
            ));

            for goal in MissionGoal::ALL {
                panel
                    .spawn((
                        MissionChecklistText(goal),
                        Pickable::IGNORE,
                        Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: px(7.0),
                            ..default()
                        },
                    ))
                    .with_children(|row| {
                        if let Some(handle) = icons.ui_icons.get(&MissionGoal::icon(false)) {
                            row.spawn((
                                MissionChecklistIcon(goal),
                                ImageNode {
                                    image: handle.clone(),
                                    color: UI_DIM,
                                    ..default()
                                },
                                Pickable::IGNORE,
                                Node {
                                    width: px(15.0),
                                    height: px(15.0),
                                    min_width: px(15.0),
                                    min_height: px(15.0),
                                    ..default()
                                },
                            ));
                        }
                        row.spawn((
                            Text::new(goal.label()),
                            TextFont::from_font_size(11.0),
                            TextColor(UI_DIM),
                            Pickable::IGNORE,
                        ));
                    });
            }
        });
}

pub fn update_mission_checklist(
    flight: Res<'_, FlightSimState>,
    icons: Res<'_, PartIconRegistry>,
    mut progress: ResMut<'_, MissionChecklistState>,
    mut panel: Query<'_, '_, &mut Node, With<MissionChecklistPanel>>,
    mut goal_icons: Query<'_, '_, (&MissionChecklistIcon, &mut ImageNode)>,
    mut goal_texts: Query<'_, '_, (&MissionChecklistText, &mut TextColor)>,
) {
    let current = mission_goal_completion(&flight);
    latch_mission_progress(
        &mut progress.completed,
        current,
        flight.staging_count == 0 && flight.mission_phase == 5,
    );

    if let Ok(mut node) = panel.single_mut() {
        node.display = if flight.show_tutorial {
            Display::Flex
        } else {
            Display::None
        };
    }

    let active = progress.completed.iter().position(|complete| !complete);
    for (icon, mut image) in &mut goal_icons {
        let index = MissionGoal::ALL.iter().position(|goal| *goal == icon.0);
        let complete = index.is_some_and(|index| progress.completed[index]);
        let kind = MissionGoal::icon(complete);
        if let Some(handle) = icons.ui_icons.get(&kind)
            && image.image != *handle
        {
            image.image = handle.clone();
        }
        let color = if complete {
            UI_OK
        } else if index == active {
            UI_ACCENT
        } else {
            UI_DIM
        };
        if image.color != color {
            image.color = color;
        }
    }
    for (goal, mut text_color) in &mut goal_texts {
        let index = MissionGoal::ALL.iter().position(|item| *item == goal.0);
        let complete = index.is_some_and(|index| progress.completed[index]);
        let color = if complete {
            UI_OK
        } else if index == active {
            UI_TEXT
        } else {
            UI_DIM
        };
        if text_color.0 != color {
            text_color.0 = color;
        }
    }
}

#[derive(Component)]
pub struct FlightNavText;

#[derive(Component)]
pub struct FlightControlsText;

#[derive(Component)]
pub struct SasModeButton(pub SasMode);

#[derive(Component)]
pub struct SasToggleButton;

#[derive(Component)]
pub struct RcsToggleButton;

#[derive(Component)]
pub struct FlightPauseModal;

#[derive(Component)]
pub struct PauseSummaryText;

#[derive(Component)]
pub struct RecoverButtonMarker;

#[derive(Component)]
pub struct FlightMapBadge(pub usize);

#[derive(Component)]
pub struct ThrottleThumb;

#[derive(Component)]
pub struct ThrottlePercentText;

#[derive(Component)]
pub struct OnScreenControls;

#[derive(Component)]
pub struct RcsPad;

#[derive(Component)]
pub struct RcsTranslationButton(pub DVec2);

#[derive(Component)]
pub struct SteerButton(pub f64);

#[derive(Component)]
pub struct FuelGaugeFill;

#[derive(Component)]
pub struct FlightSimBarText;

#[derive(Clone, Copy)]
pub enum FlightUiAction {
    TriggerStage,
    ArmChute,
    ToggleSas,
    SetSasMode(SasMode),
    ToggleRcs,
    ToggleOnScreenControls,
    ToggleTelemetryDetails,
    ThrottleOff,
    ThrottleMax,
    WarpSlower,
    WarpFaster,
    TogglePause,
    PlanMoon,
    ClearManeuver,
    CycleVessel,
    CycleFocus,
    ToggleControlsHelp,
    Resume,
    RevertToLaunchpad,
    ReturnToVab,
    ReturnToMenu,
    RecoverVessel,
}

type PauseSummaryTextQuery<'w, 's> = Query<
    'w,
    's,
    &'static mut Text,
    (
        With<PauseSummaryText>,
        Without<FlightHudText>,
        Without<FlightNavText>,
        Without<FlightMissionFeedbackText>,
        Without<FlightMissionFeedbackLabel>,
        Without<FlightSimBarText>,
        Without<FlightMapBadge>,
    ),
>;

type RecoverButtonQuery<'w, 's> = Query<
    'w,
    's,
    &'static mut Node,
    (
        With<RecoverButtonMarker>,
        Without<FlightPauseModal>,
        Without<FlightControlsText>,
        Without<FlightMissionFeedbackText>,
        Without<OnScreenControls>,
        Without<RcsPad>,
        Without<FuelGaugeFill>,
        Without<FlightMapBadge>,
    ),
>;

type RcsToggleBorderQuery<'w, 's> = Query<
    'w,
    's,
    &'static mut BorderColor,
    (
        With<RcsToggleButton>,
        Without<SasModeButton>,
        Without<SasToggleButton>,
    ),
>;

#[derive(SystemParam)]
#[allow(clippy::struct_field_names)]
pub struct HudSyncQueries<'w, 's> {
    pub hud_q: Query<
        'w,
        's,
        &'static mut Text,
        (
            With<FlightHudText>,
            Without<FlightMissionFeedbackText>,
            Without<FlightMissionFeedbackLabel>,
            Without<FlightSimBarText>,
            Without<FlightNavText>,
            Without<PauseSummaryText>,
            Without<FlightMapBadge>,
        ),
    >,
    pub mission_feedback_q: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<FlightMissionFeedbackText>,
            Without<OnScreenControls>,
            Without<RcsPad>,
            Without<FuelGaugeFill>,
            Without<FlightControlsText>,
            Without<FlightPauseModal>,
            Without<RecoverButtonMarker>,
            Without<FlightMapBadge>,
        ),
    >,
    mission_feedback_label_q: Query<
        'w,
        's,
        &'static mut Text,
        (
            With<FlightMissionFeedbackLabel>,
            Without<FlightHudText>,
            Without<FlightNavText>,
            Without<PauseSummaryText>,
            Without<FlightMapBadge>,
            Without<FlightSimBarText>,
        ),
    >,
    on_screen_controls_q: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<OnScreenControls>,
            Without<RcsPad>,
            Without<FuelGaugeFill>,
            Without<FlightMissionFeedbackText>,
            Without<FlightControlsText>,
            Without<FlightPauseModal>,
            Without<RecoverButtonMarker>,
            Without<FlightMapBadge>,
        ),
    >,
    rcs_pad_q: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<RcsPad>,
            Without<OnScreenControls>,
            Without<FuelGaugeFill>,
            Without<FlightMissionFeedbackText>,
            Without<FlightControlsText>,
            Without<FlightPauseModal>,
            Without<RecoverButtonMarker>,
            Without<FlightMapBadge>,
        ),
    >,
    fuel_gauge_q: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<FuelGaugeFill>,
            Without<OnScreenControls>,
            Without<RcsPad>,
            Without<FlightMissionFeedbackText>,
            Without<FlightControlsText>,
            Without<FlightPauseModal>,
            Without<RecoverButtonMarker>,
            Without<FlightMapBadge>,
        ),
    >,
    sim_bar_q: Query<
        'w,
        's,
        &'static mut Text,
        (
            With<FlightSimBarText>,
            Without<FlightHudText>,
            Without<FlightMissionFeedbackLabel>,
            Without<FlightNavText>,
            Without<PauseSummaryText>,
            Without<FlightMapBadge>,
        ),
    >,
    pub nav_q: Query<
        'w,
        's,
        &'static mut Text,
        (
            With<FlightNavText>,
            Without<FlightHudText>,
            Without<FlightMissionFeedbackText>,
            Without<FlightMissionFeedbackLabel>,
            Without<FlightSimBarText>,
            Without<PauseSummaryText>,
            Without<FlightMapBadge>,
        ),
    >,
    pub help_node_q: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<FlightControlsText>,
            Without<FlightMissionFeedbackText>,
            Without<OnScreenControls>,
            Without<RcsPad>,
            Without<FuelGaugeFill>,
            Without<FlightPauseModal>,
            Without<RecoverButtonMarker>,
            Without<FlightMapBadge>,
        ),
    >,
    pub modal_node_q: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<FlightPauseModal>,
            Without<FlightControlsText>,
            Without<FlightMissionFeedbackText>,
            Without<OnScreenControls>,
            Without<RcsPad>,
            Without<FuelGaugeFill>,
            Without<RecoverButtonMarker>,
            Without<FlightMapBadge>,
        ),
    >,
    pub modal_text_q: PauseSummaryTextQuery<'w, 's>,
    pub recover_btn_q: RecoverButtonQuery<'w, 's>,
    pub sas_mode_q:
        Query<'w, 's, (&'static SasModeButton, &'static mut BorderColor), Without<RcsToggleButton>>,
    pub sas_toggle_q:
        Query<'w, 's, &'static mut BorderColor, (With<SasToggleButton>, Without<SasModeButton>)>,
    pub rcs_toggle_q: RcsToggleBorderQuery<'w, 's>,
}

type FlightBadgeQuery<'w, 's> = Query<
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
        Without<FlightHudText>,
        Without<FlightNavText>,
        Without<PauseSummaryText>,
        Without<FlightPauseModal>,
        Without<FlightControlsText>,
        Without<RecoverButtonMarker>,
        Without<FlightMissionFeedbackText>,
        Without<FlightMissionFeedbackLabel>,
        Without<FlightSimBarText>,
        Without<OnScreenControls>,
        Without<RcsPad>,
        Without<FuelGaugeFill>,
    ),
>;

type FlightButtonStyleQuery<'w, 's> = Query<
    'w,
    's,
    (&'static Hovered, Has<Pressed>, &'static mut BackgroundColor),
    (
        Or<(Changed<Hovered>, Added<Pressed>)>,
        With<Button>,
        Without<crate::window_bar::WindowBarButton>,
    ),
>;

// ---------- DECLARATIONS / IMPLEMENTATION

#[allow(clippy::too_many_lines)]
pub fn spawn_flight_hud_ui(
    commands: &mut Commands<'_, '_>,
    icons: &PartIconRegistry,
    mission_guidance: bool,
) {
    let panel_bg = BackgroundColor(PANEL_BG_DEEP);
    let border = uniform_border(BTN_BORDER);
    let text_col = TextColor(UI_TEXT);

    commands
        .spawn((
            FlightEntity,
            FlightMissionFeedbackText,
            WindowTopInset { base_px: 58.0 },
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(0.0),
                top: px(58.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    max_width: percent(80.0),
                    padding: UiRect::axes(px(14.0), px(8.0)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                uniform_border(BTN_BORDER),
            ))
            .with_children(|pill| {
                pill.spawn((
                    FlightMissionFeedbackLabel,
                    Text::new(""),
                    TextFont::from_font_size(15.0),
                    TextColor(UI_ACCENT),
                ));
            });
        });

    commands
        .spawn((
            FlightEntity,
            WindowTopInset { base_px: 12.0 },
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(0.0),
                top: px(12.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(6.0),
                    max_width: px(700.0),
                    padding: UiRect::axes(px(9.0), px(6.0)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
                    ..default()
                },
                panel_bg,
                border,
            ))
            .with_children(|bar| {
                bar.spawn((
                    FlightSimBarText,
                    Node {
                        max_width: px(320.0),
                        ..default()
                    },
                    Text::new("Kepler Yard  |  1x"),
                    TextFont::from_font_size(11.0),
                    text_col,
                ));
                spawn_hud_btn(
                    bar,
                    icons,
                    "Warp slower",
                    "Reduce time warp [,]",
                    FlightUiAction::WarpSlower,
                    None,
                    None,
                    None,
                );
                spawn_hud_btn(
                    bar,
                    icons,
                    "Warp faster",
                    "Increase time warp [.]",
                    FlightUiAction::WarpFaster,
                    None,
                    None,
                    None,
                );
                spawn_hud_btn(
                    bar,
                    icons,
                    "Pause",
                    "Pause or resume the simulation [P]",
                    FlightUiAction::TogglePause,
                    None,
                    None,
                    None,
                );
            });
        });

    commands
        .spawn((
            FlightEntity,
            WindowTopInset { base_px: 78.0 },
            Node {
                position_type: PositionType::Absolute,
                right: px(12.0),
                top: px(78.0),
                max_width: px(410.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::FlexEnd,
                column_gap: px(4.0),
                row_gap: px(4.0),
                ..default()
            },
        ))
        .with_children(|bar| {
            spawn_hud_btn(
                bar,
                icons,
                "Plan TLI",
                "Plan a transfer burn to the Moon [M]",
                FlightUiAction::PlanMoon,
                None,
                None,
                None,
            );
            spawn_hud_btn(
                bar,
                icons,
                "Clear plan",
                "Clear the planned maneuver [V]",
                FlightUiAction::ClearManeuver,
                None,
                None,
                None,
            );
            spawn_hud_btn(
                bar,
                icons,
                "Vessel",
                "Switch to another vessel [[]/[]]",
                FlightUiAction::CycleVessel,
                None,
                None,
                None,
            );
            spawn_hud_btn(
                bar,
                icons,
                "Focus",
                "Cycle focus between your vessel and nearby bodies [Tab]",
                FlightUiAction::CycleFocus,
                None,
                None,
                None,
            );
            spawn_hud_btn(
                bar,
                icons,
                "Help",
                "Show or hide keyboard shortcuts [?]",
                FlightUiAction::ToggleControlsHelp,
                None,
                None,
                None,
            );
            spawn_hud_btn(
                bar,
                icons,
                "Touch controls",
                "Show or hide on-screen flight controls [F2]",
                FlightUiAction::ToggleOnScreenControls,
                None,
                None,
                None,
            );
        });

    commands
        .spawn((
            FlightEntity,
            OnScreenControls,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: px(12.0),
                bottom: px(12.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FlexEnd,
                column_gap: px(8.0),
                ..default()
            },
        ))
        .with_children(|controls| {
            controls
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: px(4.0),
                        padding: UiRect::all(px(8.0)),
                        border: UiRect::all(px(1.0)),
                        border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
                        ..default()
                    },
                    panel_bg,
                    border,
                ))
                .with_children(|panel| {
                    panel.spawn((
                        Text::new("THROTTLE"),
                        TextFont::from_font_size(9.5),
                        TextColor(UI_ACCENT),
                    ));
                    spawn_throttle_slider(panel, icons);
                });

            controls
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        row_gap: px(4.0),
                        padding: UiRect::all(px(8.0)),
                        border: UiRect::all(px(1.0)),
                        border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
                        ..default()
                    },
                    panel_bg,
                    border,
                ))
                .with_children(|panel| {
                    panel.spawn((
                        Text::new("RCS TRANSLATION"),
                        TextFont::from_font_size(9.5),
                        TextColor(UI_ACCENT),
                    ));
                    panel
                        .spawn((
                            RcsPad,
                            Node {
                                display: Display::None,
                                flex_direction: FlexDirection::Column,
                                align_items: AlignItems::Center,
                                row_gap: px(3.0),
                                ..default()
                            },
                        ))
                        .with_children(|pad| {
                            spawn_translation_button(pad, icons, "Fore", "H", DVec2::Y);
                            pad.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                column_gap: px(3.0),
                                ..default()
                            })
                            .with_children(|row| {
                                spawn_translation_button(row, icons, "Left", "Q", -DVec2::X);
                                spawn_translation_button(row, icons, "Right", "E", DVec2::X);
                            });
                            spawn_translation_button(pad, icons, "Aft", "N", -DVec2::Y);
                        });
                    spawn_hud_btn(
                        panel,
                        icons,
                        "RCS",
                        "Toggle RCS thrusters [R]",
                        FlightUiAction::ToggleRcs,
                        None,
                        None,
                        Some(RcsToggleButton),
                    );
                });
        });

    commands
        .spawn((
            FlightEntity,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(0.0),
                bottom: px(12.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(5.0),
                    padding: UiRect::all(px(8.0)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
                    ..default()
                },
                panel_bg,
                border,
            ))
            .with_children(|bar| {
                spawn_hud_btn(
                    bar,
                    icons,
                    "Stage",
                    "Fire the next stage [Space]",
                    FlightUiAction::TriggerStage,
                    None,
                    None,
                    None,
                );
                spawn_hud_btn(
                    bar,
                    icons,
                    "Arm chute",
                    "Arm parachutes when speed, altitude, and descent are safe [G]",
                    FlightUiAction::ArmChute,
                    None,
                    None,
                    None,
                );
            });
        });

    commands
        .spawn((
            FlightEntity,
            Node {
                position_type: PositionType::Absolute,
                right: px(12.0),
                bottom: px(260.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::FlexEnd,
                column_gap: px(3.0),
                row_gap: px(3.0),
                ..default()
            },
            panel_bg,
            border,
        ))
        .with_children(|bar| {
            spawn_hud_btn(
                bar,
                icons,
                "SAS",
                "Toggle attitude hold [T]",
                FlightUiAction::ToggleSas,
                Some(SasToggleButton),
                None,
                None,
            );
            for mode in [
                SasMode::Stability,
                SasMode::Prograde,
                SasMode::Retrograde,
                SasMode::RadialOut,
                SasMode::Maneuver,
            ] {
                spawn_hud_btn(
                    bar,
                    icons,
                    mode.label(),
                    "Set SAS hold direction",
                    FlightUiAction::SetSasMode(mode),
                    None,
                    Some(SasModeButton(mode)),
                    None,
                );
            }
        });

    commands
        .spawn((
            FlightEntity,
            OnScreenControls,
            Node {
                position_type: PositionType::Absolute,
                right: px(12.0),
                bottom: px(12.0),
                flex_direction: FlexDirection::Row,
                column_gap: px(4.0),
                ..default()
            },
        ))
        .with_children(|bar| {
            spawn_steer_button(bar, icons, "Turn left", "A", 1.0);
            spawn_steer_button(bar, icons, "Turn right", "D", -1.0);
        });

    commands.spawn((
        FlightEntity,
        FlightControlsText,
        WindowTopInset { base_px: 155.0 },
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            right: px(12.0),
            top: px(155.0),
            max_width: px(420.0),
            padding: UiRect::all(px(10.0)),
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
            ..default()
        },
        panel_bg,
        border,
        Text::new(
            "[Space] Stage  [G] Arm Chute  [Shift/Ctrl/Z/X] Throttle\n\
             [A/D] Steer  [T] SAS  [B] SAS Mode  [R] RCS  [H/N/Q/E] Translate\n\
             [M] Plan TLI  [U/J] Pro dV  [O/L] Rad dV  [I/K] Lead  [V] Clear\n\
             [./,] Warp  [P] Pause  [[]/[]] Vessel  [Tab] Focus  [F2] Touch Controls\n\
             [F3] Debug Thermal/Aero Overlay  [F5] QuickSave  [F6-F8] Save  [F9-F10] Load  [Esc] Menu",
        ),
        TextFont::from_font_size(10.5),
        TextColor(UI_DIM),
    ));

    commands
        .spawn((
            FlightEntity,
            WindowTopInset { base_px: 12.0 },
            Node {
                position_type: PositionType::Absolute,
                left: px(12.0),
                top: px(12.0),
                width: px(390.0),
                padding: UiRect::all(px(10.0)),
                row_gap: px(7.0),
                flex_direction: FlexDirection::Column,
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
                ..default()
            },
            panel_bg,
            border,
        ))
        .with_children(|panel| {
            panel.spawn((
                FlightHudText,
                Text::new("Preparing telemetry..."),
                TextFont::from_font_size(12.0),
                text_col,
            ));
            spawn_fuel_gauge(panel);
            panel
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: px(5.0),
                    ..default()
                })
                .with_children(|bar| {
                    spawn_hud_btn(
                        bar,
                        icons,
                        "Details",
                        "Show more flight telemetry",
                        FlightUiAction::ToggleTelemetryDetails,
                        None,
                        None,
                        None,
                    );
                });
            spawn_mission_checklist(panel, icons, mission_guidance);
        });

    commands
        .spawn((
            FlightEntity,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                right: px(16.0),
                bottom: px(188.0),
                padding: UiRect::axes(px(9.0), px(6.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(5.0))),
                ..default()
            },
            panel_bg,
            border,
        ))
        .with_children(|p| {
            p.spawn((
                FlightNavText,
                Pickable::IGNORE,
                Text::new("Pitch: +90.0 deg"),
                TextFont::from_font_size(11.0),
                text_col,
            ));
        });

    for i in 0..BADGE_SLOTS {
        commands.spawn((
            FlightEntity,
            FlightMapBadge(i),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                left: px(0.0),
                top: px(0.0),
                ..default()
            },
            Text::new(""),
            TextFont::from_font_size(11.0),
            TextColor(UI_TEXT),
        ));
    }

    commands
        .spawn((
            FlightEntity,
            FlightPauseModal,
            GlobalZIndex(100),
            Node {
                position_type: PositionType::Absolute,
                left: percent(0.0),
                top: percent(0.0),
                width: percent(100.0),
                height: percent(100.0),
                display: Display::None,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(MODAL_BACKDROP),
        ))
        .with_children(|backdrop| {
            backdrop
                .spawn((
                    Node {
                        width: px(410.0),
                        padding: UiRect::all(px(18.0)),
                        row_gap: px(10.0),
                        flex_direction: FlexDirection::Column,
                        border: UiRect::all(px(1.5)),
                        border_radius: BorderRadius::all(CornerRadius::circular(px(8.0))),
                        ..default()
                    },
                    BackgroundColor(CARD_BG),
                    uniform_border(BORDER_SELECTED),
                ))
                .with_children(|card| {
                    card.spawn((
                        Text::new("MISSION CONTROL"),
                        TextFont::from_font_size(16.0),
                        TextColor(UI_ACCENT),
                    ));
                    card.spawn((
                        PauseSummaryText,
                        Text::new(""),
                        TextFont::from_font_size(12.0),
                        text_col,
                    ));

                    spawn_modal_btn(
                        card,
                        icons,
                        "Resume Flight [Esc]",
                        FlightUiAction::Resume,
                        false,
                    );
                    spawn_modal_btn(
                        card,
                        icons,
                        "Revert to Launchpad",
                        FlightUiAction::RevertToLaunchpad,
                        false,
                    );
                    spawn_modal_btn(
                        card,
                        icons,
                        "Return to VAB Editor",
                        FlightUiAction::ReturnToVab,
                        false,
                    );
                    spawn_modal_btn(
                        card,
                        icons,
                        "Return to Main Menu",
                        FlightUiAction::ReturnToMenu,
                        false,
                    );
                    spawn_modal_btn(
                        card,
                        icons,
                        "Recover Vessel & End Mission",
                        FlightUiAction::RecoverVessel,
                        true,
                    );
                });
        });
}

fn spawn_hud_btn(
    bar: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    caption: &str,
    tooltip: &str,
    action: FlightUiAction,
    sas_toggle: Option<SasToggleButton>,
    sas_mode: Option<SasModeButton>,
    rcs_toggle: Option<RcsToggleButton>,
) {
    let mut cmd = bar.spawn((
        Button,
        Hovered::default(),
        Tooltip(tooltip.to_owned()),
        Node {
            align_items: AlignItems::Center,
            column_gap: px(5.0),
            padding: UiRect::axes(px(6.0), px(3.0)),
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(CornerRadius::circular(px(3.0))),
            ..default()
        },
        BackgroundColor(BTN_BG),
        uniform_border(BTN_BORDER),
    ));
    if let Some(m) = sas_toggle {
        cmd.insert(m);
    }
    if let Some(m) = sas_mode {
        cmd.insert(m);
    }
    if let Some(m) = rcs_toggle {
        cmd.insert(m);
    }
    cmd.observe(
        move |_act: On<'_, '_, Activate>,
              mut flight: ResMut<'_, FlightSimState>,
              mut clock: ResMut<'_, FlightClock>,
              mut focus: ResMut<'_, CameraFocusState>,
              mut zoom: ResMut<'_, CameraZoomState>,
              mut settings: ResMut<'_, crate::state::AppSettings>,
              mut next_mode: ResMut<'_, NextState<GameMode>>| {
            apply_flight_ui_action(
                action,
                &mut flight,
                &mut clock,
                &mut focus,
                &mut zoom,
                &mut settings,
                &mut next_mode,
            );
        },
    )
    .with_children(|b| {
        spawn_flight_icon(b, icons, flight_action_icon(action), 14.0);
        b.spawn((
            Text::new(caption),
            TextFont::from_font_size(10.5),
            TextColor(UI_TEXT),
            Pickable::IGNORE,
        ));
    });
}

const fn flight_action_icon(action: FlightUiAction) -> UiIconKind {
    match action {
        FlightUiAction::TriggerStage => UiIconKind::Stage,
        FlightUiAction::ArmChute => UiIconKind::Parachute,
        FlightUiAction::ToggleSas | FlightUiAction::SetSasMode(_) => UiIconKind::Sas,
        FlightUiAction::ToggleRcs => UiIconKind::Rcs,
        FlightUiAction::ToggleOnScreenControls => UiIconKind::TouchControls,
        FlightUiAction::ToggleTelemetryDetails => UiIconKind::Expand,
        FlightUiAction::ThrottleOff | FlightUiAction::ClearManeuver => UiIconKind::Clear,
        FlightUiAction::ThrottleMax | FlightUiAction::RevertToLaunchpad => UiIconKind::Launch,
        FlightUiAction::WarpSlower => UiIconKind::WarpSlower,
        FlightUiAction::WarpFaster => UiIconKind::WarpFaster,
        FlightUiAction::TogglePause => UiIconKind::Pause,
        FlightUiAction::PlanMoon => UiIconKind::Transfer,
        FlightUiAction::CycleVessel => UiIconKind::Vessel,
        FlightUiAction::CycleFocus => UiIconKind::Focus,
        FlightUiAction::ToggleControlsHelp => UiIconKind::Help,
        FlightUiAction::Resume => UiIconKind::Resume,
        FlightUiAction::ReturnToVab => UiIconKind::RocketPreset,
        FlightUiAction::ReturnToMenu => UiIconKind::Home,
        FlightUiAction::RecoverVessel => UiIconKind::ChecklistComplete,
    }
}

fn spawn_flight_icon(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    kind: UiIconKind,
    size: f32,
) {
    if let Some(handle) = icons.ui_icons.get(&kind) {
        parent.spawn((
            ImageNode {
                image: handle.clone(),
                color: UI_ACCENT,
                ..default()
            },
            Pickable::IGNORE,
            Node {
                width: px(size),
                height: px(size),
                min_width: px(size),
                min_height: px(size),
                flex_shrink: 0.0,
                ..default()
            },
        ));
    }
}

const THROTTLE_TRACK_H: f32 = 142.0;
const THROTTLE_THUMB_H: f32 = 16.0;

fn spawn_fuel_gauge(parent: &mut ChildSpawnerCommands<'_>) {
    parent
        .spawn((
            Node {
                width: percent(100.0),
                height: px(6.0),
                border_radius: BorderRadius::all(CornerRadius::circular(px(3.0))),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(TRACK_BG),
        ))
        .with_children(|track| {
            track.spawn((
                FuelGaugeFill,
                Node {
                    width: percent(100.0),
                    height: percent(100.0),
                    ..default()
                },
                BackgroundColor(UI_ACCENT),
            ));
        });
}

fn spawn_translation_button(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    caption: &str,
    shortcut: &str,
    direction: DVec2,
) {
    parent
        .spawn((
            Button,
            Hovered::default(),
            RcsTranslationButton(direction),
            Tooltip(format!("Hold to translate {caption} [{shortcut}]")),
            Node {
                min_width: px(54.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(4.0),
                padding: UiRect::axes(px(4.0), px(4.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(4.0))),
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(BTN_BG),
            uniform_border(BTN_BORDER),
        ))
        .with_children(|button| {
            let icon = if direction.x < -0.5 {
                UiIconKind::ArrowLeft
            } else if direction.x > 0.5 {
                UiIconKind::ArrowRight
            } else if direction.y > 0.5 {
                UiIconKind::ArrowUp
            } else {
                UiIconKind::ArrowDown
            };
            spawn_flight_icon(button, icons, icon, 12.0);
            button.spawn((
                Text::new(caption),
                TextFont::from_font_size(9.0),
                TextColor(UI_TEXT),
                Pickable::IGNORE,
            ));
        });
}

fn spawn_steer_button(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    caption: &str,
    shortcut: &str,
    direction: f64,
) {
    parent
        .spawn((
            Button,
            Hovered::default(),
            SteerButton(direction),
            Tooltip(format!(
                "Hold to steer; SAS yields while held. [{shortcut}]"
            )),
            Node {
                min_width: px(94.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(5.0),
                padding: UiRect::axes(px(7.0), px(7.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(5.0))),
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(BTN_BG),
            uniform_border(BTN_BORDER),
        ))
        .with_children(|button| {
            let icon = if direction > 0.0 {
                UiIconKind::TurnLeft
            } else {
                UiIconKind::TurnRight
            };
            spawn_flight_icon(button, icons, icon, 14.0);
            button.spawn((
                Text::new(caption),
                TextFont::from_font_size(9.5),
                TextColor(UI_TEXT),
                Pickable::IGNORE,
            ));
        });
}

/// A vertical click-and-drag throttle control, so the mouse can set thrust directly instead of
/// only nudging it with Shift/Ctrl. Keyboard throttle control keeps working side by side.
fn spawn_throttle_slider(parent: &mut ChildSpawnerCommands<'_>, icons: &PartIconRegistry) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(5.0),
            margin: UiRect::top(px(2.0)),
            ..default()
        })
        .with_children(|column| {
            column
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(5.0),
                    ..default()
                })
                .with_children(|row| {
                    row.spawn((
                        Text::new("100"),
                        TextFont::from_font_size(9.0),
                        TextColor(UI_TEXT),
                        Pickable::IGNORE,
                    ));
                    row.spawn((
                Slider {
                    orientation: SliderOrientation::Vertical,
                    ..default()
                },
                SliderRange::new(0.0, 100.0),
                SliderValue(100.0),
                Tooltip(String::from(
                    "Drag to set throttle\n[Shift/Up] More  [Ctrl/Down] Less  [Z] Full  [X] Cut",
                )),
                Node {
                    position_type: PositionType::Relative,
                    width: px(18.0),
                    height: px(THROTTLE_TRACK_H),
                    padding: UiRect::all(px(2.0)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(CornerRadius::circular(px(9.0))),
                    ..default()
                },
                BackgroundColor(BTN_BG),
                uniform_border(BTN_BORDER),
            ))
            .with_children(|track| {
                track.spawn((
                    ThrottleThumb,
                    SliderThumb,
                    Pickable::IGNORE,
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(1.0),
                        top: px(0.0),
                        width: px(14.0),
                        height: px(THROTTLE_THUMB_H),
                        border_radius: BorderRadius::all(CornerRadius::circular(px(7.0))),
                        ..default()
                    },
                    BackgroundColor(UI_ACCENT),
                ));
            })
            .observe(
                move |ev: On<'_, '_, ValueChange<f32>>, mut flight: ResMut<'_, FlightSimState>| {
                    flight.throttle_override = Some((f64::from(ev.value) / 100.0).clamp(0.0, 1.0));
                },
            );
                    row.spawn((
                        Text::new("0"),
                        TextFont::from_font_size(9.0),
                        TextColor(UI_TEXT),
                        Pickable::IGNORE,
                    ));
                });
            column.spawn((
                ThrottlePercentText,
                Text::new("100%"),
                TextFont::from_font_size(10.5),
                TextColor(UI_TEXT),
                Pickable::IGNORE,
            ));
            spawn_throttle_presets(column, icons);
        });
}

fn spawn_throttle_presets(parent: &mut ChildSpawnerCommands<'_>, icons: &PartIconRegistry) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: px(3.0),
            ..default()
        })
        .with_children(|row| {
            spawn_hud_btn(
                row,
                icons,
                "OFF",
                "Set throttle to zero",
                FlightUiAction::ThrottleOff,
                None,
                None,
                None,
            );
            spawn_hud_btn(
                row,
                icons,
                "MAX",
                "Set throttle to maximum",
                FlightUiAction::ThrottleMax,
                None,
                None,
                None,
            );
        });
}

/// Keeps the throttle slider's thumb position, value, and readout in sync with the sim, in
/// either direction: dragging the slider sets throttle (via `ValueChange`'s observer), and
/// keyboard throttle changes move the slider back to match.
pub fn sync_throttle_slider(
    flight: Res<'_, FlightSimState>,
    mut commands: Commands<'_, '_>,
    slider_q: Query<'_, '_, (Entity, &SliderValue), With<Slider>>,
    mut thumb_q: Query<'_, '_, &mut Node, With<ThrottleThumb>>,
    mut pct_q: Query<'_, '_, &mut Text, With<ThrottlePercentText>>,
) {
    let target = (flight.throttle * 100.0).clamp(0.0, 100.0) as f32;
    let Ok((entity, value)) = slider_q.single() else {
        return;
    };
    if (value.0 - target).abs() > 0.05 {
        commands.entity(entity).insert(SliderValue(target));
    }
    if let Ok(mut node) = thumb_q.single_mut() {
        let travel = THROTTLE_TRACK_H - THROTTLE_THUMB_H - 4.0;
        node.top = px((1.0 - value.0 / 100.0).clamp(0.0, 1.0) * travel);
    }
    if let Ok(mut text) = pct_q.single_mut() {
        let new_text = format!("{:.0}%", flight.throttle * 100.0);
        if text.0 != new_text {
            text.0 = new_text;
        }
    }
}

fn spawn_modal_btn(
    card: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    caption: &str,
    action: FlightUiAction,
    is_recover: bool,
) {
    let mut cmd = card.spawn((
        Button,
        Hovered::default(),
        Tooltip(caption.to_owned()),
        Node {
            flex_direction: FlexDirection::Row,
            column_gap: px(7.0),
            padding: UiRect::axes(px(10.0), px(7.0)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(CornerRadius::circular(px(5.0))),
            ..default()
        },
        BackgroundColor(BTN_BG),
        uniform_border(BTN_BORDER),
    ));
    if is_recover {
        cmd.insert(RecoverButtonMarker);
    }
    cmd.observe(
        move |_act: On<'_, '_, Activate>,
              mut flight: ResMut<'_, FlightSimState>,
              mut clock: ResMut<'_, FlightClock>,
              mut focus: ResMut<'_, CameraFocusState>,
              mut zoom: ResMut<'_, CameraZoomState>,
              mut settings: ResMut<'_, crate::state::AppSettings>,
              mut next_mode: ResMut<'_, NextState<GameMode>>| {
            apply_flight_ui_action(
                action,
                &mut flight,
                &mut clock,
                &mut focus,
                &mut zoom,
                &mut settings,
                &mut next_mode,
            );
        },
    )
    .with_children(|b| {
        spawn_flight_icon(b, icons, flight_action_icon(action), 15.0);
        b.spawn((
            Text::new(caption),
            TextFont::from_font_size(12.0),
            TextColor(UI_TEXT),
            Pickable::IGNORE,
        ));
    });
}

#[expect(
    clippy::too_many_lines,
    reason = "Keep the flight UI action dispatcher in one exhaustive match."
)]
pub fn apply_flight_ui_action(
    action: FlightUiAction,
    flight: &mut FlightSimState,
    clock: &mut FlightClock,
    focus: &mut CameraFocusState,
    zoom: &mut CameraZoomState,
    settings: &mut crate::state::AppSettings,
    next_mode: &mut NextState<GameMode>,
) {
    match action {
        FlightUiAction::TriggerStage => {
            flight.stage_requested = true;
        }
        FlightUiAction::ArmChute => arm_parachutes_for_descent(flight),
        FlightUiAction::ToggleSas => {
            flight.sas_enabled = !flight.sas_enabled;
        }
        FlightUiAction::SetSasMode(mode) => {
            flight.sas_mode = mode;
            flight.sas_enabled = true;
            flight.status_banner = format!("SAS mode: {}", mode.label());
        }
        FlightUiAction::ToggleRcs => {
            flight.rcs_enabled = !flight.rcs_enabled;
            flight.status_banner = if flight.rcs_enabled {
                String::from("RCS thrusters ARMED.")
            } else {
                String::from("RCS thrusters OFF.")
            };
        }
        FlightUiAction::ToggleOnScreenControls => {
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
        FlightUiAction::ToggleTelemetryDetails => {
            flight.show_telemetry_details = !flight.show_telemetry_details;
        }
        FlightUiAction::ThrottleOff => {
            flight.throttle = 0.0;
        }
        FlightUiAction::ThrottleMax => {
            flight.throttle = 1.0;
        }
        FlightUiAction::WarpSlower => {
            clock.warp_index = clock.warp_index.saturating_sub(1);
        }
        FlightUiAction::WarpFaster => {
            let cap = if flight.world.requires_physical_warp() {
                crate::state::PHYSICAL_WARP_MAX_INDEX
            } else {
                crate::state::TIME_WARP_LEVELS.len() - 1
            };
            clock.warp_index = (clock.warp_index + 1).min(cap);
        }
        FlightUiAction::TogglePause => {
            clock.paused = !clock.paused;
        }
        FlightUiAction::PlanMoon => {
            if let Some(v) = flight.world.active_vessel()
                && let Some(est) = compute_hohmann_transfer(&flight.world.bodies, v.pos, v.vel, 1)
            {
                flight.maneuver = kepler_core::ManeuverPlan {
                    enabled: true,
                    lead_time_s: est.lead_time_until_window_s,
                    prograde_dv_m_s: est.dv1_m_s,
                    radial_dv_m_s: 0.0,
                };
                flight.status_banner = String::from("Planned Hohmann TLI maneuver to the Moon.");
            }
        }
        FlightUiAction::ClearManeuver => {
            flight.maneuver.enabled = false;
            if flight.sas_mode == SasMode::Maneuver {
                flight.sas_mode = SasMode::Stability;
            }
            flight.status_banner = String::from("Cleared maneuver plan.");
        }
        FlightUiAction::CycleVessel => {
            if let Some(new_id) = flight.world.cycle_active_vessel() {
                if let Some((ctrl, name)) = flight
                    .world
                    .active_vessel()
                    .map(|v| (v.control, v.name.clone()))
                {
                    flight.throttle = ctrl.throttle;
                    flight.sas_enabled = ctrl.sas_enabled;
                    flight.sas_mode = ctrl.sas_mode;
                    flight.rcs_enabled = ctrl.rcs_enabled;
                    flight.status_banner = format!("Switched to {name} (#{new_id})");
                }
                focus.target = CameraFocusTarget::ActiveVessel;
                zoom.flight_pan_m = DVec2::ZERO;
            }
        }
        FlightUiAction::CycleFocus => {
            zoom.flight_pan_m = DVec2::ZERO;
            focus.target = match focus.target {
                CameraFocusTarget::ActiveVessel => CameraFocusTarget::Body(0),
                CameraFocusTarget::Body(0) => CameraFocusTarget::Body(1),
                CameraFocusTarget::Body(_) => CameraFocusTarget::ActiveVessel,
            };
        }
        FlightUiAction::ToggleControlsHelp => {
            flight.show_controls_help = !flight.show_controls_help;
        }
        FlightUiAction::Resume => {
            flight.pause_menu_open = false;
            flight.recovered_summary = false;
            clock.paused = false;
        }
        FlightUiAction::RevertToLaunchpad => {
            flight.request_revert_pad = true;
            flight.pause_menu_open = false;
            clock.warp_index = 0;
            clock.paused = false;
            focus.target = CameraFocusTarget::ActiveVessel;
            zoom.flight_pan_m = DVec2::ZERO;
        }
        FlightUiAction::ReturnToVab => {
            next_mode.set(GameMode::Editor);
        }
        FlightUiAction::ReturnToMenu => {
            next_mode.set(GameMode::Menu);
        }
        FlightUiAction::RecoverVessel => {
            flight.recovered_summary = true;
            flight.status_banner = String::from("Vessel safely recovered!");
        }
    }
}

pub fn arm_parachutes_for_descent(flight: &mut FlightSimState) {
    let safety = flight.world.active_vessel().and_then(|active| {
        flight.world.bodies.iter().find_map(|body| {
            let altitude_m = active.pos.distance(body.pos) - body.radius_m;
            let atmosphere = body.atmosphere?;
            let density = atmosphere.density_at(altitude_m);
            let rel_vel = active.vel - body.vel;
            let outward = (active.pos - body.pos).normalize_or_zero().dot(rel_vel);
            (density > 0.01).then_some((altitude_m, rel_vel.length(), outward))
        })
    });

    if let Some((altitude_m, speed_m_s, outward_m_s)) = safety
        && altitude_m <= 5_500.0
        && speed_m_s <= 320.0
        && outward_m_s < 0.0
    {
        if let Some(active) = flight.world.active_vessel_mut() {
            let armed = active.arm_all_parachutes();
            flight.status_banner = if armed > 0 {
                format!("Armed {armed} parachute(s).")
            } else if active.any_chute_armed() {
                String::from("Parachutes are already armed.")
            } else {
                String::from("This vessel has no parachute to arm.")
            };
        }
    } else {
        flight.status_banner = String::from(
            "Chutes need dense air, descent, altitude below 5.5 km, and speed below 320 m/s.",
        );
    }
}

pub fn style_flight_buttons_on_change(mut buttons: FlightButtonStyleQuery<'_, '_>) {
    for (hovered, pressed, mut bg) in &mut buttons {
        *bg = match (pressed, hovered.get()) {
            (true, _) => BackgroundColor(BTN_BG_PRESSED),
            (false, true) => BackgroundColor(BTN_BG_HOVER),
            (false, false) => BackgroundColor(BTN_BG),
        };
    }
}

pub fn style_flight_buttons_on_release(
    mut removed_pressed: RemovedComponents<'_, '_, Pressed>,
    mut buttons: Query<
        '_,
        '_,
        (&Hovered, &mut BackgroundColor),
        (With<Button>, Without<crate::window_bar::WindowBarButton>),
    >,
) {
    for entity in removed_pressed.read() {
        if let Ok((hovered, mut bg)) = buttons.get_mut(entity) {
            *bg = if hovered.get() {
                BackgroundColor(BTN_BG_HOVER)
            } else {
                BackgroundColor(BTN_BG)
            };
        }
    }
}

pub fn draw_navball_gizmo(
    flight: &FlightSimState,
    window: &Window,
    ortho_scale: f32,
    gizmos: &mut Gizmos<'_, '_>,
) {
    let Some(v) = flight.world.active_vessel() else {
        return;
    };
    let Some(body) = dominant_body(&flight.world.bodies, v.pos) else {
        return;
    };

    let center = Vec2::new(
        (0.5 * window.width() - 88.0).max(60.0) * ortho_scale,
        (-0.5 * window.height() + 108.0).min(-60.0) * ortho_scale,
    );
    let r = 56.0 * ortho_scale;

    gizmos.circle_2d(center, r, Color::srgba(0.28, 0.78, 0.98, 0.85));
    gizmos.circle_2d(center, r * 0.15, Color::srgba(0.5, 0.65, 0.8, 0.35));

    let up_d = (v.pos - body.pos).normalize_or_zero();
    let up_v = Vec2::new(up_d.x as f32, up_d.y as f32);
    let horizon_v = Vec2::new(-up_v.y, up_v.x);
    gizmos.line_2d(
        center - horizon_v * (r * 0.92),
        center + horizon_v * (r * 0.92),
        Color::srgba(0.45, 0.65, 0.85, 0.45),
    );
    gizmos.line_2d(
        center,
        center + up_v * (r * 0.35),
        Color::srgba(0.45, 0.65, 0.85, 0.35),
    );

    let nose_d = DVec2::Y.rotate(v.angle);
    let nose_v = Vec2::new(nose_d.x as f32, nose_d.y as f32);
    gizmos.line_2d(
        center,
        center + nose_v * (r * 0.95),
        Color::srgb(1.0, 1.0, 1.0),
    );
    gizmos.circle_2d(center + nose_v * (r * 0.95), r * 0.08, Color::WHITE);

    let rel_v = v.vel - body.vel;
    if rel_v.length_squared() > 1.0 {
        let pro_d = rel_v.normalize_or_zero();
        let pro_v = Vec2::new(pro_d.x as f32, pro_d.y as f32);
        gizmos.circle_2d(
            center + pro_v * (r * 0.82),
            r * 0.10,
            Color::srgb(0.28, 0.98, 0.56),
        );
        gizmos.circle_2d(
            center - pro_v * (r * 0.82),
            r * 0.10,
            Color::srgb(1.0, 0.62, 0.20),
        );
    }

    if let Some(moon) = flight.world.bodies.get(1) {
        let moon_dir_d = (moon.pos - v.pos).normalize_or_zero();
        let moon_v = Vec2::new(moon_dir_d.x as f32, moon_dir_d.y as f32);
        gizmos.circle_2d(
            center + moon_v * (r * 1.06),
            r * 0.07,
            Color::srgb(1.0, 0.86, 0.28),
        );
    }

    if flight.maneuver.enabled
        && let Some(primary) = flight.world.bodies.first()
    {
        let pro = (v.vel - primary.vel).normalize_or_zero();
        let rad = (v.pos - primary.pos).normalize_or_zero();
        let dv = (pro * flight.maneuver.prograde_dv_m_s + rad * flight.maneuver.radial_dv_m_s)
            .normalize_or_zero();
        if dv.length_squared() > 0.1 {
            let mv = Vec2::new(dv.x as f32, dv.y as f32);
            gizmos.line_2d(
                center + mv * (r * 0.55),
                center + mv * (r * 1.02),
                Color::srgb(0.98, 0.35, 0.92),
            );
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "Synchronize the related HUD components in one ECS system."
)]
pub fn update_flight_hud_and_badges(
    flight: &FlightSimState,
    clock: &FlightClock,
    origin: FloatingOrigin,
    cam: (&Camera, &GlobalTransform),
    window: &Window,
    mut hud: HudSyncQueries<'_, '_>,
    mut badge_q: FlightBadgeQuery<'_, '_>,
) {
    if let Ok(mut text) = hud.hud_q.single_mut() {
        *text = Text::new(format_flight_hud(flight, clock));
    }

    if let Ok(mut nav_txt) = hud.nav_q.single_mut() {
        *nav_txt = Text::new(format_navball_readout(flight));
    }

    if let Ok(mut sim_bar) = hud.sim_bar_q.single_mut() {
        let label = format_flight_sim_bar(flight, clock);
        if sim_bar.0 != label {
            sim_bar.0 = label;
        }
    }

    for mut node in &mut hud.on_screen_controls_q {
        node.display = if flight.show_on_screen_controls {
            Display::Flex
        } else {
            Display::None
        };
    }

    for mut node in &mut hud.rcs_pad_q {
        node.display = if flight.rcs_enabled {
            Display::Flex
        } else {
            Display::None
        };
    }

    if let (Ok(mut gauge), Some(vessel)) =
        (hud.fuel_gauge_q.single_mut(), flight.world.active_vessel())
    {
        let fuel_cap = vessel.total_fuel_capacity_kg();
        let fuel_percent = if fuel_cap > 0.0 {
            (vessel.total_fuel_kg() / fuel_cap).clamp(0.0, 1.0)
        } else {
            0.0
        };
        gauge.width = percent((fuel_percent * 100.0) as f32);
    }

    if let Ok(mut feedback_txt) = hud.mission_feedback_label_q.single_mut()
        && feedback_txt.0 != flight.mission_feedback
    {
        feedback_txt.0.clone_from(&flight.mission_feedback);
    }

    if let Ok(mut feedback_node) = hud.mission_feedback_q.single_mut() {
        feedback_node.display = if flight.mission_feedback.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
    }

    if let Ok(mut help_node) = hud.help_node_q.single_mut() {
        help_node.display = if flight.show_controls_help {
            Display::Flex
        } else {
            Display::None
        };
    }

    let show_modal = flight.pause_menu_open
        || flight.recovered_summary
        || flight.world.active_vessel().is_some_and(|v| v.crashed);

    if let Ok(mut m_node) = hud.modal_node_q.single_mut() {
        m_node.display = if show_modal {
            Display::Flex
        } else {
            Display::None
        };
    }

    if show_modal && let Ok(mut m_txt) = hud.modal_text_q.single_mut() {
        *m_txt = Text::new(format_mission_summary(flight));
    }

    if let Ok(mut r_node) = hud.recover_btn_q.single_mut() {
        let can_recover = !flight.recovered_summary
            && flight.world.active_vessel().is_some_and(|v| {
                v.landed
                    && !v.crashed
                    && flight
                        .world
                        .bodies
                        .first()
                        .is_some_and(|p| v.pos.distance(p.pos) - p.radius_m < 1_000.0)
            });
        r_node.display = if can_recover {
            Display::Flex
        } else {
            Display::None
        };
    }

    for (btn, mut border) in &mut hud.sas_mode_q {
        let active = flight.sas_enabled && flight.sas_mode == btn.0;
        *border = if active {
            uniform_border(BORDER_SELECTED)
        } else {
            uniform_border(BTN_BORDER)
        };
    }
    if let Ok(mut b) = hud.sas_toggle_q.single_mut() {
        *b = if flight.sas_enabled {
            uniform_border(BORDER_SELECTED)
        } else {
            uniform_border(BTN_BORDER)
        };
    }
    if let Ok(mut b) = hud.rcs_toggle_q.single_mut() {
        *b = if flight.rcs_enabled {
            uniform_border(BORDER_SELECTED)
        } else {
            uniform_border(BTN_BORDER)
        };
    }

    update_floating_map_badges(flight, origin, cam, window, &mut badge_q);
}

fn update_floating_map_badges(
    flight: &FlightSimState,
    origin: FloatingOrigin,
    (camera, cam_xform): (&Camera, &GlobalTransform),
    window: &Window,
    badge_q: &mut FlightBadgeQuery<'_, '_>,
) {
    let mut entries: Vec<(DVec2, String, Color)> = Vec::with_capacity(BADGE_SLOTS);

    if let Some(v) = flight.world.active_vessel() {
        entries.push((v.pos, v.name.clone(), Color::srgb(0.38, 0.96, 1.0)));
    }
    if let Some(moon) = flight.world.bodies.get(1) {
        entries.push((
            moon.pos,
            String::from("Moon"),
            Color::srgb(0.95, 0.88, 0.42),
        ));
    }
    if let Some(mpos) = flight.last_prediction.maneuver_world_pos {
        entries.push((
            mpos,
            format!("NODE T-{:.0}s", flight.maneuver.lead_time_s),
            Color::srgb(1.0, 0.52, 0.95),
        ));
    }

    let markers = if flight.maneuver.enabled && !flight.last_prediction.planned_markers.is_empty() {
        &flight.last_prediction.planned_markers
    } else {
        &flight.last_prediction.markers
    };

    for m in markers {
        if entries.len() >= BADGE_SLOTS {
            break;
        }
        let (lbl, col) = match m.kind {
            ApsisKind::Apoapsis => (
                format!("Ap {:.1} km", m.altitude_m / 1000.0),
                Color::srgb(0.25, 0.98, 0.60),
            ),
            ApsisKind::Periapsis => (
                format!("Pe {:.1} km", m.altitude_m / 1000.0),
                Color::srgb(0.40, 0.76, 1.0),
            ),
            ApsisKind::Impact => (String::from("IMPACT"), Color::srgb(1.0, 0.34, 0.28)),
            ApsisKind::MoonEncounter => (
                format!("Moon Encounter ({:.0} km)", m.altitude_m / 1000.0),
                Color::srgb(1.0, 0.86, 0.24),
            ),
            ApsisKind::ClosestApproach => (
                format!("Closest ({:.0} km)", m.altitude_m / 1000.0),
                Color::srgb(0.95, 0.50, 0.98),
            ),
        };
        entries.push((m.world_pos, lbl, col));
    }

    // Labels are placed in priority order; a label that would cover an earlier one
    // drops below it instead of drawing text on top of text.
    let line_h = 14.0_f32;
    let mut placed: Vec<(f32, f32, f32, f32)> = Vec::with_capacity(entries.len());
    for (slot, mut node, mut text, mut tcol) in badge_q {
        let mut shown: Option<(f32, f32, &str, Color)> = None;
        if let Some((wpos, label, col)) = entries.get(slot.0) {
            let rpos = world_to_render_vec2(*wpos, origin);
            if let Ok(vp) = camera.world_to_viewport(cam_xform, rpos.extend(0.0))
                && vp.x > 16.0
                && vp.y > 16.0
            {
                let label_w = label.chars().count() as f32 * 6.6 + 4.0;
                let mut x = vp.x + 8.0;
                let limit_x = (window.width() - label_w - 4.0).max(4.0);
                if x > limit_x {
                    x = (vp.x - 8.0 - label_w).max(4.0);
                }
                let mut y = vp.y - 10.0;
                let limit_y = (window.height() - line_h - 4.0).max(0.0);
                while y <= limit_y
                    && placed.iter().any(|&(px, py, pw, ph)| {
                        x < px + pw + 2.0
                            && x + label_w + 2.0 > px
                            && y < py + ph + 1.0
                            && y + line_h + 1.0 > py
                    })
                {
                    y += line_h + 1.0;
                }
                if y <= limit_y {
                    placed.push((x, y, label_w, line_h));
                    shown = Some((x, y, label.as_str(), *col));
                }
            }
        }
        if let Some((x, y, label, col)) = shown {
            node.display = Display::Flex;
            node.left = px(x);
            node.top = px(y);
            *text = Text::new(label);
            tcol.0 = col;
            continue;
        }
        node.display = Display::None;
    }
}

fn format_navball_readout(flight: &FlightSimState) -> String {
    let Some(v) = flight.world.active_vessel() else {
        return String::from("NO VESSEL");
    };
    let Some(body) = dominant_body(&flight.world.bodies, v.pos) else {
        return String::from("DEEP SPACE");
    };
    let up = (v.pos - body.pos).normalize_or_zero();
    let east = DVec2::new(up.y, -up.x);
    let nose = DVec2::Y.rotate(v.angle);
    // Elevation above the local horizon: +90 deg is straight up, -90 deg straight down.
    let pitch_deg = nose.dot(up).clamp(-1.0, 1.0).asin().to_degrees();
    let rel_v = v.vel - body.vel;
    let v_vert = rel_v.dot(up);
    let v_horiz = rel_v.dot(east);

    format!(
        "Pitch: {:+.1} deg   SAS: {}\n\
         V/S: {:+.1} m/s   H/S: {:+.1} m/s\n\
         RCS: {}   Vessel #{}",
        pitch_deg,
        if flight.sas_enabled {
            flight.sas_mode.label()
        } else {
            "OFF"
        },
        v_vert,
        v_horiz,
        if flight.rcs_enabled {
            if v.has_rcs() { "ON" } else { "NO BLOCK" }
        } else {
            "OFF"
        },
        v.id
    )
}

fn format_flight_sim_bar(flight: &FlightSimState, clock: &FlightClock) -> String {
    let vessel = flight
        .world
        .active_vessel()
        .map_or("No vessel", |v| v.name.as_str());
    let warp_state = if clock.paused {
        "PAUSED"
    } else if clock.physical_capped {
        "PHYS"
    } else {
        "RAILS"
    };

    format!(
        "{vessel}  |  MET {:.0}s  |  {:.0}x {warp_state}\n{}",
        flight.mission_elapsed_s,
        clock.warp_factor(),
        flight.status_banner
    )
}

#[allow(clippy::too_many_lines)]
fn format_flight_hud(flight: &FlightSimState, clock: &FlightClock) -> String {
    let Some(v) = flight.world.active_vessel() else {
        return String::from("No active vessel");
    };
    let elem = flight.world.vessel_orbit_elements(v.id);
    let (body_name, alt_km, speed, ap_km, pe_km, ecc, status) = elem.map_or(
        ("Deep Space", 0.0, 0.0, 0.0, 0.0, 0.0, "DEEP SPACE"),
        |el| {
            let b_name = flight
                .world
                .bodies
                .iter()
                .find(|b| b.id == el.body_id)
                .map_or("Deep Space", |b| b.name.as_str());
            let st = if v.crashed {
                "CRASHED"
            } else if v.landed {
                "LANDED"
            } else if el.bound && el.periapsis_alt_m > 70_000.0 {
                "STABLE ORBIT"
            } else if el.bound {
                "SUBORBITAL"
            } else {
                "ESCAPE"
            };
            (
                b_name,
                el.altitude_m / 1000.0,
                el.speed_m_s,
                el.apoapsis_alt_m / 1000.0,
                el.periapsis_alt_m / 1000.0,
                el.eccentricity,
                st,
            )
        },
    );

    let fuel_kg = v.total_fuel_kg();
    let cap_kg = v.total_fuel_capacity_kg().max(1.0);
    let fuel_pct = (fuel_kg / cap_kg) * 100.0;
    let abl_cap = v.total_ablator_capacity_kg();
    let abl_str = if abl_cap > 0.0 {
        format!("{:.0}/{:.0} kg", v.total_ablator_kg(), abl_cap)
    } else {
        String::from("--")
    };
    let thermal_line = if v.peak_temperature_k() > 350.0 || v.total_ablator_kg() < abl_cap {
        format!(
            "Temp {:.0} K  |  Ablator {abl_str}\n",
            v.peak_temperature_k()
        )
    } else {
        String::new()
    };
    let chute_str = if v.any_chute_deployed() {
        "DEPLOYED"
    } else if v.any_chute_armed() {
        "ARMED"
    } else {
        "STOWED"
    };

    let transfer_str = match (flight.transfer_est, flight.maneuver.enabled) {
        (Some(est), true) => {
            let closest = flight
                .last_prediction
                .planned_closest_moon_dist_m
                .map_or_else(
                    || String::from("--"),
                    |d| format!("{:.0} km", (d - 120_000.0) / 1000.0),
                );
            let dv_tot = flight
                .maneuver
                .prograde_dv_m_s
                .hypot(flight.maneuver.radial_dv_m_s);
            let max_acc = (v.active_max_thrust_n() / v.total_mass_kg.max(1.0)).max(0.1);
            let burn_s = dv_tot / max_acc;
            format!(
                "TLI NODE: T-{:.0}s | Burn ~{:.1}s\n\
                 Pro: {:+.1} m/s  Rad: {:+.1} m/s  (Cap ~{:.0})\n\
                 Planned Moon Miss/Peri: {}",
                flight.maneuver.lead_time_s,
                burn_s,
                flight.maneuver.prograde_dv_m_s,
                flight.maneuver.radial_dv_m_s,
                est.dv2_capture_m_s,
                closest
            )
        }
        (Some(est), false) => format!(
            "Moon Window: in {:.0}s | Est TLI dV {:.0} m/s",
            est.lead_time_until_window_s, est.dv1_m_s
        ),
        (None, _) => String::new(),
    };

    let warp_mode = if clock.paused {
        "PAUSED"
    } else if clock.physical_capped {
        "PHYS"
    } else {
        "RAILS"
    };
    let primary = format!(
        "{status}  |  {body_name}\n\
         ALT  {alt_km:.1} km   SPEED  {speed:.0} m/s\n\
         AP   {ap_km:.1} km   PE     {pe_km:.1} km\n\
         FUEL {fuel_pct:.0}%  |  {fuel_kg:.0}/{cap_kg:.0} kg"
    );
    if !flight.show_telemetry_details {
        return primary;
    }

    let mission_elapsed = flight.mission_elapsed_s;
    let warp_factor = clock.warp_factor();
    let throttle = flight.throttle * 100.0;
    let stage = v.current_stage;
    let max_stage = v.max_stage + 1;
    let mass = v.total_mass_kg;
    let debug_line = match flight.debug_overlay_mode {
        1 => format!(
            "\nDEBUG [F3]: TEMP RAMP | Peak {:.0} K | Flux {:.0} W/m^2",
            v.peak_temperature_k(),
            v.peak_heat_flux()
        ),
        2 => {
            let areas = kepler_core::compute_part_aero_areas(v, &flight.world.bodies);
            let total_area: f64 = areas.values().sum();
            format!("\nDEBUG [F3]: AERO AREA | Total eff_area {total_area:.2} m^2")
        }
        _ => String::new(),
    };
    format!(
        "{primary}\n\
         MET {mission_elapsed:.1} s  |  e {ecc:.3}  |  Warp {warp_factor:.0}x {warp_mode}\n\
         Throttle {throttle:.0}%  |  Stage {stage}/{max_stage}  |  Mass {mass:.0} kg\n\
         {thermal_line}Chute {chute_str}\n\
         {transfer_str}{debug_line}"
    )
}

fn format_mission_summary(flight: &FlightSimState) -> String {
    let outcome = if flight.recovered_summary {
        "MISSION RECOVERED SAFELY"
    } else if flight.world.active_vessel().is_some_and(|v| v.crashed) {
        "VESSEL LOST / CRASHED"
    } else {
        "FLIGHT PAUSED"
    };

    format!(
        "{}\n\n\
         Mission Elapsed Time: {:.1} s\n\
         Peak Altitude: {:.2} km\n\
         Peak Speed: {:.1} m/s\n\
         Peak Hull Temp: {:.0} K\n\
         Stages Fired: {}",
        outcome,
        flight.mission_elapsed_s,
        flight.max_altitude_m / 1000.0,
        flight.max_speed_m_s,
        flight.max_temp_k,
        flight.staging_count,
    )
}

// ---------- EXPORTS

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_goal_waits_until_ascent_or_airborne_state() {
        assert!(mission_has_launched(1, false));
        assert!(mission_has_launched(5, true));
        assert!(!mission_has_launched(0, false));
        assert!(!mission_has_launched(5, false));
    }

    #[test]
    fn mission_progress_keeps_completed_goals_until_revert() {
        let mut completed = [false; MissionGoal::ALL.len()];
        latch_mission_progress(&mut completed, [true, false, false, false, false], false);
        latch_mission_progress(&mut completed, [false, true, false, false, false], false);
        latch_mission_progress(&mut completed, [false, false, true, false, false], false);
        latch_mission_progress(&mut completed, [false, false, false, true, false], false);
        latch_mission_progress(&mut completed, [false, false, false, false, true], false);
        assert_eq!(completed, [true; MissionGoal::ALL.len()]);

        latch_mission_progress(&mut completed, [false; MissionGoal::ALL.len()], true);
        assert_eq!(completed, [false; MissionGoal::ALL.len()]);
    }
}
