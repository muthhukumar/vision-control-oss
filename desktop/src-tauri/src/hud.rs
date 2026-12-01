//! The HUD: a small window in the top-right corner of the screen that shows whether control is on
//! and flashes each gesture that fires. It never takes focus and clicks pass through it; the page
//! (`Hud.svelte`) listens to the same events as the main window.
//!
//! The dial (`Dial.svelte`) gets a window of its own the same way, in the middle of the main
//! screen. Both stay shown and draw nothing while idle, so they appear without a window's delay.

use tauri::{AppHandle, LogicalPosition, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "hud";
const WIDTH: f64 = 300.0;
const HEIGHT: f64 = 80.0;
const MARGIN: f64 = 10.0;

pub const DIAL_LABEL: &str = "dial";
const DIAL_SIZE: f64 = 460.0;

pub fn create(app: &AppHandle, show: bool, dial: bool) -> tauri::Result<()> {
    let w = overlay(app, LABEL, "Mudra HUD", WIDTH, HEIGHT)?;
    if show {
        place_and_show(&w);
    }
    let d = overlay(app, DIAL_LABEL, "Mudra Dial", DIAL_SIZE, DIAL_SIZE)?;
    if dial {
        centre_and_show(&d);
    }
    Ok(())
}

/// A transparent, click-through window that never takes focus.
fn overlay(app: &AppHandle, label: &str, title: &str, width: f64, height: f64) -> tauri::Result<WebviewWindow> {
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(width, height)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    let _ = w.set_ignore_cursor_events(true);
    Ok(w)
}

pub fn set_dial_visible(app: &AppHandle, on: bool) {
    let Some(w) = app.get_webview_window(DIAL_LABEL) else { return };
    if on {
        centre_and_show(&w);
    } else {
        let _ = w.hide();
    }
}

/// The middle of the main screen's usable area.
fn centre_and_show(w: &WebviewWindow) {
    if let Ok(Some(m)) = w.primary_monitor() {
        let s = m.scale_factor();
        let area = m.work_area();
        let x = (area.position.x as f64 + area.size.width as f64 / 2.0) / s - DIAL_SIZE / 2.0;
        let y = (area.position.y as f64 + area.size.height as f64 / 2.0) / s - DIAL_SIZE / 2.0;
        let _ = w.set_position(LogicalPosition::new(x, y));
    }
    let _ = w.show();
}

pub fn set_visible(app: &AppHandle, on: bool) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    if on {
        place_and_show(&w);
    } else {
        let _ = w.hide();
    }
}

/// Top-right of the main screen's usable area (below the menu bar), placed again each time it's
/// shown in case the screens changed.
fn place_and_show(w: &WebviewWindow) {
    if let Ok(Some(m)) = w.primary_monitor() {
        let s = m.scale_factor();
        let area = m.work_area();
        let x = (area.position.x as f64 + area.size.width as f64) / s - WIDTH - MARGIN;
        let y = area.position.y as f64 / s + MARGIN;
        let _ = w.set_position(LogicalPosition::new(x, y));
    }
    let _ = w.show();
}
