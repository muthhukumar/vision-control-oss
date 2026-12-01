//! The hub owns every input (connected phones and local cameras), the pairing state and the
//! selected input. Frames from the selected input flow through `on_frame`; everything else is
//! dropped. The UI learns about changes through `vc://state`, `vc://frame` and `vc://stats`; hand
//! tracking adds `vc://hand` (see `tracking`).

use crate::config::{self, PairedPhone, Pairing, Settings};
use crate::control::Control;
use crate::local_cam::{self, Capture, LocalInfo};
use crate::protocol::{now_ms, parse_frame, ToPhone};
use crate::tracking::Tracker;
use base64::Engine;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::UnboundedSender;

/// What the phone streams when it is the selected input.
const STREAM: ToPhone = ToPhone::Stream { width: 640, height: 480, fps: 30, quality: 70 };
const PAIR_ATTEMPTS: u32 = 5;
/// The preview is capped at about 30 fps; tracking sees every frame.
const PREVIEW_INTERVAL_MS: i64 = 30;
/// An input counts as live if a frame arrived this recently.
const LIVE_WINDOW_MS: i64 = 1500;

pub enum Out {
    Msg(ToPhone),
    Close,
}

struct PhoneLink {
    conn: u64,
    name: String,
    tx: UnboundedSender<Out>,
    /// Phone clock minus desktop clock, from ping/pong.
    offset_ms: Option<f64>,
    rtt_ms: Option<f64>,
}

struct PendingPair {
    conn: u64,
    device_id: String,
    name: String,
    code: String,
    attempts: u32,
    tx: UnboundedSender<Out>,
}

#[derive(Default)]
struct Meter {
    frames: u32,
    bytes: u64,
    latency_sum: f64,
    latency_n: u32,
    last_frame_ms: i64,
    last_preview_ms: i64,
}

struct Inner {
    settings: Settings,
    pairing: Pairing,
    phones: HashMap<String, PhoneLink>,
    pending: Option<PendingPair>,
    locals: Vec<LocalInfo>,
    capture: Option<Capture>,
    meter: Meter,
    error: Option<String>,
    was_live: bool,
}

pub struct Hub {
    app: AppHandle,
    dir: PathBuf,
    pub desktop_name: String,
    inner: Mutex<Inner>,
    preview: AtomicBool,
    next_conn: AtomicU64,
    tracker: Arc<Tracker>,
    pub control: Arc<Control>,
}

#[derive(Serialize, Clone)]
struct InputView {
    id: String,
    name: String,
    kind: &'static str,
    /// live | starting | connected | offline | available
    status: &'static str,
}

#[derive(Serialize, Clone)]
struct PairingView {
    code: String,
    device_name: String,
    attempts_left: u32,
}

#[derive(Serialize, Clone)]
pub struct StateView {
    desktop_name: String,
    addresses: Vec<String>,
    port: u16,
    inputs: Vec<InputView>,
    selected: Option<String>,
    pairing: Option<PairingView>,
    error: Option<String>,
}

#[derive(Serialize, Clone)]
struct FrameView {
    jpeg: String,
    mirrored: bool,
}

#[derive(Serialize, Clone)]
struct StatsView {
    fps: u32,
    kbps: u32,
    latency_ms: Option<f64>,
    rtt_ms: Option<f64>,
    /// Frames the hand tracker got through in the last second, and its mean time per frame.
    track_fps: u32,
    infer_ms: Option<f64>,
}

impl Hub {
    pub fn new(app: AppHandle) -> Arc<Self> {
        let dir = config::dir();
        let settings = Settings::load(&dir);
        settings.save(&dir);
        let control = Control::new(app.clone(), &settings);
        let tracker = Tracker::start(app.clone(), control.clone());
        let hub = Arc::new(Hub {
            app,
            tracker,
            control,
            desktop_name: desktop_name(),
            inner: Mutex::new(Inner {
                pairing: Pairing::load(&dir),
                settings,
                phones: HashMap::new(),
                pending: None,
                locals: local_cam::list(),
                capture: None,
                meter: Meter::default(),
                error: None,
                was_live: false,
            }),
            dir,
            preview: AtomicBool::new(true),
            next_conn: AtomicU64::new(1),
        });
        hub.apply_selection();
        let h = hub.clone();
        std::thread::spawn(move || h.stats_loop());
        let h = Arc::downgrade(&hub);
        std::thread::spawn(move || watch_config(h));
        hub
    }

    pub fn gesture_config(&self) -> (config::GestureSettings, Vec<config::Mapping>, Vec<config::Dial>) {
        let g = self.lock();
        (g.settings.gestures.clone(), g.settings.mappings.clone(), g.settings.dials.clone())
    }

