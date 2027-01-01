use tauri::{AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition};

use crate::config::OverlayPosition;

pub const HUD_WIDTH_PX: f64 = 248.0;
pub const HUD_COMPACT_HEIGHT_PX: f64 = 196.0;
pub const HUD_EXPANDED_HEIGHT_PX: f64 = 420.0;
pub const MOVE_STEP_PX: i32 = 32;
pub const OVERLAY_MARGIN_PX: f64 = 16.0;
pub const EDGE_MARGIN_PX: f64 = 8.0;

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
    window.set_size(LogicalSize::new(HUD_WIDTH_PX, HUD_COMPACT_HEIGHT_PX))?;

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

/// Resizes the overlay between the compact and expanded drawer heights.
///
/// `anchor` is the persisted physical top-left compact anchor. Expanding clamps
/// the anchor inside the expanded box without persisting it; collapsing clamps
/// the persisted anchor inside the compact box. Never calls `set_focus`.
pub fn set_overlay_expanded(
    app: &AppHandle,
    expanded: bool,
    anchor: Option<OverlayPosition>,
) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;

    let scale = window.scale_factor()?;
    let width_px = (HUD_WIDTH_PX * scale).round() as i32;
    let height_logical = if expanded {
        HUD_EXPANDED_HEIGHT_PX
    } else {
        HUD_COMPACT_HEIGHT_PX
    };
    let height_px = (height_logical * scale).round() as i32;
    let anchor_position = match anchor {
        Some(position) => PhysicalPosition::new(position.x, position.y),
        None => window.outer_position()?,
    };

    let monitors = window.available_monitors()?;
    let monitor = monitor_containing_point(&monitors, anchor_position.x, anchor_position.y)
        .or(window.current_monitor()?)
        .or(window.primary_monitor()?);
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

    window.set_size(LogicalSize::new(HUD_WIDTH_PX, height_logical))?;
    window.set_position(target)?;
    window.set_always_on_top(true)?;
    window.set_ignore_cursor_events(true)?;

    Ok(())
}

pub fn set_overlay_visible(app: &AppHandle, visible: bool) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;

    if visible {
        window.set_always_on_top(true)?;
        window.set_ignore_cursor_events(true)?;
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
    window.set_ignore_cursor_events(true)?;

    Ok(OverlayPosition {
        x: target_x,
        y: target_y,
    })
}
