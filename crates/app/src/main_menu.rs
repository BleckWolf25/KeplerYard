//! @file main_menu.rs
//!
//! @version 1.0.1
//! @author BleckWolf25
//! @license MIT
//!
//! @summary Creates and manages the main menu UI
//!
//! @description
//! This module implements the main menu UI for Kepler Yard, including the sidebar navigation, overview page,
//! missions page, saved flights page, and settings page. 
//! It handles user interactions such as navigating between pages, launching presets, 
//! loading saved flights, and toggling settings.
//!
//! @since 09/12/2026
//! @updated 23/12/2026
// ---------- IMPORTS

use crate::part_icons::{PartIconRegistry, UiIconKind, menu_banner_cover_rect};
use crate::save_io::{
    load_quicksave, load_quicksave_slot, load_settings, quicksave_exists, quicksave_slot_exists,
    save_settings,
};
use crate::state::{
    ActiveBlueprint, ActiveLaunchSystem, AppSettings, GameMode, LivePartCatalog, PendingFlightLoad,
    uniform_border,
};
use crate::ui_kit::{
    BORDER_SELECTED, BTN_BG, BTN_BG_ACTIVE, BTN_BG_HOVER, BTN_BG_PRIMARY, BTN_BG_PRIMARY_HOVER,
    BTN_BG_PRIMARY_PRESSED, BTN_BORDER, Tooltip, UI_ACCENT, UI_OK, UI_TEXT,
};
use crate::window_bar::WindowPaddingTopInset;
use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button};
use bevy::window::{MonitorSelection, WindowMode};
use kepler_core::{lunar_capable_blueprint, starter_two_stage_blueprint};

const MENU_BG: Color = Color::srgba(0.012, 0.020, 0.038, 0.98);
const MENU_PANEL: Color = Color::srgba(0.035, 0.052, 0.078, 0.96);
const MENU_PANEL_RAISED: Color = Color::srgba(0.052, 0.074, 0.105, 0.98);
const MENU_LINE: Color = Color::srgba(0.88, 0.60, 0.30, 0.28);
const MENU_MUTED: Color = Color::srgba(0.66, 0.73, 0.81, 0.92);

#[derive(Component)]
struct MainMenuEntity;

#[derive(Component)]
struct MenuStatusText;

#[derive(Component)]
struct MenuPagePanel(MenuPage);

#[derive(Component)]
struct MenuPageTitle;

#[derive(Component)]
struct MenuSystemSummary;

#[derive(Component)]
struct MenuBannerImage;

#[derive(Component)]
struct MenuSettingLabel(MenuSetting);

#[derive(Component)]
struct MenuButtonRole(MenuButtonKind);

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MenuUiState {
    page: MenuPage,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MenuPage {
    #[default]
    Overview,
    Missions,
    SavedFlights,
    Settings,
}

#[derive(Clone, Copy)]
enum MenuButtonKind {
    Primary,
    Secondary,
    Navigation(MenuPage),
    LaunchSystem(ActiveLaunchSystem),
    Setting,
}

#[derive(Clone, Copy)]
enum MenuSetting {
    Fullscreen,
    WindowBar,
    MissionGuidance,
    FlightControls,
}

#[derive(Clone, Copy)]
enum VehiclePreset {
    KeplerI,
    MoonExplorer,
}

#[derive(Clone, Copy)]
enum MenuAction {
    Navigate(MenuPage),
    OpenEditor,
    BuildPreset(VehiclePreset),
    LaunchPreset(VehiclePreset),
    ContinueQuickSave,
    LoadSlot(u8),
    SelectLaunchSystem(ActiveLaunchSystem),
    ToggleSetting(MenuSetting),
}

struct MenuSaveSlot {
    slot: u8,
    available: Result<bool, String>,
}

#[derive(SystemParam)]
struct MenuActionContext<'w, 's> {
    commands: Commands<'w, 's>,
    menu: ResMut<'w, MenuUiState>,
    settings: ResMut<'w, AppSettings>,
    launch_system: ResMut<'w, ActiveLaunchSystem>,
    blueprint: ResMut<'w, ActiveBlueprint>,
    catalog: Res<'w, LivePartCatalog>,
    next_mode: ResMut<'w, NextState<GameMode>>,
    windows: Query<'w, 's, &'static mut Window>,
    status: Query<'w, 's, &'static mut Text, With<MenuStatusText>>,
}

type MenuButtonStyleQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Hovered,
        Has<Pressed>,
        &'static MenuButtonRole,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
    ),
    With<Button>,
>;

pub struct MainMenuPlugin;