    /// Saves gesture settings, mappings and (if given) dials from the app and applies them at once.
    pub fn set_gesture_config(
        &self,
        gestures: config::GestureSettings,
        mappings: Vec<config::Mapping>,
        dials: Option<Vec<config::Dial>>,
    ) {
        let settings = {
            let mut g = self.lock();
            // The hotkey isn't edited in the app; keep the registered one.
            let hotkey = g.settings.gestures.pause_hotkey.clone();
            g.settings.gestures = config::GestureSettings { pause_hotkey: hotkey, ..gestures };
            g.settings.mappings = mappings;
            if let Some(d) = dials {
                g.settings.dials = d;
            }
            g.settings.save(&self.dir);
            g.settings.clone()
        };
        self.apply_gestures(&settings);
    }

    fn apply_gestures(&self, settings: &Settings) {
        self.control.apply(settings);
        crate::hud::set_visible(&self.app, settings.gestures.hud);
        crate::hud::set_dial_visible(&self.app, settings.gestures.dial);
    }

    /// `config.json` changed on disk: take its gestures and mappings if they differ from what's
    /// running. Our own saves come through here too and change nothing.
    fn reload_config(&self) {
        let Some(disk) = Settings::read(&self.dir) else { return };
        let settings = {
            let mut g = self.lock();
            let same = serde_json::to_value(&g.settings.gestures).ok() == serde_json::to_value(&disk.gestures).ok()
                && g.settings.mappings == disk.mappings
                && g.settings.dials == disk.dials;
            if same {
                return;
            }
            // The pause shortcut is registered once at startup.
            let hotkey = g.settings.gestures.pause_hotkey.clone();
            g.settings.gestures = config::GestureSettings { pause_hotkey: hotkey, ..disk.gestures };
            g.settings.mappings = disk.mappings;
            g.settings.dials = disk.dials;
            g.settings.clone()
        };
        eprintln!("mudra: config.json changed, gestures, mappings and dials reloaded");
        self.apply_gestures(&settings);
        let _ = self.app.emit("vc://config", ());
    }

    pub fn settings_pause_hotkey(&self) -> String {
        self.lock().settings.gestures.pause_hotkey.clone()
    }

