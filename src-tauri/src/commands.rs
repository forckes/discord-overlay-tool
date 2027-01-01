use std::sync::Arc;

use tauri::{AppHandle, State, WebviewWindow};

use crate::command_mode::ensure_hook_started;
use crate::contract::{HookStatus, OverlaySnapshot, SettingsPatch, SettingsState};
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

// ---- Settings window + Phase 4 commands --------------------------------

#[tauri::command]
pub fn open_settings_window(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.open_settings()
}

#[tauri::command]
pub fn close_settings_window(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    crate::settings_window::close(&app, state.inner())
}

#[tauri::command]
pub fn get_settings_state(state: State<'_, Arc<AppState>>) -> SettingsState {
    state.settings_state()
}

/// Alias for `get_settings_state` kept for callers using the shorter name.
#[tauri::command]
pub fn get_settings(state: State<'_, Arc<AppState>>) -> SettingsState {
    state.settings_state()
}

#[tauri::command]
pub fn save_settings(
    state: State<'_, Arc<AppState>>,
    patch: SettingsPatch,
) -> Result<SettingsState, String> {
    state.save_settings(patch)
}

#[tauri::command]
pub fn hide_guild_channel(
    state: State<'_, Arc<AppState>>,
    guild_id: String,
    channel_id: String,
) -> Result<SettingsState, String> {
    state.hide_guild_channel(&guild_id, &channel_id)
}

#[tauri::command]
pub fn restore_guild_channels(
    state: State<'_, Arc<AppState>>,
    guild_id: String,
    channel_id: Option<String>,
) -> Result<SettingsState, String> {
    state.restore_guild_channels_cmd(&guild_id, channel_id)
}

#[tauri::command]
pub fn reorder_guild_channel(
    state: State<'_, Arc<AppState>>,
    guild_id: String,
    channel_id: String,
    to_index: u32,
) -> Result<SettingsState, String> {
    state.reorder_guild_channel_cmd(&guild_id, &channel_id, to_index)
}

#[tauri::command]
pub fn refresh_guild_channels(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.publish_action(crate::contract::CommandAction::RefreshGuildChannels);
    state.sync_guild_channels();
    state.refresh_visible_member_counts();
    Ok(())
}

// ---- Phase 5 message and text-input commands --------------------------

#[tauri::command]
pub fn get_mini_chat(state: State<'_, Arc<AppState>>) -> crate::contract::MiniChatView {
    state.mini_chat_view()
}

#[tauri::command]
pub fn dismiss_toast(
    state: State<'_, Arc<AppState>>,
    message_id: Option<String>,
) -> Result<(), String> {
    state.dismiss_toast(message_id);
    Ok(())
}

#[tauri::command]
pub fn send_chat_message(
    state: State<'_, Arc<AppState>>,
    channel_id: Option<String>,
    content: String,
    reply_to: Option<String>,
) -> Result<(), String> {
    state.send_chat_message(channel_id, content, reply_to)
}

#[tauri::command]
pub fn end_text_input(
    state: State<'_, Arc<AppState>>,
    cancel: bool,
) -> Result<(), String> {
    state.end_text_input(cancel);
    Ok(())
}

#[tauri::command]
pub fn note_text_input_activity(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.note_text_input_activity();
    Ok(())
}

#[tauri::command]
pub fn set_pinned_chat_channel(
    state: State<'_, Arc<AppState>>,
    channel_id: Option<String>,
) -> Result<SettingsState, String> {
    state.set_pinned_chat_channel(channel_id)
}

#[tauri::command]
pub fn request_reauth(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.request_reauth();
    Ok(())
}