fn setup_main_menu(
    mut commands: Commands<'_, '_>,
    mut settings: ResMut<'_, AppSettings>,
    mut windows: Query<'_, '_, &mut Window>,
    launch_system: Res<'_, ActiveLaunchSystem>,
    icons: Res<'_, PartIconRegistry>,
) {
    let settings_status = match load_settings() {
        Ok((fullscreen, tutorial, show_on_screen_controls, custom_window_bar)) => {
            settings.borderless_fullscreen = fullscreen;
            settings.show_tutorial = tutorial;
            settings.show_on_screen_controls = show_on_screen_controls;
            settings.custom_window_bar = custom_window_bar;
            String::new()
        }
        Err(err) => {
            warn!("Could not load settings: {err}");
            format!("Could not load settings: {err}")
        }
    };

    if settings.borderless_fullscreen {
        if let Ok(mut window) = windows.single_mut() {
            window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
        } else {
            warn!("Could not apply fullscreen setting because the primary window is unavailable.");
        }
    }

    let (quicksave_available, quicksave_status) = match quicksave_exists() {
        Ok(available) => (available, String::new()),
        Err(err) => {
            warn!("Could not inspect the quicksave: {err}");
            (false, format!("Could not inspect the quicksave: {err}"))
        }
    };
    let save_slots = (1..=3)
        .map(|slot| MenuSaveSlot {
            slot,
            available: quicksave_slot_exists(slot),
        })
        .collect::<Vec<_>>();
    let initial_status = save_slots
        .iter()
        .find_map(|save| save.available.as_ref().err())
        .cloned()
        .unwrap_or({
            if settings_status.is_empty() {
                quicksave_status
            } else {
                settings_status
            }
        });

    commands.insert_resource(MenuUiState::default());
    spawn_main_menu(
        &mut commands,
        &icons,
        *launch_system,
        *settings,
        quicksave_available,
        save_slots,
        initial_status,
    );
}

fn spawn_main_menu(
    commands: &mut Commands<'_, '_>,
    icons: &PartIconRegistry,
    launch_system: ActiveLaunchSystem,
    settings: AppSettings,
    quicksave_available: bool,
    save_slots: Vec<MenuSaveSlot>,
    initial_status: String,
) {
    commands
        .spawn((
            MainMenuEntity,
            WindowPaddingTopInset { base_px: 20.0 },
            Node {
                width: percent(100.0),
                height: percent(100.0),
                padding: UiRect::all(px(20.0)),
                flex_direction: FlexDirection::Row,
                column_gap: px(18.0),
                ..default()
            },
            BackgroundColor(MENU_BG),
        ))
        .with_children(|root| {
            spawn_sidebar(root, icons, launch_system);

            root.spawn(Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0.0),
                row_gap: px(14.0),
                ..default()
            })
            .with_children(|content| {
                content
                    .spawn(Node {
                        min_height: px(54.0),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        column_gap: px(16.0),
                        ..default()
                    })
                    .with_children(|header| {
                        header.spawn((
                            MenuPageTitle,
                            Text::new("Flight Deck"),
                            TextFont::from_font_size(28.0),
                            TextColor(UI_TEXT),
                        ));
                    });

                let mut page_root = content.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    min_height: px(0.0),
                    row_gap: px(12.0),
                    ..default()
                });
                page_root.with_children(|pages| {
                    spawn_overview_page(pages, icons, quicksave_available);
                    spawn_missions_page(pages, icons);
                    spawn_saved_flights_page(pages, icons, save_slots);
                    spawn_settings_page(pages, settings);
                });

                content.spawn((
                    MenuStatusText,
                    Text::new(initial_status),
                    TextFont::from_font_size(11.0),
                    TextColor(UI_ACCENT),
                    Node {
                        min_height: px(18.0),
                        ..default()
                    },
                ));
            });
        });
}

