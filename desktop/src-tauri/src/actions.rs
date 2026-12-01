//! Runs mapped actions. Keys and the mouse go through `enigo` on the main thread: macOS looks up
//! the keyboard layout for ordinary characters, which has to happen there. Apps, files and URLs
//! open with the OS's own opener; shell commands run detached. The OS-specific parts are the
//! Accessibility check, the opener and pixel-smooth scrolling; everything else is portable.

use crate::config::Action;
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use std::cell::RefCell;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tauri::AppHandle;

pub trait ActionExecutor: Send + Sync {
    /// Starts the action; errors are ones found before anything was sent.
    fn run(&self, action: &Action) -> Result<(), String>;
    /// Cursor mode and scrolling: moves, presses and scrolls as the hand goes.
    fn pointer(&self, op: PointerOp);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerOp {
    /// By this many screen points.
    Move(i32, i32),
    Down,
    Up,
    Click,
    /// Points; positive shows what's further down.
    Scroll(i32),
    /// To the centre of the next cell of a grid over the main screen, in this direction (each -1, 0
    /// or 1). Nothing happens at the screen's edge.
    Jump(i32, i32),
}

/// The jump grid is this many cells across and down.
pub const JUMP_GRID: i32 = 3;

/// The centre of the neighbouring cell from `at` in direction `dir` on a `w`×`h` screen, or `None`
/// if that would leave the screen.
pub fn jump_target(at: (i32, i32), dir: (i32, i32), w: i32, h: i32) -> Option<(i32, i32)> {
    let cell = |v: i32, size: i32| (v.clamp(0, size - 1) * JUMP_GRID / size).clamp(0, JUMP_GRID - 1);
    let (cx, cy) = (cell(at.0, w) + dir.0, cell(at.1, h) + dir.1);
    if !(0..JUMP_GRID).contains(&cx) || !(0..JUMP_GRID).contains(&cy) {
        return None;
    }
    Some(((2 * cx + 1) * w / (2 * JUMP_GRID), (2 * cy + 1) * h / (2 * JUMP_GRID)))
}

pub const MOUSE_ACTIONS: [&str; 6] = ["click", "right_click", "middle_click", "double_click", "scroll_up", "scroll_down"];
pub const MODES: [&str; 2] = ["cursor", "scroll"];
/// Lines per `scroll_up` / `scroll_down`.
const SCROLL_LINES: i32 = 3;

/// Whether the action is complete enough to run; the reason if not.
pub fn check(action: &Action) -> Result<(), String> {
    match action {
        Action::Keys { keys } => parse_combo(keys).map(|_| ()),
        Action::Mouse { mouse } if MOUSE_ACTIONS.contains(&mouse.as_str()) => Ok(()),
        Action::Mouse { mouse } => Err(format!("unknown mouse action \"{mouse}\"")),
        Action::Open { target } if target.trim().is_empty() => Err("nothing to open".into()),
        Action::Shell { command } if command.trim().is_empty() => Err("no command".into()),
        Action::Open { .. } | Action::Shell { .. } => Ok(()),
        Action::Mode { mode } if MODES.contains(&mode.as_str()) => Ok(()),
        Action::Mode { mode } => Err(format!("unknown mode \"{mode}\"")),
    }
}

#[derive(Debug, PartialEq)]
pub struct Combo {
    pub mods: Vec<Key>,
    pub key: Key,
}

/// Parses `ctrl+right`, `cmd+shift+4`, `play_pause` and the like.
pub fn parse_combo(s: &str) -> Result<Combo, String> {
    let parts: Vec<String> = s.split('+').map(|p| p.trim().to_lowercase()).collect();
    let (last, mods) = parts.split_last().ok_or("empty shortcut")?;
    let mods = mods
        .iter()
        .map(|m| match m.as_str() {
            "ctrl" | "control" => Ok(Key::Control),
            "alt" | "option" | "opt" => Ok(Key::Alt),
            "shift" => Ok(Key::Shift),
            "cmd" | "command" | "super" | "meta" | "win" => Ok(Key::Meta),
            other => Err(format!("unknown modifier \"{other}\" in \"{s}\"")),
        })
        .collect::<Result<_, _>>()?;
    let key = match last.as_str() {
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "space" => Key::Space,
        "enter" | "return" => Key::Return,
        "tab" => Key::Tab,
        "esc" | "escape" => Key::Escape,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "play_pause" => Key::MediaPlayPause,
        "next_track" => Key::MediaNextTrack,
        "prev_track" => Key::MediaPrevTrack,
        "volume_up" => Key::VolumeUp,
        "volume_down" => Key::VolumeDown,
        "mute" => Key::VolumeMute,
        f if f.len() > 1 && f.starts_with('f') && f[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) => {
            [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10, Key::F11, Key::F12]
                [f[1..].parse::<usize>().unwrap() - 1]
        }
        c if c.chars().count() == 1 => Key::Unicode(c.chars().next().unwrap()),
        other => return Err(format!("unknown key \"{other}\" in \"{s}\"")),
    };
    Ok(Combo { mods, key })
}

/// A short name for the UI: "Play/Pause", "⌃→".
pub fn label(action: &Action) -> String {
    match action {
        Action::Keys { keys } => match keys.as_str() {
            "play_pause" => "Play/Pause".into(),
            "next_track" => "Next track".into(),
            "prev_track" => "Previous track".into(),
            "volume_up" => "Volume up".into(),
            "volume_down" => "Volume down".into(),
            "mute" => "Mute".into(),
            other => other
                .split('+')
                .map(|p| match p.trim().to_lowercase().as_str() {
                    "ctrl" | "control" => "⌃".to_string(),
                    "alt" | "option" | "opt" => "⌥".into(),
                    "shift" => "⇧".into(),
                    "cmd" | "command" | "super" | "meta" | "win" => "⌘".into(),
                    "left" => "←".into(),
                    "right" => "→".into(),
                    "up" => "↑".into(),
                    "down" => "↓".into(),
                    k => k.to_uppercase(),
                })
                .collect(),
        },
        Action::Mouse { mouse } => match mouse.as_str() {
            "click" => "Click".into(),
            "right_click" => "Right-click".into(),
            "middle_click" => "Middle-click".into(),
            "double_click" => "Double-click".into(),
            "scroll_up" => "Scroll up".into(),
            "scroll_down" => "Scroll down".into(),
            other => other.into(),
        },
        Action::Open { target } => format!("Open {}", short_target(target)),
        Action::Shell { command } => format!("$ {}", command.trim()),
        Action::Mode { mode } if mode == "cursor" => "Cursor mode".into(),
        Action::Mode { mode } if mode == "scroll" => "Scroll".into(),
        Action::Mode { mode } => format!("{mode} mode"),
    }
}

/// "Safari", "notes.md", "github.com" rather than the full path or URL.
fn short_target(t: &str) -> String {
    let t = t.trim().trim_end_matches('/');
    if let Some(rest) = t.split_once("://").map(|(_, r)| r) {
        return rest.split('/').next().unwrap_or(rest).trim_start_matches("www.").to_string();
    }
    let name = t.rsplit(['/', '\\']).next().unwrap_or(t);
    name.strip_suffix(".app").unwrap_or(name).to_string()
}

pub struct SystemExecutor {
    app: AppHandle,
}

impl SystemExecutor {
    pub fn new(app: AppHandle) -> Self {
        SystemExecutor { app }
    }
}

thread_local! {
    // Lives on the main thread; made on first use, after Accessibility may have been granted.
    static ENIGO: RefCell<Option<Enigo>> = const { RefCell::new(None) };
}

impl SystemExecutor {
    /// Runs `f` with the main thread's Enigo, made on first use.
    fn with_enigo(&self, f: impl FnOnce(&mut Enigo) -> enigo::InputResult<()> + Send + 'static) -> Result<(), String> {
        self.app
            .run_on_main_thread(move || {
                ENIGO.with(|cell| {
                    let mut slot = cell.borrow_mut();
                    if slot.is_none() {
                        let settings = Settings { open_prompt_to_get_permissions: false, ..Settings::default() };
                        match Enigo::new(&settings) {
                            Ok(e) => *slot = Some(e),
                            Err(e) => return eprintln!("mudra: can't send input: {e}"),
                        }
                    }
                    if let Err(e) = f(slot.as_mut().unwrap()) {
                        eprintln!("mudra: input failed: {e}");
                    }
                })
            })
            .map_err(|e| e.to_string())
    }

