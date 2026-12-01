//! Glue between tracking and actions: feeds each frame's pose to the engine, runs what it fires
//! and keeps the UI (`vc://control`, `vc://fired`) and the tray in step. Called from the tracking
//! thread, the pause hotkey, the tray menu and UI commands. Settings from the Tune panel apply
//! live through `apply`.

use crate::actions::{self, ActionExecutor, PointerOp, SystemExecutor};
use crate::config::{self, Action, Mapping, MotionSettings, Settings, Trigger};
use crate::dial::{self, DialEvent, Fire};
use crate::engine::{Engine, EngineConfig, Event, Gesture, Kind, Rule, Snapshot};
use crate::gestures::{self, Pose, Tuning};
use crate::motion::{Dir, Motion, PinchLatch, Pointer, Scroller, Step, SwipeConfig, Swipes};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// Faster than this (palm lengths/s) the hand is moving, and the engage pose doesn't count.
const STILL_SPEED: f32 = 1.0;
/// Starting a pinch pulls the fingertip towards the thumb; the cursor goes back to where it was
/// this long before.
const PINCH_REWIND: f64 = 0.25;
/// A flick moves the cursor a little before it's recognized; that much is undone before the jump.
const FLICK_REWIND: f64 = 0.2;
/// A drag survives the hand being lost for this long (tracking drops a frame in fast moves).
const DRAG_GRACE: f64 = 0.3;
/// After the dial closes, the hand swinging back isn't a swipe.
const DIAL_QUIET: f64 = 0.5;

