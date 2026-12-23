//! @file main.rs
//!
//! @version 1.4.0
//! @author BleckWolf25
//! @license MIT
//!
//! @summary Application entrypoint and Bevy plugin wiring for Kepler Yard
//!
//! @description
//! Configures Bevy 0.20.1 with 2D rendering, HDR bloom, hot-reloading asset file watching,
//! custom WESL shader materials, automatic RON part discovery, procedural part & UI icons,
//! categorized freeform VAB editor, and full cislunar N-body flight.
//!
//! @since 21/11/2026
//! @updated 22/11/2026
// The project header uses bare author metadata rather than doc-markdown code formatting.
#![allow(clippy::doc_markdown)]
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
// ---------- IMPORTS
use bevy::asset::AssetPlugin;
use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode, WindowResolution};
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use winit::window::Icon;

pub(crate) const WINDOW_ICON_SIZE: u32 = 64;
pub(crate) const WINDOW_ICON_RGBA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/kepleryard-window-icon.rgba"));

// ---------- DECLARATIONS / IMPLEMENTATION

mod camera;
mod editor;
mod flight;
mod flight_fx;
mod flight_hud;
mod main_menu;
mod part_catalog;
mod part_icons;
mod procedural_mesh;
mod save_io;
mod shaders;
mod state;
mod ui_kit;
mod window_bar;

fn toggle_fullscreen(
    keys: Res<'_, ButtonInput<KeyCode>>,
    mut settings: ResMut<'_, state::AppSettings>,
    mut windows: Query<'_, '_, &mut Window>,
) {
    if keys.just_pressed(KeyCode::F11)
        && let Ok(mut window) = windows.single_mut()
    {
        window.mode = if matches!(window.mode, WindowMode::Windowed) {
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        } else {
            WindowMode::Windowed
        };
        settings.borderless_fullscreen = matches!(
            window.mode,
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        );
        if let Err(err) = save_io::save_settings(
            settings.borderless_fullscreen,
            settings.show_tutorial,
            settings.show_on_screen_controls,
            settings.custom_window_bar,
        ) {
            warn!("Could not save settings: {err}");
        }
    }
}

fn asset_root() -> Result<PathBuf, Error> {
    let executable_assets = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|directory| directory.join("assets")));
    if let Some(path) = executable_assets.filter(|path| path.is_dir()) {
        return Ok(path);
    }

    let working_directory_assets = PathBuf::from("assets");
    if working_directory_assets.is_dir() {
        return Ok(working_directory_assets);
    }

    let source_assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    if source_assets.is_dir() {
        return Ok(source_assets);
    }

    Err(Error::new(
        ErrorKind::NotFound,
        "could not find the assets folder beside the executable or in the app source",
    ))
}

fn set_window_icon(
    primary_windows: Query<'_, '_, Entity, With<PrimaryWindow>>,
    mut icon_set: Local<'_, bool>,
    _main_thread: NonSendMarker,
) {
    if *icon_set {
        return;
    }
    let Ok(entity) = primary_windows.single() else {
        return;
    };
    match Icon::from_rgba(
        WINDOW_ICON_RGBA.to_vec(),
        WINDOW_ICON_SIZE,
        WINDOW_ICON_SIZE,
    ) {
        Ok(icon) => {
            *icon_set = bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
                let Some(window) = windows.get_window(entity) else {
                    return false;
                };
                window.set_window_icon(Some(icon));
                true
            });
        }
        Err(error) => {
            error!("Could not create the KeplerYard window icon: {error}");
            *icon_set = true;
        }
    }
}

fn main() -> Result<(), Error> {
    let asset_path = asset_root()?.to_string_lossy().into_owned();
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.010, 0.015, 0.032)))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: String::from("Kepler Yard"),
                        resolution: WindowResolution::new(1520, 940),
                        ..default()
                    }),
                    ..default()
                })
                .set(AssetPlugin {
                    file_path: asset_path,
                    watch_for_changes_override: Some(true),
                    ..default()
                }),
        )
        .init_state::<state::GameMode>()
        .add_plugins((
            state::StatePlugin,
            ui_kit::UiKitPlugin,
            main_menu::MainMenuPlugin,
            part_catalog::PartCatalogPlugin,
            part_icons::PartIconsPlugin,
            shaders::KeplerShadersPlugin,
            camera::FloatingCameraPlugin,
            editor::EditorPlugin,
            flight::FlightPlugin,
            window_bar::WindowBarPlugin,
        ))
        .add_systems(Update, (toggle_fullscreen, set_window_icon))
        .run();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Icon, WINDOW_ICON_RGBA, WINDOW_ICON_SIZE};

    #[test]
    fn embedded_window_icon_has_valid_rgba_dimensions() {
        assert!(
            Icon::from_rgba(
                WINDOW_ICON_RGBA.to_vec(),
                WINDOW_ICON_SIZE,
                WINDOW_ICON_SIZE
            )
            .is_ok()
        );
    }
}

// ---------- EXPORTS
