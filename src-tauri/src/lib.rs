mod command_mode;
mod commands;
mod config;
mod contract;
mod discord;
mod overlay_window;
mod state;

use std::sync::mpsc;
use std::sync::Arc;

use tauri::{Manager, RunEvent};

use crate::command_mode::{ensure_hook_started, spawn_controller, CommandModeRuntime};
use crate::contract::COMMAND_MODE_TIMEOUT_MS;
use crate::discord::{spawn_discord_worker, DiscordHandle};
use crate::overlay_window::configure_overlay_window;
use crate::state::AppState;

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
            let state = AppState::new(app.handle().clone(), runtime, hook_tx, discord);

            app.manage(state.clone());
            configure_overlay_window(app.handle())?;
            spawn_controller(state.clone(), hook_rx);
            spawn_discord_worker(app.handle().clone(), state.clone(), discord_rx);
            let _ = ensure_hook_started(&state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::overlay_ready,
            commands::get_overlay_snapshot,
            commands::set_overlay_interactive,
            commands::retry_keyboard_hook,
            commands::open_accessibility_settings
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
