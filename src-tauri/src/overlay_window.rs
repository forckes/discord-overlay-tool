use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition};

use crate::config::OverlayPosition;
use crate::contract::PinnedChatHeightPreset;

pub const HUD_WIDTH_PX: f64 = 240.0;
pub const HUD_COMPACT_HEIGHT_PX: f64 = 196.0;
pub const MOVE_STEP_PX: i32 = 32;
pub const OVERLAY_MARGIN_PX: f64 = 16.0;
pub const EDGE_MARGIN_PX: f64 = 8.0;

pub const OVERLAY_WIDTH_LOGICAL: f64 = 240.0;
pub const OVERLAY_BASE_H: f64 = 196.0;
pub const OVERLAY_BASE_EXPANDED_H: f64 = 420.0;
pub const VOICE_PARTICIPANTS_H: f64 = 28.0;
pub const TOAST_COLLAPSED_H: f64 = 44.0;
pub const TOAST_EXPANDED_H: f64 = 208.0;

static INTERACTIVE_INPUT: AtomicBool = AtomicBool::new(false);

/// height = base + toast? + mini_chat? + voice_strip?, clamped to the monitor
/// work area by `set_overlay_height`. The mini-chat contribution is chosen by
/// `preset` (`compact` 112 px, `standard` 168 px, `tall` 216 px).
pub fn desired_overlay_height(
    base_expanded: bool,
    toast: Option<bool>,
    mini_chat: bool,
    voice_strip: bool,
    preset: PinnedChatHeightPreset,
) -> f64 {
    let base = if base_expanded {
        OVERLAY_BASE_EXPANDED_H
    } else {
        OVERLAY_BASE_H
    };
    let toast_height = match toast {
        Some(true) => TOAST_EXPANDED_H,
        Some(false) => TOAST_COLLAPSED_H,
        None => 0.0,
    };
    let mini_chat_height = if mini_chat {
        preset.height_px()
    } else {
        0.0
    };
    let voice_strip_height = if voice_strip { VOICE_PARTICIPANTS_H } else { 0.0 };
    base + toast_height + mini_chat_height + voice_strip_height
}

fn apply_click_through(window: &tauri::WebviewWindow) {
    if !INTERACTIVE_INPUT.load(Ordering::SeqCst) {
        let _ = window.set_ignore_cursor_events(true);
    }
}

#[cfg(target_os = "windows")]
mod win_focus {
    use std::ptr;
    use std::sync::Mutex;

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;

    static PREVIOUS_FOREGROUND: Mutex<isize> = Mutex::new(0);

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn GetWindowLongPtrW(hwnd: isize, n_index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, n_index: i32, value: isize) -> isize;
        fn IsWindow(hwnd: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, process_id: *mut u32) -> u32;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    pub fn clear_noactivate(hwnd: isize) {
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !WS_EX_NOACTIVATE);
        }
    }

    pub fn restore_noactivate(hwnd: isize) {
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE);
        }
    }

    pub fn capture_foreground() -> isize {
        let current = unsafe { GetForegroundWindow() };
        if let Ok(mut slot) = PREVIOUS_FOREGROUND.lock() {
            *slot = current;
        }
        current
    }

    pub fn restore_foreground(hwnd: isize) -> bool {
        let previous = PREVIOUS_FOREGROUND
            .lock()
            .map(|slot| *slot)
            .unwrap_or(0);
        if previous == 0 || previous == hwnd {
            return false;
        }
        let valid = unsafe { IsWindow(previous) } != 0;
        if valid {
            unsafe {
                SetForegroundWindow(previous);
            }
        }
        valid
    }

    pub fn try_activate(hwnd: isize) -> bool {
        let mut ok = unsafe { SetForegroundWindow(hwnd) };
        if ok == 0 {
            let foreground = unsafe { GetForegroundWindow() };
            if foreground != 0 {
                let current_thread = unsafe { GetCurrentThreadId() };
                let foreground_thread =
                    unsafe { GetWindowThreadProcessId(foreground, ptr::null_mut()) };
                if foreground_thread != 0 && foreground_thread != current_thread {
                    unsafe {
                        AttachThreadInput(current_thread, foreground_thread, 1);
                        ok = SetForegroundWindow(hwnd);
                        AttachThreadInput(current_thread, foreground_thread, 0);
                    }
                }
            }
        }
        if ok == 0 {
            let _ = unsafe { SetForegroundWindow(hwnd) };
        }
        unsafe { GetForegroundWindow() == hwnd }
    }
}

#[cfg(target_os = "windows")]
fn hwnd_isize(window: &tauri::WebviewWindow) -> tauri::Result<isize> {
    Ok(window.hwnd()?.0 as isize)
}

