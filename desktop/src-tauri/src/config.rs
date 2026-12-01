//! Settings, gesture mappings and pairing records, stored as JSON in the OS config directory.

use crate::gestures::Tuning;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub fn dir() -> PathBuf {
    let d = dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("Mudra");
    let _ = std::fs::create_dir_all(&d);
    d
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    pub schema: u32,
    pub desktop_id: String,
    /// Selected input: `phone:<device_id>` or `local:<index>`.
    pub input: Option<String>,
    #[serde(default)]
    pub gestures: GestureSettings,
    /// Missing in a config from before mappings existed, which then gets the starter set.
    #[serde(default = "starter_mappings")]
    pub mappings: Vec<Mapping>,
    /// The pinch-and-aim dials. Only the first is used for now; more will open with the other
    /// hand held in a pose.
    #[serde(default = "starter_dials")]
    pub dials: Vec<Dial>,
}

pub const SCHEMA: u32 = 7;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct GestureSettings {
    /// The pose that turns control on and off.
    pub engage_pose: String,
    pub engage_hold_ms: u64,
    /// Control turns off after this long with no hand in view.
    pub auto_off_s: f64,
    /// A pose must be held this long before it counts, which debounces flicker between poses.
    pub pose_hold_ms: u64,
    /// After a pose that fired is let go, other poses can't fire for this long (opening a fist
    /// passes through shapes like a thumbs up).
    pub release_gap_ms: u64,
    /// Global shortcut that pauses everything (Tauri accelerator syntax).
    pub pause_hotkey: String,
    pub tuning: Tuning,
    pub motion: MotionSettings,
    /// The small on-screen indicator in a corner of the screen.
    pub hud: bool,
    /// Pinch and hold opens the dial (while control is on). Off, a pinch is an ordinary pose.
    pub dial: bool,
}

/// Cursor, scrolling and swipes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct MotionSettings {
    /// Multiplies the cursor's speed.
    pub cursor_speed: f32,
    /// In cursor mode, a quick flick of the finger jumps the cursor one cell of a 3×3 grid over the
    /// screen; slow moves then aim.
    pub flick_jump: bool,
    /// In cursor mode, a pinch held longer than this starts a drag; a shorter one clicks.
    pub drag_hold_ms: u64,
    pub scroll_speed: f32,
    /// Scroll the other way: the page moves against the hand.
    pub scroll_reverse: bool,
    /// How far the palm must travel for a swipe, in palm lengths.
    pub swipe_distance: f32,
    /// …within this time.
    pub swipe_window_ms: u64,
    /// Least time between two swipes.
    pub swipe_cooldown_ms: u64,
}

impl Default for MotionSettings {
    fn default() -> Self {
        MotionSettings {
            cursor_speed: 1.0,
            flick_jump: true,
            drag_hold_ms: 300,
            scroll_speed: 1.0,
            scroll_reverse: false,
            swipe_distance: 1.8,
            swipe_window_ms: 350,
            swipe_cooldown_ms: 700,
        }
    }
}