    pub fn desktop_id(&self) -> String {
        self.lock().settings.desktop_id.clone()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---------- UI commands ----------

    pub fn state(&self) -> StateView {
        let g = self.lock();
        let now = now_ms();
        let sel = g.settings.input.clone();
        let fresh = now - g.meter.last_frame_ms < LIVE_WINDOW_MS;
        let selected_status = |id: &str, idle: &'static str| -> &'static str {
            if sel.as_deref() != Some(id) {
                idle
            } else if fresh {
                "live"
            } else {
                "starting"
            }
        };
        let mut inputs = Vec::new();
        for p in &g.pairing.phones {
            let id = format!("phone:{}", p.device_id);
            let status = match g.phones.get(&p.device_id) {
                Some(_) => selected_status(&id, "connected"),
                None => "offline",
            };
            let name = g.phones.get(&p.device_id).map(|l| l.name.clone()).unwrap_or_else(|| p.name.clone());
            inputs.push(InputView { status, id, name, kind: "phone" });
        }
        for l in &g.locals {
            inputs.push(InputView {
                status: selected_status(&l.id, "available"),
                id: l.id.clone(),
                name: l.name.clone(),
                kind: "local",
            });
        }
        StateView {
            desktop_name: self.desktop_name.clone(),
            addresses: local_ip_address::list_afinet_netifas()
                .map(|v| {
                    v.into_iter()
                        .filter(|(_, ip)| ip.is_ipv4() && !ip.is_loopback())
                        .map(|(_, ip)| ip.to_string())
                        .collect()
                })
                .unwrap_or_default(),
            port: crate::protocol::PORT,
            inputs,
            selected: sel,
            pairing: g.pending.as_ref().map(|p| PairingView {
                code: p.code.clone(),
                device_name: p.name.clone(),
                attempts_left: PAIR_ATTEMPTS - p.attempts,
            }),
            error: g.error.clone(),
        }
    }

    pub fn select(self: &Arc<Self>, id: String) {
        {
            let mut g = self.lock();
            g.settings.input = Some(id);
            g.settings.save(&self.dir);
            g.error = None;
            g.meter = Meter::default();
        }
        self.apply_selection();
        self.emit_state();
    }

    pub fn forget_phone(self: &Arc<Self>, device_id: &str) {
        {
            let mut g = self.lock();
            g.pairing.phones.retain(|p| p.device_id != device_id);
            g.pairing.save(&self.dir);
            if let Some(link) = g.phones.remove(device_id) {
                let _ = link.tx.send(Out::Close);
            }
            if g.settings.input.as_deref() == Some(&format!("phone:{device_id}")) {
                g.settings.input = None;
                g.settings.save(&self.dir);
            }
        }
        self.emit_state();
    }

    pub fn refresh_locals(self: &Arc<Self>) {
        let locals = local_cam::list();
        self.lock().locals = locals;
        self.emit_state();
    }

    pub fn set_preview(&self, on: bool) {
        self.preview.store(on, Ordering::Relaxed);
    }

    pub fn emit_state(&self) {
        let _ = self.app.emit("vc://state", self.state());
    }

    /// Streams from the selected input and pauses every other one.
    fn apply_selection(self: &Arc<Self>) {
        let mut g = self.lock();
        let sel = g.settings.input.clone().unwrap_or_default();
        for (device_id, link) in &g.phones {
            let msg = if sel == format!("phone:{device_id}") { STREAM } else { ToPhone::Pause };
            let _ = link.tx.send(Out::Msg(msg));
        }
        let running = g.capture.as_ref().map(|c| c.id.clone());
        if running.as_deref() != Some(sel.as_str()) {
            if let Some(c) = g.capture.take() {
                c.stop();
            }
            if let Some(info) = g.locals.iter().find(|l| l.id == sel).cloned() {
                g.capture = Some(local_cam::start(info, self.clone()));
            }
        }
    }

    // ---------- frames ----------

    /// Called for every frame from any input; only the selected one gets through.
    pub fn on_frame(&self, source: &str, jpeg: &[u8], mirrored: bool, latency_ms: Option<f64>) {
        let now = now_ms();
        let preview = {
            let mut g = self.lock();
            if g.settings.input.as_deref() != Some(source) {
                return;
            }
            let m = &mut g.meter;
            m.frames += 1;
            m.bytes += jpeg.len() as u64;
            m.last_frame_ms = now;
            if let Some(l) = latency_ms {
                m.latency_sum += l;
                m.latency_n += 1;
            }
            let due = self.preview.load(Ordering::Relaxed) && now - m.last_preview_ms >= PREVIEW_INTERVAL_MS;
            if due {
                m.last_preview_ms = now;
            }
            due
        };
        self.tracker.push(source, jpeg, mirrored);
        if preview {
            let jpeg = base64::engine::general_purpose::STANDARD.encode(jpeg);
            let _ = self.app.emit("vc://frame", FrameView { jpeg, mirrored });
        }
    }

    pub fn camera_error(&self, source: &str, message: String) {
        {
            let mut g = self.lock();
            if g.settings.input.as_deref() != Some(source) {
                return;
            }
            g.error = Some(message);
            g.capture = None;
        }
        self.emit_state();
    }

    fn stats_loop(&self) {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let (stats, changed) = {
                let mut g = self.lock();
                let rtt_ms = g
                    .settings
                    .input
                    .as_deref()
                    .and_then(|s| s.strip_prefix("phone:"))
                    .and_then(|id| g.phones.get(id))
                    .and_then(|l| l.rtt_ms);
                let (track_fps, infer_ms) = self.tracker.take_stats();
                let m = &mut g.meter;
                let stats = StatsView {
                    track_fps,
                    infer_ms,
                    fps: m.frames,
                    kbps: (m.bytes * 8 / 1000) as u32,
                    latency_ms: (m.latency_n > 0).then(|| (m.latency_sum / m.latency_n as f64).max(0.0)),
                    rtt_ms,
                };
                let live = now_ms() - m.last_frame_ms < LIVE_WINDOW_MS;
                *m = Meter { last_frame_ms: m.last_frame_ms, last_preview_ms: m.last_preview_ms, ..Meter::default() };
                let changed = live != g.was_live;
                g.was_live = live;
                (stats, changed)
            };
            let _ = self.app.emit("vc://stats", stats);
            if changed {
                self.emit_state();
            }
        }
    }

    // ---------- phone connections ----------

    pub fn new_conn(&self) -> u64 {
        self.next_conn.fetch_add(1, Ordering::Relaxed)
    }

    pub fn hello(self: &Arc<Self>, conn: u64, device_id: String, name: String, token: Option<String>, tx: UnboundedSender<Out>) {
        let paired = token.as_deref().is_some_and(|t| self.lock().pairing.token_ok(&device_id, t));
        if paired {
            let _ = tx.send(Out::Msg(ToPhone::Welcome { desktop_id: self.desktop_id(), desktop_name: self.desktop_name.clone() }));
            self.register(conn, device_id, name, tx);
        } else {
            let _ = tx.send(Out::Msg(ToPhone::NeedPair { desktop_name: self.desktop_name.clone() }));
            let mut g = self.lock();
            if let Some(old) = g.pending.take() {
                let _ = old.tx.send(Out::Close);
            }
            let code = pair_code();
            // Dev builds log the code, so pairing can be tested without looking at the window.
            #[cfg(debug_assertions)]
            eprintln!("mudra: pairing code for {name}: {code}");
            g.pending = Some(PendingPair { conn, device_id, name, code, attempts: 0, tx });
        }
        self.emit_state();
    }