fn spawn_sidebar(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    launch_system: ActiveLaunchSystem,
) {
    parent
        .spawn((
            Node {
                width: px(224.0),
                min_width: px(200.0),
                padding: UiRect::all(px(16.0)),
                flex_direction: FlexDirection::Column,
                row_gap: px(10.0),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(8.0))),
                ..default()
            },
            BackgroundColor(MENU_PANEL),
            uniform_border(MENU_LINE),
        ))
        .with_children(|sidebar| {
            sidebar.spawn((
                Text::new("KEPLER YARD"),
                TextFont::from_font_size(21.0),
                TextColor(UI_ACCENT),
            ));
            sidebar.spawn((
                Text::new("SPACE CENTER"),
                TextFont::from_font_size(10.0),
                TextColor(MENU_MUTED),
            ));

            sidebar
                .spawn(Node {
                    height: px(1.0),
                    margin: UiRect::vertical(px(5.0)),
                    ..default()
                })
                .insert(BackgroundColor(MENU_LINE));

            spawn_menu_button(
                sidebar,
                icons,
                "Flight Deck",
                "Flight deck and first steps",
                Some(UiIconKind::Home),
                MenuAction::Navigate(MenuPage::Overview),
                MenuButtonKind::Navigation(MenuPage::Overview),
                percent(100.0),
            );
            spawn_menu_button(
                sidebar,
                icons,
                "Missions",
                "Choose a rocket and launch system",
                Some(UiIconKind::Mission),
                MenuAction::Navigate(MenuPage::Missions),
                MenuButtonKind::Navigation(MenuPage::Missions),
                percent(100.0),
            );
            spawn_menu_button(
                sidebar,
                icons,
                "Saved Flights",
                "Continue one of your three flight slots",
                Some(UiIconKind::SavedFlights),
                MenuAction::Navigate(MenuPage::SavedFlights),
                MenuButtonKind::Navigation(MenuPage::SavedFlights),
                percent(100.0),
            );
            spawn_menu_button(
                sidebar,
                icons,
                "Settings",
                "Display, guidance, and flight controls",
                Some(UiIconKind::Settings),
                MenuAction::Navigate(MenuPage::Settings),
                MenuButtonKind::Navigation(MenuPage::Settings),
                percent(100.0),
            );

            sidebar.spawn(Node {
                flex_grow: 1.0,
                ..default()
            });

            spawn_sidebar_system_context(sidebar, icons, launch_system);
        });
}

fn spawn_sidebar_system_context(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    launch_system: ActiveLaunchSystem,
) {
    parent.spawn((
        Text::new("READY FOR FLIGHT"),
        TextFont::from_font_size(10.0),
        TextColor(UI_OK),
    ));
    parent.spawn((
        Text::new("ACTIVE SYSTEM"),
        TextFont::from_font_size(10.0),
        TextColor(MENU_MUTED),
    ));
    parent.spawn((
        MenuSystemSummary,
        Text::new(launch_system.label()),
        TextFont::from_font_size(13.0),
        TextColor(UI_TEXT),
    ));
    spawn_menu_button(
        parent,
        icons,
        "Change System",
        "Select a launch system",
        Some(UiIconKind::Mission),
        MenuAction::Navigate(MenuPage::Missions),
        MenuButtonKind::Secondary,
        percent(100.0),
    );
}

fn spawn_overview_page(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    quicksave_available: bool,
) {
    parent
        .spawn((
            MenuPagePanel(MenuPage::Overview),
            Node {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0.0),
                row_gap: px(16.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|page| {
            spawn_overview_banner(page, icons);
            spawn_overview_actions(page, icons, quicksave_available);
            spawn_guided_programs(page, icons);
        });
}

fn spawn_overview_banner(parent: &mut ChildSpawnerCommands<'_>, icons: &PartIconRegistry) {
    parent
        .spawn((
            Node {
                width: percent(100.0),
                height: px(220.0),
                min_height: px(220.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                padding: UiRect::all(px(20.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(8.0))),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(MENU_PANEL),
            uniform_border(MENU_LINE),
        ))
        .with_children(|banner| {
            banner.spawn((
                MenuBannerImage,
                ImageNode::new(icons.menu_scene.clone()).with_mode(NodeImageMode::Stretch),
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0.0),
                    right: px(0.0),
                    top: px(0.0),
                    bottom: px(0.0),
                    ..default()
                },
            ));

            banner
                .spawn(Node {
                    width: percent(60.0),
                    min_width: px(300.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(9.0),
                    ..default()
                })
                .with_children(|copy| {
                    copy.spawn((
                        Text::new("SPACE CENTER"),
                        TextFont::from_font_size(10.0),
                        TextColor(UI_ACCENT),
                    ));
                    copy.spawn((
                        Text::new("Plan your next flight"),
                        TextFont::from_font_size(30.0),
                        TextColor(UI_TEXT),
                    ));
                    copy.spawn((
                        Text::new("Select a system, start a guided program, or build a vehicle."),
                        TextFont::from_font_size(13.0),
                        TextColor(MENU_MUTED),
                        Node {
                            max_width: px(500.0),
                            ..default()
                        },
                    ));
                    spawn_menu_button(
                        copy,
                        icons,
                        "Choose a Mission",
                        "Choose a launch system and guided flight program",
                        Some(UiIconKind::Mission),
                        MenuAction::Navigate(MenuPage::Missions),
                        MenuButtonKind::Primary,
                        percent(72.0),
                    );
                });
        });
}

fn spawn_guided_programs(parent: &mut ChildSpawnerCommands<'_>, icons: &PartIconRegistry) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(10.0),
            ..default()
        })
        .with_children(|programs| {
            programs.spawn((
                Text::new("GUIDED PROGRAMS"),
                TextFont::from_font_size(11.0),
                TextColor(UI_ACCENT),
            ));
            programs.spawn((
                Text::new("Start with a ready-made vehicle and a clear flight goal."),
                TextFont::from_font_size(12.0),
                TextColor(MENU_MUTED),
            ));
            programs
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    align_items: AlignItems::Stretch,
                    column_gap: px(12.0),
                    row_gap: px(12.0),
                    ..default()
                })
                .with_children(|cards| {
                    spawn_mission_card(
                        cards,
                        icons,
                        "ORBIT TRAINING",
                        "Kepler-I",
                        "Practice ascent, staging, and reaching a stable low orbit.",
                        VehiclePreset::KeplerI,
                        UiIconKind::RocketPreset,
                    );
                    spawn_mission_card(
                        cards,
                        icons,
                        "LUNAR EXPEDITION",
                        "Moon Explorer III",
                        "Plan a lunar transfer, enter orbit, land, and recover.",
                        VehiclePreset::MoonExplorer,
                        UiIconKind::Launch,
                    );
                });
        });
}

