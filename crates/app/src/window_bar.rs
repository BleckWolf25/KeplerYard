//! @file `window_bar.rs`
//!
//! @version 1.0.0
//! @author `BleckWolf25`
//! @license MIT
//!
//! @summary Custom in-game window bar with a settings toggle between the system bar and the custom bar
//!
//! @description
//! Draws a title bar with drag, minimize, maximize, and close controls when the custom window bar is
//! enabled in Settings. In custom mode the native window decorations are removed and invisible edge
//! handles resize the window. Turning the setting off restores the native decorations and hides the
//! custom bar. Fullscreen modes always hide the custom bar. Top-anchored UI panels carry
//! `WindowTopInset` or `WindowPaddingTopInset` so they move down while the bar is visible.
//!
//! @since 23/12/2026
//! @updated 23/12/2026
#![allow(clippy::doc_markdown)]

// ---------- IMPORTS

use crate::part_icons::{PartIconRegistry, UiIconKind};
use crate::state::AppSettings;
use crate::ui_kit::UI_TEXT;
use bevy::ecs::system::NonSendMarker;
use bevy::picking::Pickable;
use bevy::picking::events::PointerPress;
use bevy::picking::hover::Hovered;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button};
use bevy::window::{PrimaryWindow, WindowCloseRequested, WindowMode};
use winit::window::ResizeDirection;

// ---------- CONSTANTS

pub const WINDOW_BAR_HEIGHT: f32 = 32.0;
const BAR_BUTTON_WIDTH: f32 = 46.0;
const BAR_BUTTONS_TOTAL_WIDTH: f32 = BAR_BUTTON_WIDTH * 3.0;
const BAR_BG: Color = Color::srgba(0.022, 0.034, 0.058, 0.98);
const BAR_BORDER: Color = Color::srgba(0.95, 0.64, 0.28, 0.38);
const BAR_BUTTON_HOVER: Color = Color::srgba(0.11, 0.15, 0.21, 0.98);
const BAR_CLOSE_HOVER: Color = Color::srgba(0.62, 0.16, 0.18, 0.98);
const RESIZE_EDGE_PX: f32 = 4.0;
const RESIZE_CORNER_PX: f32 = 10.0;

// ---------- TYPES

/// Marks the custom window bar root node.
#[derive(Component)]
struct WindowBarRoot;

/// Marks the full-screen layer that holds the invisible resize edge handles.
#[derive(Component)]
struct WindowBarResizeLayer;

/// One of the three title bar buttons.
#[derive(Component, Clone, Copy)]
struct WindowBarButton(WindowBarButtonKind);

/// Marks the icon inside the maximize button, which changes to restore while maximized.
#[derive(Component)]
struct WindowMaximizeIcon;

#[derive(Clone, Copy)]
enum WindowBarButtonKind {
    Minimize,
    Maximize,
    Close,
}

/// Add to an absolutely positioned top-anchored node. `base_px` is the `top` value without the bar.
#[derive(Component, Clone, Copy)]
pub struct WindowTopInset {
    pub base_px: f32,
}

/// Add to a layout root whose `padding.top` must move down while the custom bar is visible.
#[derive(Component, Clone, Copy)]
pub struct WindowPaddingTopInset {
    pub base_px: f32,
}

#[derive(Resource, Default)]
#[allow(clippy::struct_excessive_bools)]
struct WindowBarRequests {
    drag: bool,
    resize: Option<ResizeDirection>,
    minimize: bool,
    toggle_maximize: bool,
    close: bool,
}

#[derive(Resource, Default)]
struct WindowBarState {
    maximized: bool,
}

pub struct WindowBarPlugin;

// ---------- DECLARATIONS / IMPLEMENTATION

/// True when the custom bar is enabled and the window is in windowed mode.
#[must_use]
pub const fn window_bar_visible(settings: AppSettings, window: &Window) -> bool {
    settings.custom_window_bar && matches!(window.mode, WindowMode::Windowed)
}