    /// Runs an action now and, for apps and commands, waits briefly to report whether it worked.
    /// Used by the mapping editor's "Try it".
    pub fn try_run(&self, action: &Action) -> Result<(), String> {
        check(action)?;
        match action {
            Action::Open { target } => wait(opener(target), "couldn't open it"),
            Action::Shell { command } => wait(shell(command), "the command failed"),
            Action::Mode { .. } => Ok(()),
            _ => self.run(action),
        }
    }
}

impl ActionExecutor for SystemExecutor {
    fn run(&self, action: &Action) -> Result<(), String> {
        check(action)?;
        match action {
            Action::Keys { keys } => {
                let combo = parse_combo(keys)?;
                need_access()?;
                self.with_enigo(move |e| press(e, &combo))
            }
            Action::Mouse { mouse } => {
                need_access()?;
                let mouse = mouse.clone();
                self.with_enigo(move |e| match mouse.as_str() {
                    "click" => e.button(Button::Left, Direction::Click),
                    "right_click" => e.button(Button::Right, Direction::Click),
                    "middle_click" => e.button(Button::Middle, Direction::Click),
                    "double_click" => {
                        e.button(Button::Left, Direction::Click)?;
                        e.button(Button::Left, Direction::Click)
                    }
                    "scroll_up" => e.scroll(-SCROLL_LINES, Axis::Vertical),
                    _ => e.scroll(SCROLL_LINES, Axis::Vertical),
                })
            }
            Action::Open { target } => detach(opener(target)),
            Action::Shell { command } => detach(shell(command)),
            // Modes are handled by the engine and `Control`.
            Action::Mode { .. } => Ok(()),
        }
    }