fn fit_menu_banner_images(
    mut images: Query<'_, '_, (&ComputedNode, &mut ImageNode), With<MenuBannerImage>>,
) {
    for (node, mut image) in &mut images {
        let Some(rect) = menu_banner_cover_rect(node.size()) else {
            continue;
        };
        if image.rect != Some(rect) {
            image.rect = Some(rect);
        }
    }
}

fn spawn_overview_actions(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    quicksave_available: bool,
) {
    parent
        .spawn(Node {
            width: percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(12.0),
            row_gap: px(8.0),
            ..default()
        })
        .with_children(|actions| {
            if quicksave_available {
                spawn_menu_button(
                    actions,
                    icons,
                    "Continue Flight",
                    "Load the latest quicksave",
                    Some(UiIconKind::Load),
                    MenuAction::ContinueQuickSave,
                    MenuButtonKind::Secondary,
                    percent(49.0),
                );
            } else {
                actions.spawn((
                    Text::new("No quicksave yet. Save a flight with F5 to continue it here."),
                    TextFont::from_font_size(11.0),
                    TextColor(MENU_MUTED),
                    Node {
                        width: percent(49.0),
                        min_height: px(48.0),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ));
            }
            spawn_menu_button(
                actions,
                icons,
                "Build a Vehicle",
                "Open the vehicle assembly editor",
                Some(UiIconKind::RocketPreset),
                MenuAction::OpenEditor,
                MenuButtonKind::Secondary,
                percent(49.0),
            );
        });
}

fn spawn_missions_page(parent: &mut ChildSpawnerCommands<'_>, icons: &PartIconRegistry) {
    parent
        .spawn((
            MenuPagePanel(MenuPage::Missions),
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0.0),
                row_gap: px(14.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|page| {
            page.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(8.0),
                    padding: UiRect::all(px(14.0)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(CornerRadius::circular(px(7.0))),
                    ..default()
                },
                BackgroundColor(MENU_PANEL),
                uniform_border(MENU_LINE),
            ))
            .with_children(|system_card| {
                system_card.spawn((
                    Text::new("LAUNCH SYSTEM"),
                    TextFont::from_font_size(11.0),
                    TextColor(UI_ACCENT),
                ));
                system_card
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: px(8.0),
                        row_gap: px(8.0),
                        ..default()
                    })
                    .with_children(|systems| {
                        spawn_menu_button(
                            systems,
                            icons,
                            "Earth-Moon",
                            "Real Earth and Moon system",
                            Some(UiIconKind::Mission),
                            MenuAction::SelectLaunchSystem(ActiveLaunchSystem::EarthMoon),
                            MenuButtonKind::LaunchSystem(ActiveLaunchSystem::EarthMoon),
                            percent(48.0),
                        );
                        spawn_menu_button(
                            systems,
                            icons,
                            "Kepler Prime-Moon",
                            "Compact development system",
                            Some(UiIconKind::Mission),
                            MenuAction::SelectLaunchSystem(ActiveLaunchSystem::KeplerMoon),
                            MenuButtonKind::LaunchSystem(ActiveLaunchSystem::KeplerMoon),
                            percent(48.0),
                        );
                    });
            });

            page.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Stretch,
                column_gap: px(12.0),
                row_gap: px(12.0),
                flex_grow: 1.0,
                ..default()
            })
            .with_children(|missions| {
                spawn_mission_card(
                    missions,
                    icons,
                    "ORBIT TRAINING",
                    "Kepler-I",
                    "A compact two-stage launcher. Practice ascent, staging, and reaching a stable low orbit.",
                    VehiclePreset::KeplerI,
                    UiIconKind::RocketPreset,
                );
                spawn_mission_card(
                    missions,
                    icons,
                    "LUNAR EXPEDITION",
                    "Moon Explorer III",
                    "A lunar-capable vehicle for transfer planning, capture, landing, and recovery.",
                    VehiclePreset::MoonExplorer,
                    UiIconKind::Launch,
                );
            });
        });
}

