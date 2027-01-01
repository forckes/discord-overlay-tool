use std::sync::Arc;

use tauri::{AppHandle, Manager, WindowEvent};

use crate::contract::CommandModeExitReason;
use crate::state::AppState;

pub const SETTINGS_WINDOW_LABEL: &str = "settings";

fn settings_window(app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
    app.get_webview_window(SETTINGS_WINDOW_LABEL)
        .ok_or_else(|| "settings window is unavailable".to_string())
}

/// Shows, unminimizes, and focuses the `settings` window. Never touches the
/// overlay window. Sets `HookShared.suspended`, exits Command Mode with reason
/// `suspended`, and emits `settings-window-changed { open: true, focused: true }`.
pub fn open(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let window = settings_window(app)?;
    if state.runtime.is_active() {
        state.exit_command_mode(CommandModeExitReason::Suspended);
    }
    state.set_suspended(true);
    window.show().map_err(|error| error.to_string())?;
    let _ = window.unminimize();
    window.set_focus().map_err(|error| error.to_string())?;
    state.set_settings_window(true, true);
    Ok(())
}

/// Hides the settings window and clears suspension.
pub fn close(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let window = settings_window(app)?;
    window.hide().map_err(|error| error.to_string())?;
    state.set_suspended(false);
    state.set_settings_window(false, false);
    Ok(())
}

/// Hides on `CloseRequested` (never destroys), clears suspension on focus loss.
pub fn attach_window_events(app: &AppHandle) {
    let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) else {
        return;
    };
    let app_handle = app.clone();

    window.on_window_event(move |event| {
        let Some(state) = app_handle
            .try_state::<Arc<AppState>>()
            .map(|state| state.inner().clone())
        else {
            return;
        };

        match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if let Err(error) = close(&app_handle, &state) {
                    eprintln!("[settings] failed to hide settings window: {error}");
                }
            }
            WindowEvent::Focused(true) => {
                state.set_suspended(true);
                state.set_settings_window(true, true);
            }
            WindowEvent::Focused(false) => {
                state.set_suspended(false);
                let visible = app_handle
                    .get_webview_window(SETTINGS_WINDOW_LABEL)
                    .and_then(|window| window.is_visible().ok())
                    .unwrap_or(false);
                state.set_settings_window(visible, false);
            }
            _ => {}
        }
    });
}