fn spawn_window_bar(mut commands: Commands<'_, '_>, icons: Res<'_, PartIconRegistry>) {
    commands
        .spawn((
            WindowBarRoot,
            Pickable::IGNORE,
            GlobalZIndex(200),
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(0.0),
                top: px(0.0),
                height: px(WINDOW_BAR_HEIGHT),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Stretch,
                border: UiRect {
                    bottom: px(1.0),
                    ..default()
                },
                ..default()
            },
            BackgroundColor(BAR_BG),
            BorderColor {
                bottom: BAR_BORDER,
                ..default()
            },
        ))
        .with_children(|root| {
            spawn_drag_region(root, &icons);
            spawn_bar_buttons(root, &icons);
        });

    commands
        .spawn((
            WindowBarResizeLayer,
            Pickable::IGNORE,
            GlobalZIndex(201),
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(0.0),
                width: percent(100.0),
                height: percent(100.0),
                ..default()
            },
        ))
        .with_children(spawn_resize_handles);
}

fn spawn_drag_region(parent: &mut ChildSpawnerCommands<'_>, icons: &PartIconRegistry) {
    let mut region = parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(0.0),
            right: px(BAR_BUTTONS_TOTAL_WIDTH),
            top: px(0.0),
            bottom: px(0.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(8.0),
            padding: UiRect::axes(px(12.0), px(0.0)),
            ..default()
        },
    ));
    region.observe(
        move |ev: On<'_, '_, PointerPress>, mut requests: ResMut<'_, WindowBarRequests>| {
            if ev.button == PointerButton::Primary {
                requests.drag = true;
            }
        },
    );
    region.with_children(|bar| {
        bar.spawn((
            ImageNode {
                image: icons.app_icon.clone(),
                ..default()
            },
            Pickable::IGNORE,
            Node {
                width: px(16.0),
                height: px(16.0),
                min_width: px(16.0),
                min_height: px(16.0),
                flex_shrink: 0.0,
                ..default()
            },
        ));
        bar.spawn((
            Text::new("KEPLER YARD"),
            TextFont::from_font_size(11.5),
            TextColor(UI_TEXT),
            Pickable::IGNORE,
        ));
    });
}

fn spawn_bar_buttons(parent: &mut ChildSpawnerCommands<'_>, icons: &PartIconRegistry) {
    parent
        .spawn((
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                right: px(0.0),
                top: px(0.0),
                bottom: px(0.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Stretch,
                ..default()
            },
        ))
        .with_children(|controls| {
            spawn_bar_button(
                controls,
                icons,
                UiIconKind::WindowMinimize,
                WindowBarButtonKind::Minimize,
                |requests: &mut WindowBarRequests| requests.minimize = true,
            );
            spawn_bar_button(
                controls,
                icons,
                UiIconKind::WindowMaximize,
                WindowBarButtonKind::Maximize,
                |requests: &mut WindowBarRequests| requests.toggle_maximize = true,
            );
            spawn_bar_button(
                controls,
                icons,
                UiIconKind::WindowClose,
                WindowBarButtonKind::Close,
                |requests: &mut WindowBarRequests| requests.close = true,
            );
        });
}

fn spawn_bar_button(
    parent: &mut ChildSpawnerCommands<'_>,
    icons: &PartIconRegistry,
    icon: UiIconKind,
    kind: WindowBarButtonKind,
    set_request: fn(&mut WindowBarRequests),
) {
    let mut button = parent.spawn((
        Button,
        Hovered::default(),
        WindowBarButton(kind),
        Node {
            width: px(BAR_BUTTON_WIDTH),
            height: percent(100.0),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::NONE),
    ));
    button.observe(
        move |_act: On<'_, '_, Activate>, mut requests: ResMut<'_, WindowBarRequests>| {
            set_request(&mut requests);
        },
    );
    button.with_children(|b| {
        if let Some(handle) = icons.ui_icons.get(&icon) {
            let mut image = b.spawn((
                ImageNode {
                    image: handle.clone(),
                    color: UI_TEXT,
                    ..default()
                },
                Pickable::IGNORE,
                Node {
                    width: px(13.0),
                    height: px(13.0),
                    ..default()
                },
            ));
            if matches!(kind, WindowBarButtonKind::Maximize) {
                image.insert(WindowMaximizeIcon);
            }
        }
    });
}