fn spawn_mission_card(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    eyebrow: &str,
    title: &str,
    description: &str,
    preset: VehiclePreset,
    icon: UiIconKind,
) {
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(300.0),
                row_gap: px(10.0),
                padding: UiRect::all(px(16.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(8.0))),
                ..default()
            },
            BackgroundColor(MENU_PANEL_RAISED),
            uniform_border(MENU_LINE),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new(eyebrow),
                TextFont::from_font_size(10.0),
                TextColor(UI_ACCENT),
            ));
            card.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(12.0),
                ..default()
            })
            .with_children(|header| {
                spawn_menu_icon(header, icons, Some(icon), 40.0);
                header.spawn((
                    Text::new(title),
                    TextFont::from_font_size(23.0),
                    TextColor(UI_TEXT),
                ));
            });
            card.spawn((
                Text::new(description),
                TextFont::from_font_size(13.0),
                TextColor(MENU_MUTED),
                Node {
                    min_height: px(52.0),
                    ..default()
                },
            ));
            card.spawn(Node {
                flex_grow: 1.0,
                ..default()
            });
            spawn_menu_button(
                card,
                icons,
                "Launch this rocket",
                "Start a new flight with this preset",
                Some(UiIconKind::Launch),
                MenuAction::LaunchPreset(preset),
                MenuButtonKind::Primary,
                percent(100.0),
            );
            spawn_menu_button(
                card,
                icons,
                "Customize in the editor",
                "Load this preset into vehicle assembly",
                Some(UiIconKind::RocketPreset),
                MenuAction::BuildPreset(preset),
                MenuButtonKind::Secondary,
                percent(100.0),
            );
        });
}

fn spawn_saved_flights_page(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    save_slots: Vec<MenuSaveSlot>,
) {
    parent
        .spawn((
            MenuPagePanel(MenuPage::SavedFlights),
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0.0),
                row_gap: px(12.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|page| {
            page.spawn((
                Text::new("Choose one of your three manual save slots."),
                TextFont::from_font_size(13.0),
                TextColor(MENU_MUTED),
            ));

            for save in save_slots {
                page.spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        column_gap: px(12.0),
                        row_gap: px(8.0),
                        padding: UiRect::all(px(14.0)),
                        border: UiRect::all(px(1.0)),
                        border_radius: BorderRadius::all(CornerRadius::circular(px(7.0))),
                        ..default()
                    },
                    BackgroundColor(MENU_PANEL),
                    uniform_border(MENU_LINE),
                ))
                .with_children(|row| {
                    let (title, detail, can_load) = match &save.available {
                        Ok(true) => (
                            format!("FLIGHT SLOT {}", save.slot),
                            String::from("Saved flight ready to continue."),
                            true,
                        ),
                        Ok(false) => (
                            format!("FLIGHT SLOT {}", save.slot),
                            String::from("Empty slot. Save a flight with F6, F7, or F8."),
                            false,
                        ),
                        Err(_) => (
                            format!("FLIGHT SLOT {}", save.slot),
                            String::from(
                                "Could not inspect this save slot. Check the message below.",
                            ),
                            false,
                        ),
                    };
                    row.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(4.0),
                        flex_grow: 1.0,
                        min_width: px(220.0),
                        ..default()
                    })
                    .with_children(|copy| {
                        copy.spawn((
                            Text::new(title),
                            TextFont::from_font_size(13.0),
                            TextColor(UI_TEXT),
                        ));
                        copy.spawn((
                            Text::new(detail),
                            TextFont::from_font_size(11.0),
                            TextColor(MENU_MUTED),
                        ));
                    });

                    if can_load {
                        spawn_menu_button(
                            row,
                            icons,
                            "Load Flight",
                            "Resume the saved flight in this slot",
                            Some(UiIconKind::Load),
                            MenuAction::LoadSlot(save.slot),
                            MenuButtonKind::Secondary,
                            px(190.0),
                        );
                    }
                });
            }
        });
}