impl Default for GestureSettings {
    fn default() -> Self {
        GestureSettings {
            engage_pose: "open_palm".into(),
            engage_hold_ms: 1000,
            auto_off_s: 5.0,
            pose_hold_ms: 300,
            release_gap_ms: 700,
            pause_hotkey: "Alt+Super+P".into(),
            tuning: Tuning::default(),
            motion: MotionSettings::default(),
            hud: true,
            dial: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Mapping {
    /// A built-in pose id (`fist`), a swipe (`swipe_left`), or later a custom gesture.
    pub gesture: String,
    pub action: Action,
    #[serde(default)]
    pub trigger: Trigger,
    /// For `repeat`: time between repeats while the pose is held.
    #[serde(default = "default_interval")]
    pub interval_ms: u64,
    /// For `once`: the least time between two firings.
    #[serde(default = "default_cooldown")]
    pub cooldown_ms: u64,
    /// How long the pose must be held before it first fires.
    #[serde(default)]
    pub delay_ms: u64,
    /// Reserved for per-app profiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// A shortcut such as `ctrl+right` or `cmd+shift+4`, or a media key such as `play_pause`.
    Keys { keys: String },
    /// `click`, `right_click`, `middle_click`, `double_click`, `scroll_up` or `scroll_down`.
    Mouse { mouse: String },
    /// An app by name, a file or folder path, or a URL.
    Open { target: String },
    /// A shell command, run with `sh -c` (`cmd /C` on Windows).
    Shell { command: String },
    /// `cursor` (the hand moves the pointer) or `scroll` (moving the hand scrolls while the pose
    /// is held).
    Mode { mode: String },
}

/// A ring of eight slices, clockwise from the top (the person's right is to the right).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Dial {
    pub name: String,
    /// Always eight; `None` is an empty slice.
    #[serde(deserialize_with = "eight_slices")]
    pub slices: Vec<Option<Slice>>,
}

fn eight_slices<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Option<Slice>>, D::Error> {
    let mut v: Vec<Option<Slice>> = Deserialize::deserialize(d)?;
    v.resize(8, None);
    Ok(v)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Slice {
    /// Shown on the slice instead of the action's own name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub action: Action,
    /// `once` runs it when the pinch is let go over it; `repeat` runs it while it's lit.
    #[serde(default)]
    pub trigger: Trigger,
    #[serde(default = "default_interval")]
    pub interval_ms: u64,
    /// For `repeat`: how long it must be lit before the first run.
    #[serde(default = "default_slice_delay")]
    pub delay_ms: u64,
}

fn default_slice_delay() -> u64 {
    400
}

impl Slice {
    pub fn new(action: Action, trigger: Trigger) -> Self {
        Slice { label: None, action, trigger, interval_ms: default_interval(), delay_ms: default_slice_delay() }
    }
}

/// Up: volume up, down: volume down (both repeat while lit); left and right: the neighbouring
/// desktop; the corners: tracks, cursor and scrolling.
pub fn starter_dials() -> Vec<Dial> {
    let keys = |k: &str, trigger| Some(Slice::new(Action::Keys { keys: k.into() }, trigger));
    let mut next_space = keys("ctrl+right", Trigger::Once);
    let mut prev_space = keys("ctrl+left", Trigger::Once);
    next_space.as_mut().unwrap().label = Some("Next desktop".into());
    prev_space.as_mut().unwrap().label = Some("Previous desktop".into());
    vec![Dial {
        name: "Main".into(),
        slices: vec![
            keys("volume_up", Trigger::Repeat),
            keys("next_track", Trigger::Once),
            next_space,
            Some(Slice::new(scroll_mode(), Trigger::Once)),
            keys("volume_down", Trigger::Repeat),
            Some(Slice::new(cursor_mode(), Trigger::Once)),
            prev_space,
            keys("play_pause", Trigger::Once),
        ],
    }]
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Fire when the pose starts, then wait out the cooldown.
    #[default]
    Once,
    /// Fire when the pose starts and every `interval_ms` while it is held.
    Repeat,
}

const THUMBS_DELAY_MS: u64 = 500;

fn default_interval() -> u64 {
    200
}
fn default_cooldown() -> u64 {
    800
}

/// Applied on first run. Everything else is on the dial (`starter_dials`): poses that fire by
/// themselves misfired too often.
pub fn starter_mappings() -> Vec<Mapping> {
    vec![mapping("grip", cursor_mode(), Trigger::Once)]
}

/// The starters before the dial (schema 6). Swiping left moved to the space on the right, as a
/// trackpad swipe does.
fn old_starters() -> Vec<Mapping> {
    let m = mapping;
    let keys = |k: &str| Action::Keys { keys: k.into() };
    vec![
        m("swipe_left", keys("ctrl+right"), Trigger::Once),
        m("swipe_right", keys("ctrl+left"), Trigger::Once),
        m("fist", keys("play_pause"), Trigger::Once),
        m("thumbs_up", keys("volume_up"), Trigger::Repeat),
        m("thumbs_down", keys("volume_down"), Trigger::Repeat),
        m("pinch", scroll_mode(), Trigger::Once),
    ]
}

fn mapping(gesture: &str, action: Action, trigger: Trigger) -> Mapping {
    Mapping {
        gesture: gesture.into(),
        action,
        // Volume keeps changing while held, so make sure it's meant first.
        delay_ms: if trigger == Trigger::Repeat { THUMBS_DELAY_MS } else { 0 },
        trigger,
        interval_ms: default_interval(),
        cooldown_ms: default_cooldown(),
        profile: None,
    }
}

fn cursor_mode() -> Action {
    Action::Mode { mode: "cursor".into() }
}

fn scroll_mode() -> Action {
    Action::Mode { mode: "scroll".into() }
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Pairing {
    pub phones: Vec<PairedPhone>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct PairedPhone {
    pub device_id: String,
    pub name: String,
    pub token: String,
    pub paired_at: i64,
}

pub fn random_hex(bytes: usize) -> String {
    use rand::RngCore;
    let mut b = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl Settings {
    pub fn load(dir: &Path) -> Self {
        let mut s: Settings = read(&dir.join("config.json")).unwrap_or_else(|| Settings {
            schema: SCHEMA,
            desktop_id: random_hex(8),
            input: None,
            gestures: GestureSettings::default(),
            mappings: starter_mappings(),
            dials: starter_dials(),
        });
        // Schema 3 added `delay_ms`; give the volume mappings from earlier starters their delay.
        if s.schema < 3 {
            for m in &mut s.mappings {
                if m.trigger == Trigger::Repeat && m.delay_ms == 0 {
                    m.delay_ms = THUMBS_DELAY_MS;
                }
            }
        }
        // Schema 5 tightened pinch and swipes, which fired on ordinary hand movement. Values the
        // user changed are left alone.
        if s.schema < 5 {
            let t = &mut s.gestures.tuning;
            if (t.pinch_gap - 0.3).abs() < 1e-3 {
                t.pinch_gap = Tuning::default().pinch_gap;
            }
            let m = &mut s.gestures.motion;
            if (m.swipe_distance - 1.2).abs() < 1e-3 {
                m.swipe_distance = MotionSettings::default().swipe_distance;
            }
        }
        // Schema 6 moved cursor mode from pointing to the ball grip, steered by turning the wrist.
        if s.schema < 6 && !s.mappings.iter().any(|m| m.gesture == "grip") {
            if let Some(m) = s.mappings.iter_mut().find(|m| m.gesture == "point" && m.action == cursor_mode()) {
                m.gesture = "grip".into();
            }
        }
        // Schema 7 brought the dial, which a pinch opens: the starter poses and swipes that fired
        // by themselves are on it now, and pinch scrolling is a slice. Mappings the user made stay.
        if s.schema < 7 {
            let old = old_starters();
            s.mappings.retain(|m| {
                m.gesture != "pinch" && !old.iter().any(|o| o.gesture == m.gesture && o.action == m.action)
            });
        }
        s.schema = SCHEMA;
        s
    }

    /// The config as it is on disk now, or `None` if it's missing or not valid JSON (say, while
    /// someone is still editing it).
    pub fn read(dir: &Path) -> Option<Self> {
        let s: Settings = read(&dir.join("config.json"))?;
        (s.schema >= 4).then_some(s)
    }
    pub fn save(&self, dir: &Path) {
        write(&dir.join("config.json"), self);
    }
}

impl Pairing {
    pub fn load(dir: &Path) -> Self {
        read(&dir.join("pairing.json")).unwrap_or_default()
    }
    pub fn save(&self, dir: &Path) {
        write(&dir.join("pairing.json"), self);
    }
    pub fn token_ok(&self, device_id: &str, token: &str) -> bool {
        self.phones.iter().any(|p| p.device_id == device_id && p.token == token)
    }
}

fn read<T: DeserializeOwned>(p: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// Writes via a temp file so a crash never leaves a half-written config.
fn write<T: Serialize>(p: &Path, v: &T) {
    let tmp = p.with_extension("tmp");
    if let Ok(json) = serde_json::to_vec_pretty(v) {
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_one_config_gets_starter_mappings() {
        let s: Settings = serde_json::from_str(r#"{"schema":1,"desktop_id":"ab","input":"local:0"}"#).unwrap();
        assert_eq!(s.mappings, starter_mappings());
        assert_eq!(s.gestures.engage_hold_ms, 1000);
        assert_eq!(s.input.as_deref(), Some("local:0"));
    }

    #[test]
    fn schema_three_loses_the_starters_but_keeps_its_own() {
        let s: Settings = serde_json::from_str(
            r#"{"schema":3,"desktop_id":"ab","input":null,"mappings":[{"gesture":"fist","action":{"type":"keys","keys":"play_pause"}},{"gesture":"peace","action":{"type":"keys","keys":"cmd+c"}}]}"#,
        )
        .unwrap();
        let dir = std::env::temp_dir().join(format!("mudra-test-{}", random_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        s.save(&dir);
        let s = Settings::load(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(s.mappings.len(), 1);
        assert_eq!(s.mappings[0].gesture, "peace");
        assert_eq!(s.dials, starter_dials());
        assert_eq!(s.schema, SCHEMA);
        assert!(s.gestures.hud);
    }

    #[test]
    fn schema_four_gets_the_tighter_pinch_and_swipes_unless_changed() {
        let dir = std::env::temp_dir().join(format!("mudra-test-{}", random_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        let mut old: Settings = serde_json::from_str(r#"{"schema":4,"desktop_id":"ab","input":null}"#).unwrap();
        old.gestures.tuning.pinch_gap = 0.3;
        old.gestures.motion.swipe_distance = 1.5;
        old.save(&dir);
        let s = Settings::load(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(s.gestures.tuning.pinch_gap, Tuning::default().pinch_gap);
        // Changed by the user: kept.
        assert_eq!(s.gestures.motion.swipe_distance, 1.5);
    }

    #[test]
    fn schema_five_moves_cursor_mode_to_the_grip() {
        let dir = std::env::temp_dir().join(format!("mudra-test-{}", random_hex(4)));
        std::fs::create_dir_all(&dir).unwrap();
        let mut old: Settings = serde_json::from_str(r#"{"schema":5,"desktop_id":"ab","input":null}"#).unwrap();
        old.mappings = starter_mappings();
        old.mappings.iter_mut().find(|m| m.gesture == "grip").unwrap().gesture = "point".into();
        old.save(&dir);
        let s = Settings::load(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(s.mappings, starter_mappings());
    }

    #[test]
    fn every_action_type_round_trips() {
        let all = vec![
            Action::Keys { keys: "cmd+c".into() },
            Action::Mouse { mouse: "right_click".into() },
            Action::Open { target: "https://example.com".into() },
            Action::Shell { command: "say hi".into() },
            Action::Mode { mode: "cursor".into() },
        ];
        let json = serde_json::to_string(&all).unwrap();
        assert!(json.contains(r#"{"type":"open","target":"https://example.com"}"#), "{json}");
        assert_eq!(serde_json::from_str::<Vec<Action>>(&json).unwrap(), all);
    }

    #[test]
    fn mappings_round_trip() {
        let json = serde_json::to_string(&old_starters()).unwrap();
        assert!(json.contains(r#""action":{"type":"keys","keys":"play_pause"}"#), "{json}");
        let back: Vec<Mapping> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, old_starters());
    }

    #[test]
    fn dials_round_trip_and_always_have_eight_slices() {
        let json = serde_json::to_string(&starter_dials()).unwrap();
        assert!(json.contains(r#"{"label":"Next desktop","action":{"type":"keys","keys":"ctrl+right"}"#), "{json}");
        assert_eq!(serde_json::from_str::<Vec<Dial>>(&json).unwrap(), starter_dials());
        let short: Dial = serde_json::from_str(r#"{"name":"x","slices":[{"action":{"type":"mouse","mouse":"click"}}]}"#).unwrap();
        assert_eq!(short.slices.len(), 8);
        assert_eq!(short.slices[0].as_ref().unwrap().trigger, Trigger::Once);
    }
}