#[derive(Serialize, Clone, PartialEq)]
pub struct ControlView {
    pub engaged: bool,
    pub paused: bool,
    /// Cursor mode: the hand moves the pointer.
    pub cursor: bool,
    /// The scroll pose is held and the hand's movement scrolls.
    pub scrolling: bool,
    /// In cursor mode, the pinch is holding the mouse button down.
    pub dragging: bool,
    /// The pose that currently counts (held past the debounce), as its id.
    pub pose: Option<&'static str>,
    /// 0..1 while the engage pose is held towards a toggle.
    pub progress: f32,
    pub engage_pose: &'static str,
    /// Whether the OS lets Mudra press keys.
    pub input_allowed: bool,
    /// The pause shortcut as shown to people ("⌥⌘P"), if it could be registered.
    pub hotkey: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct MappingView {
    gesture: String,
    action: String,
    trigger: Trigger,
    /// Scrolls or moves while held rather than firing.
    continuous: bool,
    /// False when it can't run as set up; `problem` says why.
    ready: bool,
    problem: Option<String>,
}

/// The dial, for its overlay window.
#[derive(Serialize, Clone, PartialEq)]
pub struct DialView {
    /// The dial setting is on.
    pub enabled: bool,
    pub open: bool,
    /// Drawn: held past the moment a quick flick would have finished.
    pub shown: bool,
    pub lit: Option<usize>,
    /// The hand from the dial's centre; 1 is the inner edge of the slices.
    pub aim: (f32, f32),
    pub name: String,
    pub slices: Vec<Option<SliceView>>,
    /// The slice that ran as the dial closed, for its confirmation.
    pub chose: Option<usize>,
}

#[derive(Serialize, Clone, PartialEq)]
pub struct SliceView {
    label: String,
    repeat: bool,
    problem: Option<String>,
}

#[derive(Serialize, Clone)]
struct FiredView {
    gesture: String,
    action: String,
    error: Option<String>,
}

/// A pinch in cursor mode: a click if let go quickly, a drag if held.
#[derive(Clone, Copy)]
struct Click {
    since: f64,
    dragging: bool,
}

/// What the hand tracker read from one frame.
pub struct HandInput {
    /// Pixels, as the camera sees them.
    pub landmarks: [[f32; 3]; 21],
    pub pose: Option<Pose>,
    /// Thumb tip to index tip, in palm lengths.
    pub pinch_gap: f32,
}

struct Inner {
    engine: Engine,
    last: Option<ControlView>,
    mappings: Vec<Mapping>,
    /// Engine rule index → mapping index.
    rule_mapping: Vec<usize>,
    engage_pose: Pose,
    motion_cfg: MotionSettings,
    motion: Motion,
    swipes: Swipes,
    pinch: PinchLatch,
    pointer: Pointer,
    scroller: Scroller,
    click: Option<Click>,
    last_hand: f64,
    /// This frame's pose, before debouncing.
    raw_pose: Option<Pose>,
    /// Where the fingertips meet (pixels, x flipped to the person's left/right), which drives the
    /// cursor: in a ball grip, rotating the wrist sweeps it around.
    tip: Option<(f32, f32)>,
    dial: dial::Dial,
    dial_on: bool,
    dials: Vec<config::Dial>,
    dial_closed: f64,
    /// Set when a release runs a slice, until the closed dial is published.
    dial_chose: Option<usize>,
    dial_last: Option<DialView>,
}

pub struct Control {
    app: AppHandle,
    inner: Mutex<Inner>,
    /// Read by the tracking thread on every frame.
    tuning: Mutex<Tuning>,
    exec: Box<SystemExecutor>,
    epoch: Instant,
    input_allowed: AtomicBool,
    hotkey: Mutex<Option<String>>,
}

fn gesture(id: &str) -> Option<Gesture> {
    Pose::from_id(id).map(Gesture::Pose).or_else(|| Dir::from_id(id).map(Gesture::Swipe))
}

fn kind(action: &Action) -> Kind {
    match action {
        Action::Mode { mode } if mode == "cursor" => Kind::Cursor,
        Action::Mode { mode } if mode == "scroll" => Kind::Scroll,
        _ => Kind::Fire,
    }
}

/// Why a mapping can't run, if it can't. `earlier` are the mappings before it.
fn problem(m: &Mapping, earlier: &[Mapping], engage_pose: Pose, dial_on: bool) -> Option<String> {
    let Some(g) = gesture(&m.gesture) else { return Some(format!("unknown gesture \"{}\"", m.gesture)) };
    if g == Gesture::Pose(engage_pose) {
        return Some("this pose turns control on and off".into());
    }
    if dial_on && g == Gesture::Pose(Pose::Pinch) {
        return Some("a pinch opens the dial".into());
    }
    if let Err(e) = actions::check(&m.action) {
        return Some(e);
    }
    if matches!(g, Gesture::Swipe(_)) && kind(&m.action) == Kind::Scroll {
        return Some("scrolling needs a pose held, not a swipe".into());
    }
    if earlier.iter().any(|e| e.gesture == m.gesture) {
        return Some("another mapping already uses this gesture".into());
    }
    None
}

/// The engine's settings from the config, and which mapping each of its rules stands for.
fn engine_config(settings: &Settings) -> (EngineConfig, Vec<usize>) {
    let g = &settings.gestures;
    let engage_pose = Pose::from_id(&g.engage_pose).unwrap_or(Pose::OpenPalm);
    let pose_hold = g.pose_hold_ms as f64 / 1000.0;
    let mut rules = Vec::new();
    let mut rule_mapping = Vec::new();
    for (i, m) in settings.mappings.iter().enumerate() {
        if problem(m, &settings.mappings[..i], engage_pose, g.dial).is_some() {
            continue;
        }
        let Some(gesture) = gesture(&m.gesture) else { continue };
        let swipe = matches!(gesture, Gesture::Swipe(_));
        rules.push(Rule {
            gesture,
            kind: kind(&m.action),
            // A swipe is a single movement; the swipe detector spaces them out.
            trigger: if swipe { Trigger::Once } else { m.trigger },
            interval: m.interval_ms.max(50) as f64 / 1000.0,
            cooldown: if swipe { 0.0 } else { m.cooldown_ms as f64 / 1000.0 },
            delay: (m.delay_ms as f64 / 1000.0).max(pose_hold),
        });
        rule_mapping.push(i);
    }
    let cfg = EngineConfig {
        engage_pose,
        engage_hold: g.engage_hold_ms as f64 / 1000.0,
        auto_off: g.auto_off_s,
        pose_hold,
        release_gap: g.release_gap_ms as f64 / 1000.0,
        rules,
    };
    (cfg, rule_mapping)
}

/// How each slice of the first dial fires; slices that can't run count as empty.
fn dial_slices(dials: &[config::Dial]) -> Vec<Option<Fire>> {
    let Some(d) = dials.first() else { return Vec::new() };
    d.slices
        .iter()
        .map(|s| {
            let s = s.as_ref().filter(|s| actions::check(&s.action).is_ok())?;
            Some(match s.trigger {
                Trigger::Repeat if kind(&s.action) == Kind::Fire => Fire::Repeat {
                    delay: s.delay_ms as f64 / 1000.0,
                    interval: s.interval_ms.max(50) as f64 / 1000.0,
                },
                _ => Fire::Release,
            })
        })
        .collect()
}

fn slice_label(s: &config::Slice) -> String {
    s.label.clone().filter(|l| !l.trim().is_empty()).unwrap_or_else(|| actions::label(&s.action))
}

fn swipe_config(m: &MotionSettings) -> SwipeConfig {
    SwipeConfig {
        distance: m.swipe_distance,
        window: m.swipe_window_ms as f64 / 1000.0,
        cooldown: m.swipe_cooldown_ms as f64 / 1000.0,
    }
}

impl Control {
    pub fn new(app: AppHandle, settings: &Settings) -> Arc<Self> {
        let (cfg, rule_mapping) = engine_config(settings);
        let c = Arc::new(Control {
            exec: Box::new(SystemExecutor::new(app.clone())),
            app,
            inner: Mutex::new(Inner {
                engage_pose: cfg.engage_pose,
                engine: Engine::new(cfg),
                last: None,
                mappings: settings.mappings.clone(),
                rule_mapping,
                motion_cfg: settings.gestures.motion.clone(),
                motion: Motion::default(),
                swipes: Swipes::default(),
                pinch: PinchLatch::default(),
                pointer: Pointer::default(),
                scroller: Scroller::default(),
                click: None,
                last_hand: f64::MIN,
                raw_pose: None,
                tip: None,
                dial: {
                    let mut d = dial::Dial::default();
                    d.set_slices(dial_slices(&settings.dials));
                    d
                },
                dial_on: settings.gestures.dial,
                dials: settings.dials.clone(),
                dial_closed: f64::MIN,
                dial_chose: None,
                dial_last: None,
            }),
            tuning: Mutex::new(settings.gestures.tuning),
            epoch: Instant::now(),
            input_allowed: AtomicBool::new(actions::input_allowed()),
            hotkey: Mutex::new(None),
        });
        // Accessibility can be granted while Mudra runs; notice it without a restart.
        let w = Arc::downgrade(&c);
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            let Some(c) = w.upgrade() else { return };
            let now = actions::input_allowed();
            if c.input_allowed.swap(now, Ordering::Relaxed) != now {
                c.publish(&mut c.lock());
            }
        });
        c
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn tuning(&self) -> Tuning {
        *self.tuning.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// New gesture settings or mappings, live: control stays on or off as it was.
    pub fn apply(&self, settings: &Settings) {
        *self.tuning.lock().unwrap_or_else(|e| e.into_inner()) = settings.gestures.tuning;
        let (cfg, rule_mapping) = engine_config(settings);
        let mut g = self.lock();
        g.engage_pose = cfg.engage_pose;
        g.engine.reconfigure(cfg);
        g.mappings = settings.mappings.clone();
        g.rule_mapping = rule_mapping;
        g.motion_cfg = settings.gestures.motion.clone();
        g.dial_on = settings.gestures.dial;
        g.dials = settings.dials.clone();
        let slices = dial_slices(&g.dials);
        g.dial.set_slices(slices);
        if !g.dial_on {
            g.dial.cancel();
        }
        // Labels may have changed: publish the dial afresh.
        g.dial_last = None;
        let t = self.now();
        self.drive(&mut g, t, false);
        self.publish(&mut g);
        self.publish_dial(&mut g);
        drop(g);
        let _ = self.app.emit("vc://mappings", self.mappings());
    }

    fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    /// A tracked frame, with what was read from the hand if one was in view.
    pub fn on_frame(&self, hand: Option<HandInput>) {
        let t = self.now();
        let pinch_gap = self.tuning().pinch_gap;
        let mut guard = self.lock();
        let g = &mut *guard;
        let mut chosen = Vec::new();
        let events = match &hand {
            Some(h) => {
                g.last_hand = t;
                g.raw_pose = h.pose;
                let tip = gestures::fingertip_centre(&h.landmarks);
                g.tip = Some((-tip[0], tip[1]));
                g.motion.push(t, &h.landmarks);
                if g.motion.speed() > STILL_SPEED {
                    g.engine.moved(t);
                }
                // A pinch holds through the wobble of a moving hand (see `PinchLatch`).
                let closed = g.pinch.update(h.pose == Some(Pose::Pinch), h.pinch_gap, pinch_gap, t);
                let mut events = g.engine.update(if closed { Some(Pose::Pinch) } else { h.pose }, true, t);
                let s = g.engine.snapshot(t);
                chosen = self.steer_dial(g, h, closed, &s, t);
                if s.engaged && !s.cursor && !s.scrolling && !closed && !g.dial.is_open() && t - g.dial_closed > DIAL_QUIET {
                    if let Some(dir) = g.swipes.check(&mut g.motion, &swipe_config(&g.motion_cfg)) {
                        events.extend(g.engine.swipe(dir, t));
                    }
                }
                events
            }
            None => {
                g.raw_pose = None;
                g.tip = None;
                g.motion.reset();
                // Tracking drops a frame now and then in quick moves; a held pinch survives that.
                if t - g.last_hand > DRAG_GRACE {
                    g.pinch.reset();
                    if g.dial.is_open() {
                        g.dial.cancel();
                        g.dial_closed = t;
                    }
                }
                g.engine.update(None, false, t)
            }
        };
        self.fire(g, events);
        self.choose(g, chosen);
        self.drive(g, t, hand.is_some());
        self.publish(g);
        self.publish_dial(g);
    }

    /// No frames for a while (no input, phone paused): lets auto-off still happen.
    pub fn idle(&self) {
        self.on_frame(None);
    }

    pub fn set_paused(&self, paused: bool) {
        let t = self.now();
        let mut g = self.lock();
        let events = g.engine.set_paused(paused);
        g.dial.cancel();
        self.fire(&mut g, events);
        self.drive(&mut g, t, false);
        self.publish(&mut g);
        self.publish_dial(&mut g);
    }

    /// The mapping editor's "Try it".
    pub fn try_action(&self, action: &Action) -> Result<(), String> {
        self.exec.try_run(action)
    }

    /// Opens, aims and lets go of the dial from the pinch, while control is on and the hand isn't
    /// driving the cursor or the page. Returns the slices to run.
    fn steer_dial(&self, g: &mut Inner, h: &HandInput, closed: bool, s: &Snapshot, t: f64) -> Vec<DialEvent> {
        let ready = g.dial_on && s.engaged && !s.paused && !s.cursor && !s.scrolling && !g.dials.is_empty();
        if !ready {
            if g.dial.is_open() {
                g.dial.cancel();
                g.dial_closed = t;
            }
            return Vec::new();
        }
        // The point where thumb and index meet: steady through the pinch, and it follows both
        // the arm and the wrist.
        let lm = &h.landmarks;
        let (x, y) = (-(lm[4][0] + lm[8][0]) / 2.0, (lm[4][1] + lm[8][1]) / 2.0);
        let palm = g.motion.latest().map_or(1.0, |l| l.3);
        match (closed, g.dial.is_open()) {
            (true, false) => {
                g.dial.open(t, x, y);
                Vec::new()
            }
            (true, true) => g.dial.update(t, x, y, palm),
            (false, true) => {
                g.dial_closed = t;
                let out = g.dial.release();
                g.dial_chose = out.first().map(|DialEvent::Fire(i)| *i);
                out
            }
            (false, false) => Vec::new(),
        }
    }

    /// Runs the slices the dial chose and tells the UI.
    fn choose(&self, g: &mut Inner, chosen: Vec<DialEvent>) {
        for DialEvent::Fire(i) in chosen {
            let Some(slice) = g.dials.first().and_then(|d| d.slices.get(i)).cloned().flatten() else { continue };
            let error = match kind(&slice.action) {
                k @ (Kind::Cursor | Kind::Scroll) => {
                    let events = g.engine.enter(k);
                    self.fire(g, events);
                    None
                }
                Kind::Fire => self.exec.run(&slice.action).err(),
            };
            if let Some(err) = &error {
                eprintln!("mudra: dial → {}: {err}", slice_label(&slice));
            }
            let _ = self.app.emit("vc://fired", FiredView { gesture: "dial".into(), action: slice_label(&slice), error });
        }
    }

    pub fn dial_view(&self) -> DialView {
        let g = self.lock();
        self.make_dial_view(&g)
    }

    fn make_dial_view(&self, g: &Inner) -> DialView {
        let state = g.dial.state(self.now());
        let d = g.dials.first();
        DialView {
            enabled: g.dial_on,
            open: state.is_some(),
            shown: state.is_some_and(|s| s.shown),
            lit: state.and_then(|s| s.lit),
            // Steps of 0.02 are smooth enough and keep repeats of the same frame out.
            aim: state.map_or((0.0, 0.0), |s| ((s.aim.0 * 50.0).round() / 50.0, (s.aim.1 * 50.0).round() / 50.0)),
            name: d.map(|d| d.name.clone()).unwrap_or_default(),
            slices: d
                .map(|d| {
                    d.slices
                        .iter()
                        .map(|s| {
                            s.as_ref().map(|s| SliceView {
                                label: slice_label(s),
                                repeat: s.trigger == Trigger::Repeat && kind(&s.action) == Kind::Fire,
                                problem: actions::check(&s.action).err(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            chose: g.dial_chose,
        }
    }

    /// Cursor mode and scrolling, from the hand's latest position. Also lets go of a held mouse
    /// button whenever cursor mode ends.
    fn drive(&self, g: &mut Inner, t: f64, hand: bool) {
        let s = g.engine.snapshot(t);
        let m = &g.motion_cfg;
        let at = g.motion.latest().filter(|_| hand);
        let tip = at.zip(g.tip).map(|((_, _, _, palm), (x, y))| (x, y, palm));
        // The latch, not the debounced pose: a click has to be quick.
        let closed = hand && g.pinch.is_closed();
        match (s.cursor, tip) {
            (true, Some((x, y, palm))) => match g.click {
                None if closed => {
                    let back = g.pointer.rewind(t, PINCH_REWIND);
                    if back != (0, 0) {
                        self.exec.pointer(PointerOp::Move(back.0, back.1));
                    }
                    g.pointer.anchor(t, x, y, palm);
                    g.click = Some(Click { since: t, dragging: false });
                }
                Some(c) if !closed => {
                    self.exec.pointer(if c.dragging { PointerOp::Up } else { PointerOp::Click });
                    g.click = None;
                    g.pointer.anchor(t, x, y, palm);
                }
                Some(ref mut c) if !c.dragging => {
                    // Held still until it's clearly a drag, so a click lands where it was aimed.
                    if t - c.since >= m.drag_hold_ms as f64 / 1000.0 {
                        self.exec.pointer(PointerOp::Down);
                        c.dragging = true;
                    }
                    g.pointer.anchor(t, x, y, palm);
                }
                // A fist holds the pointer still, so the hand can be moved back (like lifting a mouse).
                None if g.raw_pose == Some(Pose::Fist) => g.pointer.anchor(t, x, y, palm),
                _ => match g.pointer.step(t, x, y, palm, m.cursor_speed, m.flick_jump) {
                    Step::Move(dx, dy) => self.exec.pointer(PointerOp::Move(dx, dy)),
                    Step::Jump(dx, dy) => {
                        let back = g.pointer.rewind(t, FLICK_REWIND);
                        if back != (0, 0) {
                            self.exec.pointer(PointerOp::Move(back.0, back.1));
                        }
                        self.exec.pointer(PointerOp::Jump(dx, dy));
                    }
                    Step::Still => {}
                },
            },
            (true, None) => {
                if g.click.is_some_and(|_| t - g.last_hand > DRAG_GRACE) {
                    if g.click.take().is_some_and(|c| c.dragging) {
                        self.exec.pointer(PointerOp::Up);
                    }
                }
            }
            (false, _) => {
                if g.click.take().is_some_and(|c| c.dragging) {
                    self.exec.pointer(PointerOp::Up);
                }
                g.pointer.reset();
            }
        }
        // In scroll mode from the dial, the page moves only while a pinch holds it, so the hand can
        // go back for more; a pose held to scroll moves it the whole time.
        let grab = closed || !g.engine.in_scroll_mode();
        match at.filter(|_| s.scrolling && grab) {
            Some((_, _, y, palm)) => {
                let px = g.scroller.step(y, palm, m.scroll_speed, m.scroll_reverse);
                if px != 0 {
                    self.exec.pointer(PointerOp::Scroll(px));
                }
            }
            None => g.scroller.reset(),
        }
    }

    pub fn toggle_pause(&self) {
        let paused = self.lock().engine.snapshot(0.0).paused;
        self.set_paused(!paused);
    }

    pub fn set_hotkey(&self, label: Option<String>) {
        *self.hotkey.lock().unwrap_or_else(|e| e.into_inner()) = label;
        self.publish(&mut self.lock());
    }

    pub fn view(&self) -> ControlView {
        let g = self.lock();
        self.make_view(g.engine.snapshot(self.now()), g.engage_pose, g.click.is_some_and(|c| c.dragging))
    }

    pub fn mappings(&self) -> Vec<MappingView> {
        let g = self.lock();
        g.mappings
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let problem = problem(m, &g.mappings[..i], g.engage_pose, g.dial_on);
                MappingView {
                    gesture: m.gesture.clone(),
                    action: actions::label(&m.action),
                    trigger: m.trigger,
                    continuous: kind(&m.action) == Kind::Scroll,
                    ready: problem.is_none(),
                    problem,
                }
            })
            .collect()
    }

    fn make_view(&self, s: Snapshot, engage_pose: Pose, dragging: bool) -> ControlView {
        ControlView {
            engaged: s.engaged,
            paused: s.paused,
            cursor: s.cursor,
            scrolling: s.scrolling,
            dragging,
            pose: s.pose.map(Pose::id),
            // Steps of 5% are smooth enough for the ring and keep the event rate down.
            progress: (s.progress * 20.0).round() / 20.0,
            engage_pose: engage_pose.id(),
            input_allowed: self.input_allowed.load(Ordering::Relaxed),
            hotkey: self.hotkey.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        }
    }

    /// Runs the mappings the engine fired and tells the UI.
    fn fire(&self, g: &mut Inner, events: Vec<Event>) {
        for e in events {
            if let Event::Fire(rule) = e {
                let m = &g.mappings[g.rule_mapping[rule]];
                let error = self.exec.run(&m.action).err();
                if let Some(err) = &error {
                    eprintln!("mudra: {} → {}: {err}", m.gesture, actions::label(&m.action));
                }
                let _ = self.app.emit(
                    "vc://fired",
                    FiredView { gesture: m.gesture.clone(), action: actions::label(&m.action), error },
                );
            }
        }
    }

    /// Tells the UI and the tray, but only about real changes.
    fn publish(&self, g: &mut Inner) {
        let view = self.make_view(g.engine.snapshot(self.now()), g.engage_pose, g.click.is_some_and(|c| c.dragging));
        if g.last.as_ref() == Some(&view) {
            return;
        }
        let mode_changed = g.last.as_ref().is_none_or(|l| l.engaged != view.engaged || l.paused != view.paused);
        g.last = Some(view.clone());
        if mode_changed {
            crate::tray::update(&self.app, &view);
        }
        let _ = self.app.emit("vc://control", view);
    }

    fn publish_dial(&self, g: &mut Inner) {
        let view = self.make_dial_view(g);
        if g.dial_last.as_ref() == Some(&view) {
            return;
        }
        if !view.open {
            g.dial_chose = None;
        }
        g.dial_last = Some(view.clone());
        let _ = self.app.emit("vc://dial", view);
    }
}