fn spawn_settings_page(parent: &mut ChildSpawnerCommands<'_>, settings: AppSettings) {
    parent
        .spawn((
            MenuPagePanel(MenuPage::Settings),
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0.0),
                row_gap: px(12.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|page| {
            page.spawn((
                Text::new("Your choices save to this device."),
                TextFont::from_font_size(13.0),
                TextColor(MENU_MUTED),
            ));

            spawn_setting_row(
                page,
                "DISPLAY",
                "Borderless fullscreen",
                "Use the full display area. F11 also toggles this setting.",
                MenuSetting::Fullscreen,
                settings.borderless_fullscreen,
            );
            spawn_setting_row(
                page,
                "DISPLAY",
                "Custom window bar",
                "Use the in-game title bar. Turn off to use the system title bar.",
                MenuSetting::WindowBar,
                settings.custom_window_bar,
            );
            spawn_setting_row(
                page,
                "GUIDANCE",
                "Mission checklist",
                "Show completed goals and your next milestone during flight.",
                MenuSetting::MissionGuidance,
                settings.show_tutorial,
            );
            spawn_setting_row(
                page,
                "FLIGHT CONTROLS",
                "On-screen controls",
                "Show the throttle, steering, and RCS controls. F2 toggles them in flight.",
                MenuSetting::FlightControls,
                settings.show_on_screen_controls,
            );
        });
}

fn spawn_setting_row(
    parent: &mut ChildSpawnerCommands<'_>,
    category: &str,
    title: &str,
    description: &str,
    setting: MenuSetting,
    enabled: bool,
) {
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(14.0),
                row_gap: px(10.0),
                padding: UiRect::all(px(14.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(CornerRadius::circular(px(7.0))),
                ..default()
            },
            BackgroundColor(MENU_PANEL),
            uniform_border(MENU_LINE),
        ))
        .with_children(|row| {
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(240.0),
                row_gap: px(4.0),
                ..default()
            })
            .with_children(|copy| {
                copy.spawn((
                    Text::new(category),
                    TextFont::from_font_size(10.0),
                    TextColor(UI_ACCENT),
                ));
                copy.spawn((
                    Text::new(title),
                    TextFont::from_font_size(15.0),
                    TextColor(UI_TEXT),
                ));
                copy.spawn((
                    Text::new(description),
                    TextFont::from_font_size(11.0),
                    TextColor(MENU_MUTED),
                ));
            });

            let mut toggle = row.spawn((
                Button,
                Hovered::default(),
                MenuButtonRole(MenuButtonKind::Setting),
                Tooltip(String::from("Change this setting")),
                Node {
                    width: px(170.0),
                    min_height: px(48.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::axes(px(12.0), px(8.0)),
                    border: UiRect::all(px(1.0)),
                    border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
                    ..default()
                },
                BackgroundColor(BTN_BG),
                uniform_border(BTN_BORDER),
            ));
            bind_menu_action(&mut toggle, MenuAction::ToggleSetting(setting));
            toggle.with_children(|button| {
                button.spawn((
                    MenuSettingLabel(setting),
                    Text::new(if enabled { "ON" } else { "OFF" }),
                    TextFont::from_font_size(13.0),
                    TextColor(UI_TEXT),
                    Pickable::IGNORE,
                ));
            });
        });
}

fn spawn_menu_button(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    title: &str,
    detail: &str,
    icon: Option<UiIconKind>,
    action: MenuAction,
    kind: MenuButtonKind,
    width: Val,
) {
    let mut button = parent.spawn((
        Button,
        Hovered::default(),
        MenuButtonRole(kind),
        Tooltip(detail.to_owned()),
        Node {
            width,
            min_height: px(48.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(10.0),
            padding: UiRect::axes(px(12.0), px(8.0)),
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(CornerRadius::circular(px(6.0))),
            ..default()
        },
        BackgroundColor(BTN_BG),
        uniform_border(BTN_BORDER),
    ));
    bind_menu_action(&mut button, action);
    button.with_children(|button| {
        spawn_menu_icon(button, icons, icon, 20.0);
        button
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0.0),
                row_gap: px(2.0),
                ..default()
            })
            .with_children(|copy| {
                if !title.is_empty() {
                    copy.spawn((
                        Text::new(title),
                        TextFont::from_font_size(13.0),
                        TextColor(UI_TEXT),
                        Pickable::IGNORE,
                    ));
                }
                if !detail.is_empty() {
                    copy.spawn((
                        Text::new(detail),
                        TextFont::from_font_size(10.0),
                        TextColor(MENU_MUTED),
                        Pickable::IGNORE,
                    ));
                }
            });
    });
}