fn clamp_to_monitor(
    x: i32,
    y: i32,
    monitor: &Monitor,
    window_width: i32,
    window_height: i32,
    scale_factor: f64,
) -> (i32, i32) {
    let monitor_position = *monitor.position();
    let monitor_size = *monitor.size();
    let margin = (EDGE_MARGIN_PX * scale_factor).round() as i32;

    let min_x = monitor_position.x + margin;
    let max_x = monitor_position.x + monitor_size.width as i32 - window_width - margin;
    let max_x = max_x.max(min_x);

    let min_y = monitor_position.y + margin;
    let max_y = monitor_position.y + monitor_size.height as i32 - window_height - margin;
    let max_y = max_y.max(min_y);

    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

fn monitor_containing_point(monitors: &[Monitor], x: i32, y: i32) -> Option<Monitor> {
    monitors
        .iter()
        .find(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            x >= position.x
                && y >= position.y
                && x < position.x + size.width as i32
                && y < position.y + size.height as i32
        })
        .cloned()
}

/// Applies the non-activating, click-through overlay window behavior and
/// restores (or anchors) the persisted window position in compact size.
///
/// Monitor bounds are full monitor bounds, not the taskbar work area; this is
/// the accepted Phase 2 clamping behavior.
pub fn configure_overlay_window(app: &AppHandle) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;

    window.set_ignore_cursor_events(true)?;
    window.set_always_on_top(true)?;
    window.set_size(LogicalSize::new(
        OVERLAY_WIDTH_LOGICAL,
        OVERLAY_BASE_H,
    ))?;

    let scale = window.scale_factor()?;
    let window_width = (HUD_WIDTH_PX * scale).round() as i32;
    let window_height = (HUD_COMPACT_HEIGHT_PX * scale).round() as i32;
    let config = crate::config::load_config(app);

    if let Some(saved) = config.overlay_position {
        let monitors = window.available_monitors()?;
        let monitor = monitor_containing_point(&monitors, saved.x, saved.y)
            .or(window.current_monitor()?)
            .or(window.primary_monitor()?);

        if let Some(monitor) = monitor {
            let (x, y) = clamp_to_monitor(
                saved.x,
                saved.y,
                &monitor,
                window_width,
                window_height,
                scale,
            );
            window.set_position(PhysicalPosition::new(x, y))?;
        }
        return Ok(());
    }

    if let Some(monitor) = window.primary_monitor()? {
        let monitor_position = *monitor.position();
        let monitor_size = *monitor.size();
        let margin = (OVERLAY_MARGIN_PX * scale).round() as i32;

        // Default anchor: top-right of the primary monitor.
        let x = monitor_position.x + monitor_size.width as i32 - window_width - margin;
        let y = monitor_position.y + margin;

        window.set_position(PhysicalPosition::new(x, y))?;
    }

    Ok(())
}

/// Applies a logical height to the overlay, clamped to the current monitor and
/// anchored at the persisted top-left position. Never calls `set_focus`.
pub fn set_overlay_height(
    app: &AppHandle,
    height_logical: f64,
    anchor: Option<OverlayPosition>,
) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;

    let scale = window.scale_factor()?;
    let width_px = (OVERLAY_WIDTH_LOGICAL * scale).round() as i32;
    let anchor_position = match anchor {
        Some(position) => PhysicalPosition::new(position.x, position.y),
        None => window.outer_position()?,
    };

    let monitors = window.available_monitors()?;
    let monitor = monitor_containing_point(&monitors, anchor_position.x, anchor_position.y)
        .or(window.current_monitor()?)
        .or(window.primary_monitor()?);

    let mut clamped_height = height_logical;
    if let Some(monitor) = &monitor {
        let monitor_height_logical = monitor.size().height as f64 / scale;
        let max_height = (monitor_height_logical - EDGE_MARGIN_PX * 2.0).max(100.0);
        clamped_height = clamped_height.min(max_height);
    }
    let height_px = (clamped_height * scale).round() as i32;

    let target = match monitor {
        Some(monitor) => {
            let (x, y) = clamp_to_monitor(
                anchor_position.x,
                anchor_position.y,
                &monitor,
                width_px,
                height_px,
                scale,
            );
            PhysicalPosition::new(x, y)
        }
        None => anchor_position,
    };

    window.set_size(LogicalSize::new(OVERLAY_WIDTH_LOGICAL, clamped_height))?;
    window.set_position(target)?;
    window.set_always_on_top(true)?;
    apply_click_through(&window);

    Ok(())
}

/// Resizes the overlay between the compact and expanded drawer heights.
/// Temporarily makes the overlay interactive for Text Input Mode.
///
/// `true`: disables click-through, clears `WS_EX_NOACTIVATE` (Windows), makes
/// the window focusable, and attempts to grant OS focus. Returns whether the
/// overlay actually holds the foreground focus.
/// `false`: restores click-through, `focusable(false)`, `WS_EX_NOACTIVATE`, and
/// best-effort returns foreground focus to the previously focused window.
pub fn set_overlay_interactive_input(app: &AppHandle, interactive: bool) -> tauri::Result<bool> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;

    if interactive {
        INTERACTIVE_INPUT.store(true, Ordering::SeqCst);
        window.set_ignore_cursor_events(false)?;
        window.set_focusable(true)?;

        #[cfg(target_os = "windows")]
        {
            let hwnd = hwnd_isize(&window)?;
            let _ = win_focus::capture_foreground();
            win_focus::clear_noactivate(hwnd);
            let focused = win_focus::try_activate(hwnd);
            let _ = window.set_focus();
            Ok(focused)
        }

        #[cfg(not(target_os = "windows"))]
        {
            window.set_focus()?;
            Ok(true)
        }
    } else {
        INTERACTIVE_INPUT.store(false, Ordering::SeqCst);
        window.set_ignore_cursor_events(true)?;
        window.set_focusable(false)?;

        #[cfg(target_os = "windows")]
        {
            if let Ok(hwnd) = hwnd_isize(&window) {
                win_focus::restore_noactivate(hwnd);
                let _ = win_focus::restore_foreground(hwnd);
            }
        }

        Ok(false)
    }
}