    fn pointer(&self, op: PointerOp) {
        if !input_allowed() {
            return;
        }
        let _ = self.with_enigo(move |e| match op {
            PointerOp::Move(x, y) => e.move_mouse(x, y, Coordinate::Rel),
            PointerOp::Down => e.button(Button::Left, Direction::Press),
            PointerOp::Up => e.button(Button::Left, Direction::Release),
            PointerOp::Click => e.button(Button::Left, Direction::Click),
            PointerOp::Scroll(px) => smooth_scroll(e, px),
            PointerOp::Jump(dx, dy) => {
                let (w, h) = e.main_display()?;
                match jump_target(e.location()?, (dx, dy), w, h) {
                    Some((x, y)) => e.move_mouse(x, y, Coordinate::Abs),
                    None => Ok(()),
                }
            }
        });
    }
}

#[cfg(target_os = "macos")]
fn smooth_scroll(e: &mut Enigo, px: i32) -> enigo::InputResult<()> {
    e.smooth_scroll(px, Axis::Vertical)
}

/// Elsewhere only whole lines can be scrolled; the remainder waits for the next call.
#[cfg(not(target_os = "macos"))]
fn smooth_scroll(e: &mut Enigo, px: i32) -> enigo::InputResult<()> {
    use std::cell::Cell;
    thread_local!(static REM: Cell<i32> = const { Cell::new(0) });
    const LINE: i32 = 40;
    let total = REM.get() + px;
    REM.set(total % LINE);
    if total / LINE != 0 {
        e.scroll(total / LINE, Axis::Vertical)?;
    }
    Ok(())
}

fn need_access() -> Result<(), String> {
    if input_allowed() {
        Ok(())
    } else {
        Err("Mudra needs Accessibility access to control the keyboard and mouse".into())
    }
}

/// The OS opener for an app name, a path or a URL.
fn opener(target: &str) -> Command {
    let target = target.trim();
    let expanded = match target.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().map(|h| h.join(rest).to_string_lossy().into_owned()).unwrap_or(target.into()),
        None => target.to_string(),
    };
    let is_link = target.contains("://") || target.starts_with("mailto:");
    let is_path = std::path::Path::new(&expanded).exists();
    #[cfg(target_os = "macos")]
    {
        let mut c = Command::new("open");
        if !is_link && !is_path {
            // Anything else is taken as an app's name: "Safari", "Visual Studio Code".
            c.arg("-a");
        }
        c.arg(&expanded);
        c
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (is_link, is_path);
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", &expanded]);
        c
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (is_link, is_path);
        let mut c = Command::new("xdg-open");
        c.arg(&expanded);
        c
    }
}

