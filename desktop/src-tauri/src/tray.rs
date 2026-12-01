//! The menu bar / tray icon. The icon is drawn here rather than shipped as files: a ring while on
//! standby, a filled dot while control is on, the ring with pause bars while paused. On macOS it's
//! a template image, so it follows the menu bar's light or dark look.

use crate::control::{Control, ControlView};
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

const ID: &str = "main";
const SIZE: u32 = 44;

struct Items {
    status: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
}

#[derive(Clone, Copy)]
enum Look {
    Standby,
    Engaged,
    Paused,
}

pub fn create(app: &AppHandle, control: Arc<Control>) -> tauri::Result<()> {
    let view = control.view();
    let status = MenuItem::with_id(app, "status", status_text(&view), false, None::<&str>)?;
    let pause = CheckMenuItem::with_id(app, "pause", pause_text(&view), true, view.paused, None::<&str>)?;
    let show = MenuItem::with_id(app, "show", "Show Mudra", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Mudra", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&status, &sep, &pause, &show, &sep2, &quit])?;
    TrayIconBuilder::with_id(ID)
        .icon(icon(look(&view)))
        .icon_as_template(true)
        .tooltip(status_text(&view))
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(move |app, e| match e.id().as_ref() {
            "pause" => control.toggle_pause(),
            "show" => show_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    app.manage(Items { status, pause });
    Ok(())
}

pub fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn update(app: &AppHandle, view: &ControlView) {
    if let Some(tray) = app.tray_by_id(ID) {
        let _ = tray.set_icon(Some(icon(look(view))));
        let _ = tray.set_icon_as_template(true);
        let _ = tray.set_tooltip(Some(status_text(view)));
    }
    if let Some(items) = app.try_state::<Items>() {
        let _ = items.status.set_text(status_text(view));
        let _ = items.pause.set_text(pause_text(view));
        let _ = items.pause.set_checked(view.paused);
    }
}

fn look(v: &ControlView) -> Look {
    if v.paused {
        Look::Paused
    } else if v.engaged {
        Look::Engaged
    } else {
        Look::Standby
    }
}

fn status_text(v: &ControlView) -> String {
    match look(v) {
        Look::Paused => "Mudra: paused".into(),
        Look::Engaged => "Mudra: active".into(),
        Look::Standby => "Mudra: standby (hold an open palm to start)".into(),
    }
}

fn pause_text(v: &ControlView) -> String {
    match &v.hotkey {
        Some(k) => format!("Pause gestures  {k}"),
        None => "Pause gestures".into(),
    }
}

/// Anti-aliased by coverage: each pixel's alpha is how much of it the shape covers.
fn icon(look: Look) -> Image<'static> {
    let s = SIZE as f32;
    let (c, outer, inner) = (s / 2.0, s * 0.40, s * 0.40 - s * 0.11);
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = ((px - c).powi(2) + (py - c).powi(2)).sqrt();
            let ring = (outer - d + 0.5).clamp(0.0, 1.0) * (d - inner + 0.5).clamp(0.0, 1.0);
            let fill = match look {
                Look::Standby => 0.0,
                Look::Engaged => (s * 0.2 - d + 0.5).clamp(0.0, 1.0),
                Look::Paused => {
                    // Two bars, each a rectangle with soft edges.
                    let bar = |x0: f32| {
                        let (w, h) = (s * 0.09, s * 0.30);
                        ((px - x0).min(x0 + w - px) + 0.5).clamp(0.0, 1.0) * ((h / 2.0 - (py - c).abs()) + 0.5).clamp(0.0, 1.0)
                    };
                    bar(c - s * 0.13).max(bar(c + s * 0.04))
                }
            };
            let a = ring.max(fill);
            let i = ((y * SIZE + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[0, 0, 0, (a * 255.0) as u8]);
        }
    }
    Image::new_owned(rgba, SIZE, SIZE)
}
