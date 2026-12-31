use tauri::{AppHandle, Manager, PhysicalPosition};

pub const OVERLAY_MARGIN_PX: f64 = 16.0;

#[derive(Debug, Clone, Copy)]
pub enum OverlayAnchor {
    TopRight,
}

pub const OVERLAY_ANCHOR: OverlayAnchor = OverlayAnchor::TopRight;

/// Applies the non-activating, click-through overlay window behavior and
/// anchors the window to the configured corner of the primary monitor.
pub fn configure_overlay_window(app: &AppHandle) -> tauri::Result<()> {
    let window = app
        .get_webview_window("main")
        .ok_or(tauri::Error::WindowNotFound)?;

    window.set_ignore_cursor_events(true)?;
    window.set_always_on_top(true)?;

    if let Some(monitor) = window.primary_monitor()? {
        let scale_factor = monitor.scale_factor();
        let monitor_position = *monitor.position();
        let monitor_size = *monitor.size();
        let window_size = window.outer_size()?;
        let margin = (OVERLAY_MARGIN_PX * scale_factor).round() as i32;

        let (x, y) = match OVERLAY_ANCHOR {
            OverlayAnchor::TopRight => (
                monitor_position.x + monitor_size.width as i32 - window_size.width as i32 - margin,
                monitor_position.y + margin,
            ),
        };

        window.set_position(PhysicalPosition::new(x, y))?;
    }

    Ok(())
}