#[allow(clippy::too_many_lines)]
fn spawn_resize_handles(layer: &mut ChildSpawnerCommands<'_>) {
    let handles = [
        (
            ResizeDirection::North,
            Node {
                position_type: PositionType::Absolute,
                left: px(RESIZE_CORNER_PX),
                right: px(RESIZE_CORNER_PX),
                top: px(0.0),
                height: px(RESIZE_EDGE_PX),
                ..default()
            },
        ),
        (
            ResizeDirection::South,
            Node {
                position_type: PositionType::Absolute,
                left: px(RESIZE_CORNER_PX),
                right: px(RESIZE_CORNER_PX),
                bottom: px(0.0),
                height: px(RESIZE_EDGE_PX),
                ..default()
            },
        ),
        (
            ResizeDirection::West,
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(RESIZE_CORNER_PX),
                bottom: px(RESIZE_CORNER_PX),
                width: px(RESIZE_EDGE_PX),
                ..default()
            },
        ),
        (
            ResizeDirection::East,
            Node {
                position_type: PositionType::Absolute,
                right: px(0.0),
                top: px(RESIZE_CORNER_PX),
                bottom: px(RESIZE_CORNER_PX),
                width: px(RESIZE_EDGE_PX),
                ..default()
            },
        ),
        (
            ResizeDirection::NorthWest,
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                top: px(0.0),
                width: px(RESIZE_CORNER_PX),
                height: px(RESIZE_CORNER_PX),
                ..default()
            },
        ),
        (
            ResizeDirection::NorthEast,
            Node {
                position_type: PositionType::Absolute,
                right: px(0.0),
                top: px(0.0),
                width: px(RESIZE_CORNER_PX),
                height: px(RESIZE_CORNER_PX),
                ..default()
            },
        ),
        (
            ResizeDirection::SouthWest,
            Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                bottom: px(0.0),
                width: px(RESIZE_CORNER_PX),
                height: px(RESIZE_CORNER_PX),
                ..default()
            },
        ),
        (
            ResizeDirection::SouthEast,
            Node {
                position_type: PositionType::Absolute,
                right: px(0.0),
                bottom: px(0.0),
                width: px(RESIZE_CORNER_PX),
                height: px(RESIZE_CORNER_PX),
                ..default()
            },
        ),
    ];

    for (direction, node) in handles {
        layer
            .spawn((node, BackgroundColor(Color::NONE)))
            .observe(
                move |ev: On<'_, '_, PointerPress>, mut requests: ResMut<'_, WindowBarRequests>| {
                    if ev.button == PointerButton::Primary {
                        requests.resize = Some(direction);
                    }
                },
            );
    }
}

fn process_window_bar_requests(
    mut requests: ResMut<'_, WindowBarRequests>,
    mut state: ResMut<'_, WindowBarState>,
    mut windows: Query<'_, '_, (Entity, &mut Window), With<PrimaryWindow>>,
    mut close_requests: MessageWriter<'_, WindowCloseRequested>,
    _main_thread: NonSendMarker,
) {
    let drag = std::mem::take(&mut requests.drag);
    let resize = requests.resize.take();
    let minimize = std::mem::take(&mut requests.minimize);
    let toggle_maximize = std::mem::take(&mut requests.toggle_maximize);
    let close = std::mem::take(&mut requests.close);
    if !(drag || resize.is_some() || minimize || toggle_maximize || close) {
        return;
    }
    let Ok((entity, mut window)) = windows.single_mut() else {
        return;
    };
    if minimize {
        window.set_minimized(true);
    }
    if toggle_maximize {
        state.maximized = !state.maximized;
        window.set_maximized(state.maximized);
    }
    if drag && state.maximized {
        state.maximized = false;
        window.set_maximized(false);
    }
    if close {
        close_requests.write(WindowCloseRequested { window: entity });
    }
    if drag || resize.is_some() {
        bevy::winit::WINIT_WINDOWS.with_borrow(|winit_windows| {
            let Some(winit_window) = winit_windows.get_window(entity) else {
                return;
            };
            if drag {
                let _ = winit_window.drag_window();
            }
            if let Some(direction) = resize {
                let _ = winit_window.drag_resize_window(direction);
            }
        });
    }
}

