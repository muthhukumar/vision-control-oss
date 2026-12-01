mod actions;
mod config;
mod control;
mod dial;
mod engine;
mod gestures;
mod hub;
mod hud;
mod local_cam;
mod mdns;
mod motion;
mod phone;
mod protocol;
mod tracking;
mod tray;

use control::{ControlView, MappingView};
use hub::{Hub, StateView};
use std::sync::Arc;
use tauri::{Manager, RunEvent, State, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

struct AppState {
    hub: Arc<Hub>,
    _mdns: Option<mdns_sd::ServiceDaemon>,
}

type St<'a> = State<'a, AppState>;

#[tauri::command]
fn get_state(s: St) -> StateView {
    s.hub.state()
}

#[tauri::command]
fn select_input(s: St, id: String) {
    s.hub.select(id);
}

#[tauri::command]
fn forget_phone(s: St, device_id: String) {
    s.hub.forget_phone(&device_id);
}

#[tauri::command]
async fn refresh_inputs(s: St<'_>) -> Result<(), ()> {
    let hub = s.hub.clone();
    tauri::async_runtime::spawn_blocking(move || hub.refresh_locals()).await.map_err(|_| ())
}

#[tauri::command]
fn set_preview(s: St, on: bool) {
    s.hub.set_preview(on);
}

#[tauri::command]
fn get_control(s: St) -> ControlView {
    s.hub.control.view()
}

#[tauri::command]
fn get_dial(s: St) -> control::DialView {
    s.hub.control.dial_view()
}

#[tauri::command]
fn get_mappings(s: St) -> Vec<MappingView> {
    s.hub.control.mappings()
}

#[derive(serde::Serialize)]
struct GestureConfig {
    gestures: config::GestureSettings,
    mappings: Vec<config::Mapping>,
    dials: Vec<config::Dial>,
    /// What "Reset" goes back to.
    defaults: config::GestureSettings,
    default_mappings: Vec<config::Mapping>,
    default_dials: Vec<config::Dial>,
}

#[tauri::command]
fn get_gesture_config(s: St) -> GestureConfig {
    let (gestures, mappings, dials) = s.hub.gesture_config();
    GestureConfig {
        gestures,
        mappings,
        dials,
        defaults: config::GestureSettings::default(),
        default_mappings: config::starter_mappings(),
        default_dials: config::starter_dials(),
    }
}

#[tauri::command]
fn set_gesture_config(
    s: St,
    gestures: config::GestureSettings,
    mappings: Vec<config::Mapping>,
    dials: Option<Vec<config::Dial>>,
) {
    s.hub.set_gesture_config(gestures, mappings, dials);
}

#[tauri::command]
fn set_paused(s: St, paused: bool) {
    s.hub.control.set_paused(paused);
}

/// Runs an action now, from the mapping editor.
#[tauri::command]
async fn try_action(s: St<'_>, action: config::Action) -> Result<(), String> {
    let control = s.hub.control.clone();
    tauri::async_runtime::spawn_blocking(move || control.try_action(&action)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn request_input_access(app: tauri::AppHandle) {
    actions::request_input_access(&app);
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            let hub = Hub::new(app.handle().clone());
            tauri::async_runtime::spawn(phone::serve(hub.clone()));
            let mdns = mdns::advertise(&hub.desktop_id(), &hub.desktop_name);
            register_pause_hotkey(app.handle(), &hub);
            tray::create(app.handle(), hub.control.clone())?;
            let g = hub.gesture_config().0;
            if let Err(e) = hud::create(app.handle(), g.hud, g.dial) {
                eprintln!("mudra: no HUD: {e}");
            }
            app.manage(AppState { hub, _mdns: mdns });
            Ok(())
        })
        // Closing the window keeps Mudra running in the menu bar; Quit is in the tray menu.
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            select_input,
            forget_phone,
            refresh_inputs,
            set_preview,
            get_control,
            get_mappings,
            get_dial,
            set_paused,
            request_input_access,
            get_gesture_config,
            set_gesture_config,
            try_action
        ])
        .build(tauri::generate_context!())
        .expect("error while building Mudra")
        .run(|app, e| {
            // Clicking the Dock icon brings the hidden window back.
            #[cfg(target_os = "macos")]
            if let RunEvent::Reopen { .. } = e {
                tray::show_window(app);
            }
            let _ = (app, e);
        });
}

/// Registers the global pause shortcut from the config; if another app holds it, Mudra runs
/// without one and the UI says so.
fn register_pause_hotkey(app: &tauri::AppHandle, hub: &Arc<Hub>) {
    let keys = hub.settings_pause_hotkey();
    let control = hub.control.clone();
    let res = app.global_shortcut().on_shortcut(keys.as_str(), move |_, _, e| {
        if e.state == ShortcutState::Pressed {
            control.toggle_pause();
        }
    });
    match res {
        Ok(()) => hub.control.set_hotkey(Some(actions::label(&config::Action::Keys { keys }))),
        Err(e) => eprintln!("mudra: pause shortcut {keys} not available: {e}"),
    }
}
