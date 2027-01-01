mod channels;
mod command_mode;
mod commands;
mod config;
mod contract;
mod discord;
mod overlay_window;
mod settings_window;
mod state;

use std::sync::mpsc;
use std::sync::Arc;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, RunEvent};

use crate::command_mode::{ensure_hook_started, spawn_controller, CommandModeRuntime};
use crate::contract::COMMAND_MODE_TIMEOUT_MS;
use crate::discord::{spawn_discord_worker, DiscordHandle};
use crate::overlay_window::configure_overlay_window;
use crate::state::AppState;

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let settings_item = MenuItem::with_id(app, "tray-settings", "Settings", true, None::<&str>)?;
    let toggle_item = MenuItem::with_id(app, "tray-toggle-hud", "Toggle HUD", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "tray-quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&settings_item, &toggle_item, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("Discord Overlay")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-settings" => {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    if let Err(error) = state.open_settings() {
                        eprintln!("[tray] failed to open settings: {error}");
                    }
                }
            }
            "tray-toggle-hud" => {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    state.toggle_hud();
                }
            }
            "tray-quit" => {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    state.shutdown();
                }
                app.exit(0);
            }
            _ => {}
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = dotenvy::from_filename("../.env");
    let _ = dotenvy::dotenv();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let runtime = Arc::new(CommandModeRuntime::new(COMMAND_MODE_TIMEOUT_MS));
            let (hook_tx, hook_rx) = mpsc::channel();
            let (discord_tx, discord_rx) = mpsc::channel();
            let discord = DiscordHandle::new(discord_tx);
            let state = AppState::new(
                app.handle().clone(),
                runtime,
                hook_tx,
                discord,
            );

            app.manage(state.clone());
            configure_overlay_window(app.handle())?;
            settings_window::attach_window_events(app.handle());
            spawn_controller(state.clone(), hook_rx);
            spawn_discord_worker(app.handle().clone(), state.clone(), discord_rx);
            let _ = ensure_hook_started(&state);
            if let Err(error) = build_tray(app.handle()) {
                eprintln!("[tray] failed to create system tray: {error}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::overlay_ready,
            commands::get_overlay_snapshot,
            commands::set_overlay_interactive,
            commands::retry_keyboard_hook,
            commands::open_accessibility_settings,
            commands::open_settings_window,
            commands::close_settings_window,
            commands::get_settings_state,
            commands::get_settings,
            commands::save_settings,
            commands::hide_guild_channel,
            commands::restore_guild_channels,
            commands::reorder_guild_channel,
            commands::refresh_guild_channels,
            commands::get_mini_chat,
            commands::dismiss_toast,
            commands::send_chat_message,
            commands::end_text_input,
            commands::note_text_input_activity,
            commands::set_pinned_chat_channel,
            commands::request_reauth
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. } | RunEvent::Exit) {
            if let Some(state) = app_handle.try_state::<Arc<AppState>>() {
                state.shutdown();
            }
        }
    });
}