    pub fn pair(self: &Arc<Self>, conn: u64, code: &str) {
        let mut g = self.lock();
        let Some(p) = g.pending.as_mut().filter(|p| p.conn == conn) else { return };
        if p.code == code.trim() {
            let p = g.pending.take().unwrap();
            let token = config::random_hex(24);
            g.pairing.phones.retain(|x| x.device_id != p.device_id);
            g.pairing.phones.push(PairedPhone {
                device_id: p.device_id.clone(),
                name: p.name.clone(),
                token: token.clone(),
                paired_at: now_ms(),
            });
            g.pairing.save(&self.dir);
            let desktop_id = g.settings.desktop_id.clone();
            drop(g);
            let _ = p.tx.send(Out::Msg(ToPhone::Paired { token, desktop_id, desktop_name: self.desktop_name.clone() }));
            self.register(conn, p.device_id, p.name, p.tx);
        } else {
            p.attempts += 1;
            if p.attempts >= PAIR_ATTEMPTS {
                p.attempts = 0;
                p.code = pair_code();
            }
            let _ = p.tx.send(Out::Msg(ToPhone::PairFailed { attempts_left: PAIR_ATTEMPTS - p.attempts }));
            drop(g);
        }
        self.emit_state();
    }

    fn register(self: &Arc<Self>, conn: u64, device_id: String, name: String, tx: UnboundedSender<Out>) {
        {
            let mut g = self.lock();
            if let Some(old) = g.phones.remove(&device_id) {
                let _ = old.tx.send(Out::Close);
            }
            g.phones.insert(device_id.clone(), PhoneLink { conn, name, tx, offset_ms: None, rtt_ms: None });
            // First phone ever and nothing selected: use it, so first run needs no extra click.
            if g.settings.input.is_none() {
                g.settings.input = Some(format!("phone:{device_id}"));
                g.settings.save(&self.dir);
            }
        }
        self.apply_selection();
        self.emit_state();
    }

    pub fn pong(&self, device_id: &str, t: i64, tp: i64) {
        let now = now_ms();
        let mut g = self.lock();
        if let Some(l) = g.phones.get_mut(device_id) {
            let rtt = (now - t) as f64;
            let offset = tp as f64 - (t + now) as f64 / 2.0;
            // Light smoothing; a single slow round trip shouldn't move the readout much.
            l.rtt_ms = Some(l.rtt_ms.map_or(rtt, |r| r * 0.7 + rtt * 0.3));
            l.offset_ms = Some(l.offset_ms.map_or(offset, |o| o * 0.7 + offset * 0.3));
        }
    }

    pub fn phone_frame(&self, device_id: &str, data: &[u8]) {
        let Some((h, jpeg)) = parse_frame(data) else { return };
        let offset = self.lock().phones.get(device_id).and_then(|l| l.offset_ms);
        let latency = offset.map(|o| now_ms() as f64 - (h.captured_ms as f64 - o));
        self.on_frame(&format!("phone:{device_id}"), jpeg, h.mirrored, latency);
    }

    pub fn disconnected(&self, conn: u64, device_id: Option<&str>) {
        {
            let mut g = self.lock();
            if g.pending.as_ref().is_some_and(|p| p.conn == conn) {
                g.pending = None;
            }
            if let Some(id) = device_id {
                if g.phones.get(id).is_some_and(|l| l.conn == conn) {
                    g.phones.remove(id);
                }
            }
        }
        self.emit_state();
    }
}

/// Checks `config.json` once a second, so edits made by hand apply without a restart.
fn watch_config(hub: std::sync::Weak<Hub>) {
    let modified = |dir: &std::path::Path| std::fs::metadata(dir.join("config.json")).and_then(|m| m.modified()).ok();
    let mut seen = hub.upgrade().and_then(|h| modified(&h.dir));
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let Some(hub) = hub.upgrade() else { return };
        let now = modified(&hub.dir);
        if now != seen {
            seen = now;
            hub.reload_config();
        }
    }
}

fn pair_code() -> String {
    use rand::Rng;
    format!("{:06}", rand::thread_rng().gen_range(0..1_000_000))
}

fn desktop_name() -> String {
    let h = gethostname::gethostname().to_string_lossy().to_string();
    let h = h.trim_end_matches(".local").to_string();
    if h.is_empty() { "Desktop".into() } else { h }
}
