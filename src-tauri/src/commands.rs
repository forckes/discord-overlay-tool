use std::sync::Arc;

use tauri::{AppHandle, State, WebviewWindow};

use crate::command_mode::ensure_hook_started;
use crate::contract::{HookStatus, OverlaySnapshot};
use crate::state::AppState;

#[tauri::command]
pub fn overlay_ready(
    window: WebviewWindow,
    state: State<'_, Arc<AppState>>,
) -> Result<OverlaySnapshot, String> {
    window.show().map_err(|error| error.to_string())?;
    window
        .set_always_on_top(true)
        .map_err(|error| error.to_string())?;
    window
        .set_ignore_cursor_events(true)
        .map_err(|error| error.to_string())?;
    let _ = state.set_hud_visible(true);
    Ok(state.snapshot())
}

#[tauri::command]
pub fn get_overlay_snapshot(state: State<'_, Arc<AppState>>) -> OverlaySnapshot {
    state.snapshot()
}

#[tauri::command]
pub fn set_overlay_interactive(
    window: WebviewWindow,
    interactive: bool,
) -> Result<(), String> {
    window
        .set_ignore_cursor_events(!interactive)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn retry_keyboard_hook(state: State<'_, Arc<AppState>>) -> Result<HookStatus, String> {
    Ok(ensure_hook_started(state.inner()))
}

#[tauri::command]
pub fn open_accessibility_settings(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use tauri_plugin_opener::OpenerExt;
        app.opener()
            .open_url(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
                None::<&str>,
            )
            .map_err(|error| error.to_string())
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Ok(())
    }
}