fn spawn_menu_icon(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    icon: Option<UiIconKind>,
    size: f32,
) {
    let Some(handle) = icon.and_then(|kind| icons.ui_icons.get(&kind)) else {
        return;
    };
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

fn bind_menu_action(button: &mut EntityCommands<'_>, action: MenuAction) {
    button.observe(
        move |_activate: On<'_, '_, Activate>, mut context: MenuActionContext<'_, '_>| {
            apply_menu_action(action, &mut context);
        },
    );
}

fn apply_menu_action(action: MenuAction, context: &mut MenuActionContext<'_, '_>) {
    match action {
        MenuAction::Navigate(page) => context.menu.page = page,
        MenuAction::OpenEditor => context.next_mode.set(GameMode::Editor),
        MenuAction::BuildPreset(preset) => {
            set_active_preset(preset, &mut context.blueprint, &context.catalog);
            context.next_mode.set(GameMode::Editor);
        }
        MenuAction::LaunchPreset(preset) => {
            set_active_preset(preset, &mut context.blueprint, &context.catalog);
            context.next_mode.set(GameMode::Flight);
        }
        MenuAction::ContinueQuickSave => match load_quicksave() {
            Ok((world, maneuver)) => {
                context
                    .commands
                    .insert_resource(PendingFlightLoad { world, maneuver });
                context.next_mode.set(GameMode::Flight);
            }
            Err(err) => set_menu_status(
                &mut context.status,
                format!("Could not load quicksave: {err}"),
            ),
        },
        MenuAction::LoadSlot(slot) => match load_quicksave_slot(slot) {
            Ok((world, maneuver)) => {
                context
                    .commands
                    .insert_resource(PendingFlightLoad { world, maneuver });
                context.next_mode.set(GameMode::Flight);
            }
            Err(err) => set_menu_status(
                &mut context.status,
                format!("Could not load flight slot {slot}: {err}"),
            ),
        },
        MenuAction::SelectLaunchSystem(system) => {
            *context.launch_system = system;
            set_menu_status(
                &mut context.status,
                format!("Launch system set to {}.", system.label()),
            );
        }
        MenuAction::ToggleSetting(setting) => toggle_setting(setting, context),
    }
}

fn set_active_preset(
    preset: VehiclePreset,
    active: &mut ActiveBlueprint,
    catalog: &LivePartCatalog,
) {
    active.blueprint = match preset {
        VehiclePreset::KeplerI => starter_two_stage_blueprint(&catalog.sim_catalog),
        VehiclePreset::MoonExplorer => lunar_capable_blueprint(&catalog.sim_catalog),
    };
    active.selected_part_id = active.blueprint.parts.first().map(|part| part.instance_id);
    active.active_palette_spec = String::from("tank_small");
    active.dirty = true;
}

fn toggle_setting(setting: MenuSetting, context: &mut MenuActionContext<'_, '_>) {
    match setting {
        MenuSetting::Fullscreen => {
            let next_value = !context.settings.borderless_fullscreen;
            let Ok(mut window) = context.windows.single_mut() else {
                set_menu_status(
                    &mut context.status,
                    String::from(
                        "Could not change fullscreen because the primary window is unavailable.",
                    ),
                );
                return;
            };
            window.mode = if next_value {
                WindowMode::BorderlessFullscreen(MonitorSelection::Current)
            } else {
                WindowMode::Windowed
            };
            context.settings.borderless_fullscreen = next_value;
        }
        MenuSetting::WindowBar => {
            context.settings.custom_window_bar = !context.settings.custom_window_bar;
        }
        MenuSetting::MissionGuidance => {
            context.settings.show_tutorial = !context.settings.show_tutorial;
        }
        MenuSetting::FlightControls => {
            context.settings.show_on_screen_controls = !context.settings.show_on_screen_controls;
        }
    }

    let status = match save_settings(
        context.settings.borderless_fullscreen,
        context.settings.show_tutorial,
        context.settings.show_on_screen_controls,
        context.settings.custom_window_bar,
    ) {
        Ok(()) => String::from("Settings saved."),
        Err(err) => {
            warn!("Could not save settings: {err}");
            format!("Setting changed, but could not save it: {err}")
        }
    };
    set_menu_status(&mut context.status, status);
}

fn set_menu_status(status: &mut Query<'_, '_, &mut Text, With<MenuStatusText>>, message: String) {
    if let Ok(mut text) = status.single_mut() {
        text.0 = message;
    } else {
        warn!("Could not show menu status because the status label is unavailable.");
    }
}

fn sync_main_menu(
    menu: Res<'_, MenuUiState>,
    settings: Res<'_, AppSettings>,
    launch_system: Res<'_, ActiveLaunchSystem>,
    mut panels: Query<'_, '_, (&MenuPagePanel, &mut Node)>,
    mut titles: Query<
        '_,
        '_,
        &mut Text,
        (
            With<MenuPageTitle>,
            Without<MenuSystemSummary>,
            Without<MenuSettingLabel>,
        ),
    >,
    mut system_labels: Query<
        '_,
        '_,
        &mut Text,
        (
            With<MenuSystemSummary>,
            Without<MenuPageTitle>,
            Without<MenuSettingLabel>,
        ),
    >,
    mut setting_labels: Query<
        '_,
        '_,
        (&MenuSettingLabel, &mut Text),
        (Without<MenuPageTitle>, Without<MenuSystemSummary>),
    >,
) {
    for (panel, mut node) in &mut panels {
        node.display = if panel.0 == menu.page {
            Display::Flex
        } else {
            Display::None
        };
    }

    if let Ok(mut title) = titles.single_mut() {
        let label = match menu.page {
            MenuPage::Overview => "Flight Deck",
            MenuPage::Missions => "New Mission",
            MenuPage::SavedFlights => "Saved Flights",
            MenuPage::Settings => "Settings",
        };
        if title.0 != label {
            title.0 = String::from(label);
        }
    }

    if let Ok(mut label) = system_labels.single_mut() {
        let system_name = launch_system.label();
        if label.0 != system_name {
            label.0 = String::from(system_name);
        }
    }

    for (setting, mut label) in &mut setting_labels {
        let value = match setting.0 {
            MenuSetting::Fullscreen => settings.borderless_fullscreen,
            MenuSetting::WindowBar => settings.custom_window_bar,
            MenuSetting::MissionGuidance => settings.show_tutorial,
            MenuSetting::FlightControls => settings.show_on_screen_controls,
        };
        let value = if value { "ON" } else { "OFF" };
        if label.0 != value {
            label.0 = String::from(value);
        }
    }
}

fn style_menu_buttons(
    menu: Res<'_, MenuUiState>,
    launch_system: Res<'_, ActiveLaunchSystem>,
    mut buttons: MenuButtonStyleQuery<'_, '_>,
) {
    for (hovered, pressed, role, mut background, mut border) in &mut buttons {
        let active = match role.0 {
            MenuButtonKind::Navigation(page) => page == menu.page,
            MenuButtonKind::LaunchSystem(system) => system == *launch_system,
            MenuButtonKind::Primary | MenuButtonKind::Secondary | MenuButtonKind::Setting => false,
        };
        let primary = matches!(role.0, MenuButtonKind::Primary);
        let base = if primary {
            BTN_BG_PRIMARY
        } else if active {
            BTN_BG_ACTIVE
        } else {
            BTN_BG
        };
        background.0 = if pressed {
            BTN_BG_PRIMARY_PRESSED
        } else if hovered.get() {
            if primary || active {
                BTN_BG_PRIMARY_HOVER
            } else {
                BTN_BG_HOVER
            }
        } else {
            base
        };

        let edge = if primary || active {
            BORDER_SELECTED
        } else {
            BTN_BORDER
        };
        *border = uniform_border(edge);
    }
}

fn handle_main_menu_shortcuts(
    keys: Res<'_, ButtonInput<KeyCode>>,
    mut menu: ResMut<'_, MenuUiState>,
    mut next_mode: ResMut<'_, NextState<GameMode>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        menu.page = MenuPage::Overview;
    } else if keys.just_pressed(KeyCode::KeyM) {
        menu.page = MenuPage::Missions;
    } else if keys.just_pressed(KeyCode::KeyS) {
        menu.page = MenuPage::SavedFlights;
    } else if keys.just_pressed(KeyCode::KeyO) {
        menu.page = MenuPage::Settings;
    } else if keys.just_pressed(KeyCode::KeyB) {
        next_mode.set(GameMode::Editor);
    }
}