fn sync_window_chrome(
    settings: Res<'_, AppSettings>,
    mut windows: Query<'_, '_, &mut Window, With<PrimaryWindow>>,
    mut bar_q: Query<'_, '_, &mut Node, With<WindowBarRoot>>,
    mut layer_q: Query<'_, '_, &mut Node, (With<WindowBarResizeLayer>, Without<WindowBarRoot>)>,
) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let visible = window_bar_visible(*settings, &window);
    let want_display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    if let Ok(mut bar) = bar_q.single_mut()
        && bar.display != want_display
    {
        bar.display = want_display;
    }
    if let Ok(mut layer) = layer_q.single_mut()
        && layer.display != want_display
    {
        layer.display = want_display;
    }
    let want_decorations = !visible;
    if window.decorations != want_decorations {
        window.decorations = want_decorations;
    }
}

fn sync_window_insets(
    settings: Res<'_, AppSettings>,
    windows: Query<'_, '_, &Window, With<PrimaryWindow>>,
    mut top_q: Query<'_, '_, (&WindowTopInset, &mut Node)>,
    mut padding_q: Query<'_, '_, (&WindowPaddingTopInset, &mut Node), Without<WindowTopInset>>,
) {
    let inset = windows.single().map_or(0.0, |window| {
        if window_bar_visible(*settings, window) {
            WINDOW_BAR_HEIGHT
        } else {
            0.0
        }
    });
    for (marker, mut node) in &mut top_q {
        let target = px(marker.base_px + inset);
        if node.top != target {
            node.top = target;
        }
    }
    for (marker, mut node) in &mut padding_q {
        let target = px(marker.base_px + inset);
        if node.padding.top != target {
            node.padding.top = target;
        }
    }
}

fn sync_maximize_button_icon(
    state: Res<'_, WindowBarState>,
    icons: Res<'_, PartIconRegistry>,
    mut icons_q: Query<'_, '_, &mut ImageNode, With<WindowMaximizeIcon>>,
) {
    if !(state.is_changed() || icons.is_changed()) {
        return;
    }
    let kind = if state.maximized {
        UiIconKind::WindowRestore
    } else {
        UiIconKind::WindowMaximize
    };
    let Some(handle) = icons.ui_icons.get(&kind) else {
        return;
    };
    for mut image in &mut icons_q {
        if image.image != *handle {
            image.image = handle.clone();
        }
    }
}

fn style_window_bar_buttons(
    mut buttons: Query<
        '_, '_, (&WindowBarButton, &Hovered, &mut BackgroundColor), Changed<Hovered>
    >,
) {
    for (button, hovered, mut background) in &mut buttons {
        background.0 = if hovered.get() {
            match button.0 {
                WindowBarButtonKind::Close => BAR_CLOSE_HOVER,
                WindowBarButtonKind::Minimize | WindowBarButtonKind::Maximize => BAR_BUTTON_HOVER,
            }
        } else {
            Color::NONE
        };
    }
}

impl Plugin for WindowBarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WindowBarRequests>()
            .init_resource::<WindowBarState>()
            .add_systems(Startup, spawn_window_bar)
            .add_systems(
                Update,
                (
                    process_window_bar_requests,
                    sync_window_chrome,
                    sync_window_insets,
                    sync_maximize_button_icon,
                    style_window_bar_buttons,
                ),
            );
    }
}