fn shell(command: &str) -> Command {
    #[cfg(target_os = "windows")]
    let mut c = {
        let mut c = Command::new("cmd");
        c.args(["/C", command]);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut c = {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };
    if let Some(home) = dirs::home_dir() {
        c.current_dir(home);
    }
    c
}

/// Starts it with its error output collected by a thread, which ends when the process does.
fn start(mut c: Command) -> Result<(std::process::Child, std::sync::mpsc::Receiver<String>), String> {
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut stderr = child.stderr.take();
    std::thread::spawn(move || {
        let mut err = String::new();
        if let Some(s) = stderr.as_mut() {
            let _ = std::io::Read::read_to_string(s, &mut err);
        }
        let _ = tx.send(err);
    });
    Ok((child, rx))
}

/// Starts it without waiting; a thread reaps it and logs a failure.
fn detach(c: Command) -> Result<(), String> {
    let (mut child, err) = start(c)?;
    std::thread::spawn(move || {
        if let Ok(status) = child.wait() {
            if !status.success() {
                eprintln!("mudra: action exited with {status}: {}", err.recv().unwrap_or_default().trim());
            }
        }
    });
    Ok(())
}

/// Waits up to a few seconds; a failure comes back with what it printed. Still running after
/// that counts as working (a long command), and it carries on in the background.
fn wait(c: Command, what: &str) -> Result<(), String> {
    let (mut child, err) = start(c)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => {
                let err = err.recv_timeout(Duration::from_millis(500)).unwrap_or_default();
                let err = err.trim();
                return Err(match err.lines().last() {
                    Some(line) => line.to_string(),
                    None => format!("{what} ({status})"),
                });
            }
            None if Instant::now() > deadline => {
                std::thread::spawn(move || child.wait());
                return Ok(());
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn press(e: &mut Enigo, c: &Combo) -> enigo::InputResult<()> {
    for m in &c.mods {
        e.key(*m, Direction::Press)?;
    }
    let r = e.key(c.key, Direction::Click);
    // Always let go of the modifiers, even if the key failed.
    for m in c.mods.iter().rev() {
        e.key(*m, Direction::Release)?;
    }
    r
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

/// Whether the OS lets this app send keys (macOS: Privacy & Security → Accessibility).
pub fn input_allowed() -> bool {
    #[cfg(target_os = "macos")]
    return unsafe { AXIsProcessTrusted() };
    #[cfg(not(target_os = "macos"))]
    true
}

/// Asks for Accessibility access: the system prompt adds Mudra to the list, and the settings pane
/// opens where it can be switched on.
pub fn request_input_access(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(|| {
            // Creating Enigo with the prompt option shows the system dialog when access is missing.
            let _ = Enigo::new(&Settings { open_prompt_to_get_permissions: true, ..Settings::default() });
        });
        let _ = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        assert_eq!(parse_combo("ctrl+right").unwrap(), Combo { mods: vec![Key::Control], key: Key::RightArrow });
        assert_eq!(
            parse_combo("Cmd + Shift + 4").unwrap(),
            Combo { mods: vec![Key::Meta, Key::Shift], key: Key::Unicode('4') }
        );
        assert_eq!(parse_combo("play_pause").unwrap(), Combo { mods: vec![], key: Key::MediaPlayPause });
        assert_eq!(parse_combo("alt+f12").unwrap(), Combo { mods: vec![Key::Alt], key: Key::F12 });
        assert!(parse_combo("hyper+x").is_err());
        assert!(parse_combo("ctrl+nope").is_err());
        assert!(parse_combo("f13").is_err());
    }

    #[test]
    fn labels() {
        assert_eq!(label(&Action::Keys { keys: "ctrl+right".into() }), "⌃→");
        assert_eq!(label(&Action::Keys { keys: "volume_up".into() }), "Volume up");
        assert_eq!(label(&Action::Keys { keys: "cmd+shift+4".into() }), "⌘⇧4");
    }

    #[test]
    fn starter_mappings_all_check() {
        for m in crate::config::starter_mappings() {
            check(&m.action).unwrap();
        }
    }

    #[test]
    fn jumps_to_the_next_cell_centre() {
        // 2560×1440, cells of about 853×480.
        assert_eq!(jump_target((100, 100), (1, 0), 2560, 1440), Some((1280, 240)));
        assert_eq!(jump_target((1300, 700), (1, 1), 2560, 1440), Some((2133, 1200)));
        assert_eq!(jump_target((2500, 700), (1, 0), 2560, 1440), None);
        assert_eq!(jump_target((2500, 700), (-1, -1), 2560, 1440), Some((1280, 240)));
    }

    #[test]
    fn checks_and_labels_for_other_actions() {
        assert!(check(&Action::Mouse { mouse: "triple_click".into() }).is_err());
        assert!(check(&Action::Open { target: " ".into() }).is_err());
        assert!(check(&Action::Mode { mode: "fly".into() }).is_err());
        assert_eq!(label(&Action::Open { target: "/Applications/Safari.app".into() }), "Open Safari");
        assert_eq!(label(&Action::Open { target: "https://www.github.com/x/y".into() }), "Open github.com");
        assert_eq!(label(&Action::Mouse { mouse: "right_click".into() }), "Right-click");
    }
}