fn cleanup_main_menu(
    mut commands: Commands<'_, '_>,
    query: Query<'_, '_, Entity, With<MainMenuEntity>>,
) {
    for entity in &query {
        commands.entity(entity).despawn();
    }
    commands.remove_resource::<MenuUiState>();
}

impl Plugin for MainMenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(GameMode::Menu), setup_main_menu)
            .add_systems(OnExit(GameMode::Menu), cleanup_main_menu)
            .add_systems(
                Update,
                (
                    sync_main_menu,
                    style_menu_buttons,
                    handle_main_menu_shortcuts,
                    fit_menu_banner_images,
                )
                    .run_if(in_state(GameMode::Menu)),
            );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    #[test]
    fn sync_menu_updates_distinct_text_labels_without_query_conflicts() {
        let mut world = World::new();
        world.insert_resource(MenuUiState {
            page: MenuPage::Missions,
        });
        world.insert_resource(AppSettings::default());
        world.insert_resource(ActiveLaunchSystem::KeplerMoon);

        let panel = world
            .spawn((MenuPagePanel(MenuPage::Missions), Node::default()))
            .id();
        let title = world.spawn((MenuPageTitle, Text::new("Flight Deck"))).id();
        let system = world.spawn((MenuSystemSummary, Text::new("Unknown"))).id();
        let setting = world
            .spawn((MenuSettingLabel(MenuSetting::Fullscreen), Text::new("ON")))
            .id();

        let mut schedule = Schedule::default();
        schedule.add_systems(sync_main_menu);
        schedule.run(&mut world);

        assert_eq!(
            world.get::<Node>(panel).expect("panel node exists").display,
            Display::Flex
        );
        assert_eq!(
            world.get::<Text>(title).expect("title text exists").0,
            "New Mission"
        );
        assert_eq!(
            world.get::<Text>(system).expect("system text exists").0,
            "Kepler Prime-Moon"
        );
        assert_eq!(
            world.get::<Text>(setting).expect("setting text exists").0,
            "OFF"
        );
    }
}