pub fn set_overlay_visible(app: &AppHandle, visible: bool) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;

    if visible {
        window.set_always_on_top(true)?;
        apply_click_through(&window);
        window.show()?;
    } else {
        window.hide()?;
    }

    Ok(())
}

/// Moves the overlay by logical pixels, clamped to the current monitor and
/// window size. Returns the new physical top-left position for persistence.
pub fn move_overlay(
    app: &AppHandle,
    dx_logical: i32,
    dy_logical: i32,
) -> tauri::Result<OverlayPosition> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;

    let position = window.outer_position()?;
    let scale = window.scale_factor()?;
    let dx = (dx_logical as f64 * scale).round() as i32;
    let dy = (dy_logical as f64 * scale).round() as i32;

    let mut target_x = position.x + dx;
    let mut target_y = position.y + dy;

    let monitor = match window.current_monitor()? {
        Some(monitor) => Some(monitor),
        None => window.primary_monitor()?,
    };

    if let Some(monitor) = monitor {
        let window_size = window.outer_size()?;
        let clamped = clamp_to_monitor(
            target_x,
            target_y,
            &monitor,
            window_size.width as i32,
            window_size.height as i32,
            scale,
        );
        target_x = clamped.0;
        target_y = clamped.1;
    }

    window.set_position(PhysicalPosition::new(target_x, target_y))?;
    window.set_always_on_top(true)?;
    apply_click_through(&window);

    Ok(OverlayPosition {
        x: target_x,
        y: target_y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{
        MINI_CHAT_COMPACT_H, MINI_CHAT_STANDARD_H, MINI_CHAT_TALL_H, VOICE_AVATAR_VISIBLE_SLOTS,
    };

    #[test]
    fn desired_overlay_height_sums_voice_strip_toast_mini_chat() {
        let standard = PinnedChatHeightPreset::Standard;
        assert_eq!(
            desired_overlay_height(false, None, false, false, standard),
            OVERLAY_BASE_H
        );
        assert_eq!(
            desired_overlay_height(false, None, false, true, standard),
            OVERLAY_BASE_H + VOICE_PARTICIPANTS_H
        );
        assert_eq!(
            desired_overlay_height(false, Some(false), false, true, standard),
            OVERLAY_BASE_H + TOAST_COLLAPSED_H + VOICE_PARTICIPANTS_H
        );
        assert_eq!(
            desired_overlay_height(true, Some(true), true, true, standard),
            OVERLAY_BASE_EXPANDED_H
                + TOAST_EXPANDED_H
                + MINI_CHAT_STANDARD_H
                + VOICE_PARTICIPANTS_H
        );
        assert_eq!(HUD_WIDTH_PX, 240.0);
        assert_eq!(OVERLAY_WIDTH_LOGICAL, 240.0);
        assert_eq!(VOICE_AVATAR_VISIBLE_SLOTS, 6);
    }

    #[test]
    fn desired_overlay_height_uses_three_pinned_chat_presets() {
        // Default `standard` is 1.5x the old 112 px budget.
        assert_eq!(MINI_CHAT_STANDARD_H, 168.0);
        assert_eq!(PinnedChatHeightPreset::default(), PinnedChatHeightPreset::Standard);
        assert_eq!(
            PinnedChatHeightPreset::default().height_px(),
            MINI_CHAT_STANDARD_H
        );
        assert_eq!(
            desired_overlay_height(false, None, true, false, PinnedChatHeightPreset::Standard),
            OVERLAY_BASE_H + 168.0
        );
        assert_eq!(
            desired_overlay_height(false, None, true, false, PinnedChatHeightPreset::Compact),
            OVERLAY_BASE_H + MINI_CHAT_COMPACT_H
        );
        assert_eq!(MINI_CHAT_COMPACT_H, 112.0);
        assert_eq!(
            desired_overlay_height(false, None, true, false, PinnedChatHeightPreset::Tall),
            OVERLAY_BASE_H + MINI_CHAT_TALL_H
        );
        assert_eq!(MINI_CHAT_TALL_H, 216.0);
        // Tall is the documented cap: 216 px, never larger.
        assert!(PinnedChatHeightPreset::Tall.height_px() <= 216.0);
    }
}
