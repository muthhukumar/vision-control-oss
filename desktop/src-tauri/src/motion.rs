//! Hand motion: swipes, the air-trackpad cursor, pinch scrolling and a steady pinch reading. All of
//! it is measured on the palm (the wrist and the four knuckles), which barely moves when the
//! fingers do, so pinching or curling a finger doesn't nudge the cursor.
//!
//! Distances are in palm lengths (wrist → middle knuckle), so a gesture means the same whether the
//! hand is near the camera or far from it. Directions are the person's own: the camera faces them,
//! so their left is the image's right.

use crate::tracking::smoothing::OneEuro;
use std::collections::VecDeque;

const WRIST: usize = 0;
const MIDDLE_MCP: usize = 9;
const PALM_POINTS: [usize; 5] = [0, 5, 9, 13, 17];
/// History kept for swipes and speed.
const HISTORY: f64 = 0.6;
/// A gap between frames longer than this starts motion over (the hand was lost for a moment).
const MAX_GAP: f64 = 0.25;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];

    pub fn id(self) -> &'static str {
        match self {
            Dir::Left => "swipe_left",
            Dir::Right => "swipe_right",
            Dir::Up => "swipe_up",
            Dir::Down => "swipe_down",
        }
    }

    pub fn from_id(id: &str) -> Option<Dir> {
        Dir::ALL.into_iter().find(|d| d.id() == id)
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f64,
    /// Palm centre in pixels, x flipped to the person's left/right.
    x: f32,
    y: f32,
}

/// The palm's recent path.
#[derive(Default)]
pub struct Motion {
    history: VecDeque<Sample>,
    /// Smoothed palm length in pixels.
    palm: f32,
    /// When the hand has been tracked without a break since.
    since: f64,
}

impl Motion {
    pub fn push(&mut self, t: f64, lm: &[[f32; 3]; 21]) {
        if self.history.back().is_some_and(|s| t - s.t > MAX_GAP) {
            self.reset();
        }
        let n = PALM_POINTS.len() as f32;
        let x = PALM_POINTS.iter().map(|&i| lm[i][0]).sum::<f32>() / n;
        let y = PALM_POINTS.iter().map(|&i| lm[i][1]).sum::<f32>() / n;
        let (dx, dy) = (lm[MIDDLE_MCP][0] - lm[WRIST][0], lm[MIDDLE_MCP][1] - lm[WRIST][1]);
        let palm = dx.hypot(dy).max(1.0);
        if self.history.is_empty() {
            self.palm = palm;
            self.since = t;
        } else {
            // The measured length shrinks when the hand tilts; smoothing keeps distances steady.
            self.palm += (palm - self.palm) * 0.15;
        }
        self.history.push_back(Sample { t, x: -x, y });
        while self.history.front().is_some_and(|s| t - s.t > HISTORY) {
            self.history.pop_front();
        }
    }

    pub fn reset(&mut self) {
        self.history.clear();
    }

    /// The latest palm position (pixels, person-oriented x) and palm length.
    pub fn latest(&self) -> Option<(f64, f32, f32, f32)> {
        self.history.back().map(|s| (s.t, s.x, s.y, self.palm))
    }

    /// Palm speed over about the last 100 ms, in palm lengths per second.
    pub fn speed(&self) -> f32 {
        let Some(last) = self.history.back() else { return 0.0 };
        let Some(first) = self.history.iter().find(|s| last.t - s.t <= 0.1) else { return 0.0 };
        let dt = (last.t - first.t) as f32;
        if dt < 0.03 {
            return 0.0;
        }
        (last.x - first.x).hypot(last.y - first.y) / self.palm / dt
    }
}

pub struct SwipeConfig {
    /// How far the palm must travel, in palm lengths…
    pub distance: f32,
    /// …within this many seconds.
    pub window: f64,
    /// Least time between two swipes; also keeps the hand's way back from counting.
    pub cooldown: f64,
}

/// The main direction must be this many times the other one.
const SWIPE_STRAIGHTNESS: f32 = 1.8;
/// The hand must have been in view this long before a swipe counts, so raising it into view
/// isn't a swipe up.
const SWIPE_SETTLE: f64 = 0.3;
/// A swipe starts from a hand that was nearly still for this long just before it: a deliberate
/// flick, not a hand that's already moving to somewhere else.
const SWIPE_CALM: f64 = 0.15;
/// "Nearly still", in palm lengths per second.
const SWIPE_CALM_SPEED: f32 = 1.2;

#[derive(Default)]
pub struct Swipes {
    last: Option<f64>,
}

impl Swipes {
    /// A swipe that just finished, if any. Clears the history it used.
    pub fn check(&mut self, m: &mut Motion, cfg: &SwipeConfig) -> Option<Dir> {
        let last = *m.history.back()?;
        if last.t - m.since < SWIPE_SETTLE || self.last.is_some_and(|l| last.t - l < cfg.cooldown) {
            return None;
        }
        let start = m.history.iter().find(|s| last.t - s.t <= cfg.window)?;
        let (dx, dy) = ((last.x - start.x) / m.palm, (last.y - start.y) / m.palm);
        // Before the stroke, the hand was calm (or only just in view, which SWIPE_SETTLE covers).
        let calm = m.history.iter().find(|s| start.t - s.t <= SWIPE_CALM).filter(|s| start.t - s.t > 0.05);
        if let Some(c) = calm {
            let v = (start.x - c.x).hypot(start.y - c.y) / m.palm / (start.t - c.t) as f32;
            if v > SWIPE_CALM_SPEED {
                return None;
            }
        }
        let dir = if dx.abs() >= cfg.distance && dx.abs() >= SWIPE_STRAIGHTNESS * dy.abs() {
            if dx < 0.0 {
                Dir::Left
            } else {
                Dir::Right
            }
        } else if dy.abs() >= cfg.distance && dy.abs() >= SWIPE_STRAIGHTNESS * dx.abs() {
            if dy < 0.0 {
                Dir::Up
            } else {
                Dir::Down
            }
        } else {
            return None;
        };
        self.last = Some(last.t);
        // Start afresh, so the rest of the same movement can't fire again.
        let keep = *m.history.back()?;
        m.history.clear();
        m.history.push_back(keep);
        Some(dir)
    }
}

/// Moves the cursor like a trackpad, driven by the index fingertip: by how much it moved, faster
/// for quicker moves (pointer acceleration), so slow moves are precise. Moving just the finger is
/// enough; moving the whole hand works too. With jumping on, a quick flick jumps the cursor one cell
/// of a grid over the screen instead, and slow moves then do the fine aiming.
#[derive(Default)]
pub struct Pointer {
    /// Raw recent fingertip positions, for spotting flicks.
    raw: VecDeque<(f64, f32, f32)>,
    /// After a flick, the cursor waits for the finger to settle (it often swings back).
    cooling: bool,
    calm_since: Option<f64>,
    /// Smooths the palm position for the pointer only: steadier than the overlay needs.
    filter: Option<(OneEuro, OneEuro)>,
    last: Option<(f64, f32, f32)>,
    /// Sub-pixel remainder carried to the next frame.
    rem: (f32, f32),
    /// Recent moves, to undo the drift that comes with starting a pinch.
    recent: VecDeque<(f64, i32, i32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Still,
    /// By this many screen points.
    Move(i32, i32),
    /// One grid cell in this direction (each -1, 0 or 1).
    Jump(i32, i32),
}

/// Screen points per palm length of fingertip travel, for slow and for fast moves, at speed 1.
/// Turning the wrist moves the fingertips only about half a palm length each way, so the gains
/// are high enough to cross a cell of the jump grid; slow moves still land on a 32 pt target.
const GAIN_SLOW: f32 = 350.0;
const GAIN_FAST: f32 = 1600.0;
/// A flick: the fingertip travels at least this far (palm lengths)…
const FLICK_DIST: f32 = 0.35;
/// …within this long…
const FLICK_WINDOW: f64 = 0.15;
/// …at this average speed (palm lengths/s).
const FLICK_SPEED: f32 = 2.5;
/// After a flick the cursor stays put until the finger is slower than this for `FLICK_SETTLE`.
const FLICK_REARM_SPEED: f32 = 1.0;
const FLICK_SETTLE: f64 = 0.12;
/// Of a diagonal flick, the smaller direction counts if it's at least this share of the larger.
const FLICK_DIAGONAL: f32 = 0.45;
/// Hand speeds (palm lengths/s) between which the gain ramps from slow to fast.
const SPEED_SLOW: f32 = 0.3;
const SPEED_FAST: f32 = 2.5;
/// Slower than this is hand tremor, not a move.
const DEAD_SPEED: f32 = 0.12;
/// Pointer smoothing (One Euro, in palm lengths): heavy when nearly still, light when moving.
const SMOOTH_MIN_CUTOFF: f32 = 1.0;
const SMOOTH_BETA: f32 = 3.0;

impl Pointer {
    fn smooth(&mut self, t: f64, x: f32, y: f32, palm: f32) -> (f32, f32) {
        if self.last.is_none_or(|l| t - l.0 > MAX_GAP) {
            self.filter = None;
        }
        let (fx, fy) = self.filter.get_or_insert_with(|| {
            (OneEuro::new(SMOOTH_MIN_CUTOFF, SMOOTH_BETA, 1.0), OneEuro::new(SMOOTH_MIN_CUTOFF, SMOOTH_BETA, 1.0))
        });
        (fx.filter(x, t, 1.0 / palm), fy.filter(y, t, 1.0 / palm))
    }

    /// Starts from here without moving: after the hand reappears, a clutch or a click.
    pub fn anchor(&mut self, t: f64, x: f32, y: f32, palm: f32) {
        let (x, y) = self.smooth(t, x, y, palm);
        self.last = Some((t, x, y));
        self.rem = (0.0, 0.0);
    }

    pub fn reset(&mut self) {
        self.filter = None;
        self.last = None;
        self.rem = (0.0, 0.0);
        self.recent.clear();
        self.raw.clear();
        self.cooling = false;
        self.calm_since = None;
    }

    /// Fingertip travel (palm lengths) over the last `span` seconds, and the time it took.
    fn travel(&self, span: f64, palm: f32) -> Option<(f32, f32, f32)> {
        let last = self.raw.back()?;
        let first = self.raw.iter().find(|r| last.0 - r.0 <= span)?;
        let dt = (last.0 - first.0) as f32;
        (dt > 0.02).then(|| ((last.1 - first.1) / palm, (last.2 - first.2) / palm, dt))
    }

    /// Where the cursor should go for the fingertip at (x, y) (pixels, person-oriented x).
    pub fn step(&mut self, t: f64, x: f32, y: f32, palm: f32, speed: f32, jump: bool) -> Step {
        if self.raw.back().is_some_and(|r| t - r.0 > MAX_GAP) {
            self.raw.clear();
        }
        self.raw.push_back((t, x, y));
        while self.raw.front().is_some_and(|r| t - r.0 > 0.3) {
            self.raw.pop_front();
        }
        if self.cooling {
            let calm = self.travel(0.1, palm).is_none_or(|(dx, dy, dt)| dx.hypot(dy) / dt < FLICK_REARM_SPEED);
            if !calm {
                self.calm_since = None;
            } else if t - *self.calm_since.get_or_insert(t) >= FLICK_SETTLE {
                self.cooling = false;
                self.calm_since = None;
            }
            self.anchor(t, x, y, palm);
            return Step::Still;
        }
        if jump {
            if let Some((dx, dy, dt)) = self.travel(FLICK_WINDOW, palm) {
                let d = dx.hypot(dy);
                if d >= FLICK_DIST && d / dt >= FLICK_SPEED {
                    let big = dx.abs().max(dy.abs());
                    let dir = |v: f32| if v.abs() >= FLICK_DIAGONAL * big { v.signum() as i32 } else { 0 };
                    self.cooling = true;
                    self.calm_since = None;
                    self.anchor(t, x, y, palm);
                    return Step::Jump(dir(dx), dir(dy));
                }
            }
            // Moving flick-fast but not a flick yet: hold the cursor until it's clear. If it turns
            // out not to be one, the next ordinary step catches up on the whole move.
            let n = self.raw.len();
            if n >= 2 {
                let (a, b) = (self.raw[n - 2], self.raw[n - 1]);
                let v = (b.1 - a.1).hypot(b.2 - a.2) / palm / (b.0 - a.0).max(1e-3) as f32;
                if v >= FLICK_SPEED && self.last.is_some_and(|l| t - l.0 < MAX_GAP) {
                    return Step::Still;
                }
            }
        }
        match self.track(t, x, y, palm, speed) {
            (0, 0) => Step::Still,
            (dx, dy) => Step::Move(dx, dy),
        }
    }

    /// Plain relative movement, in screen points.
    fn track(&mut self, t: f64, x: f32, y: f32, palm: f32, speed: f32) -> (i32, i32) {
        let Some((t0, x0, y0)) = self.last.filter(|l| t - l.0 <= MAX_GAP && t > l.0) else {
            self.anchor(t, x, y, palm);
            return (0, 0);
        };
        let (x, y) = self.smooth(t, x, y, palm);
        self.last = Some((t, x, y));
        let (dx, dy) = ((x - x0) / palm, (y - y0) / palm);
        let v = dx.hypot(dy) / (t - t0) as f32;
        if v < DEAD_SPEED {
            return (0, 0);
        }
        let s = ((v - SPEED_SLOW) / (SPEED_FAST - SPEED_SLOW)).clamp(0.0, 1.0);
        let gain = speed * (GAIN_SLOW + (GAIN_FAST - GAIN_SLOW) * s * s * (3.0 - 2.0 * s));
        let (fx, fy) = (dx * gain + self.rem.0, dy * gain + self.rem.1);
        let (mx, my) = (fx.trunc(), fy.trunc());
        self.rem = (fx - mx, fy - my);
        let out = (mx as i32, my as i32);
        if out != (0, 0) {
            self.recent.push_back((t, out.0, out.1));
            while self.recent.front().is_some_and(|r| t - r.0 > 0.5) {
                self.recent.pop_front();
            }
        }
        out
    }

    /// The move that undoes the last `span` seconds of movement.
    pub fn rewind(&mut self, t: f64, span: f64) -> (i32, i32) {
        let (mut x, mut y) = (0, 0);
        while self.recent.back().is_some_and(|r| t - r.0 <= span) {
            let r = self.recent.pop_back().unwrap();
            x -= r.1;
            y -= r.2;
        }
        (x, y)
    }
}

/// Scrolls by how far the hand moves up or down: the page follows the hand, like dragging it.
#[derive(Default)]
pub struct Scroller {
    last_y: Option<f32>,
    rem: f32,
}

/// Points scrolled per palm length at speed 1.
const SCROLL_GAIN: f32 = 900.0;

impl Scroller {
    pub fn reset(&mut self) {
        self.last_y = None;
        self.rem = 0.0;
    }

    /// Points to scroll; positive moves the page up (shows what's further down).
    pub fn step(&mut self, y: f32, palm: f32, speed: f32, reverse: bool) -> i32 {
        let Some(y0) = self.last_y.replace(y) else { return 0 };
        let mut d = -(y - y0) / palm * SCROLL_GAIN * speed;
        if reverse {
            d = -d;
        }
        let f = d + self.rem;
        let n = f.trunc();
        self.rem = f - n;
        n as i32
    }
}

/// A pinch that holds through the small wobble of a moving hand: it closes once the pose has read
/// as a pinch for a moment (one stray frame doesn't count), and opens only once the gap is clearly
/// wider for a moment.
#[derive(Default)]
pub struct PinchLatch {
    closed: bool,
    close_since: Option<f64>,
    open_since: Option<f64>,
}

/// It closes after reading as a pinch for this long (about two frames at 30 fps)…
const PINCH_CLOSE_TIME: f64 = 0.05;
/// …and opens at this many times the closing gap…
const PINCH_RELEASE: f32 = 1.4;
/// …held this long.
const PINCH_RELEASE_TIME: f64 = 0.06;

impl PinchLatch {
    pub fn update(&mut self, is_pinch: bool, gap: f32, threshold: f32, t: f64) -> bool {
        if !self.closed {
            self.open_since = None;
            if !is_pinch {
                self.close_since = None;
            } else if t - *self.close_since.get_or_insert(t) >= PINCH_CLOSE_TIME {
                self.closed = true;
                self.close_since = None;
            }
        } else if gap > threshold * PINCH_RELEASE {
            let since = *self.open_since.get_or_insert(t);
            if t - since >= PINCH_RELEASE_TIME {
                self.closed = false;
                self.open_since = None;
            }
        } else {
            self.open_since = None;
        }
        self.closed
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn reset(&mut self) {
        self.closed = false;
        self.close_since = None;
        self.open_since = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A palm 100 px long with its centre at (x, y), in image pixels.
    fn hand(x: f32, y: f32) -> [[f32; 3]; 21] {
        let mut lm = [[0.0f32; 3]; 21];
        let pts = [(0, 0.0, 60.0), (5, -30.0, -40.0), (9, 0.0, -40.0), (13, 25.0, -38.0), (17, 45.0, -30.0)];
        for (i, dx, dy) in pts {
            lm[i] = [x + dx, y + dy, 0.0];
        }
        // Wrist → middle knuckle is exactly 100 px.
        lm[0] = [x, y + 60.0, 0.0];
        lm[9] = [x, y - 40.0, 0.0];
        lm
    }

    const SWIPE: SwipeConfig = SwipeConfig { distance: 1.8, window: 0.35, cooldown: 0.7 };

    /// Moves the hand along `path(f)` for f in 0..1 over `dur` seconds from `t0`, at 30 fps,
    /// collecting swipes.
    fn drive(m: &mut Motion, s: &mut Swipes, t0: f64, dur: f64, path: impl Fn(f32) -> (f32, f32)) -> Vec<Dir> {
        let mut out = Vec::new();
        let n = (dur * 30.0).round() as usize;
        for i in 0..=n {
            let f = i as f32 / n.max(1) as f32;
            let (x, y) = path(f);
            m.push(t0 + i as f64 / 30.0, &hand(x, y));
            out.extend(s.check(m, &SWIPE));
        }
        out
    }

    #[test]
    fn quick_moves_are_swipes_in_the_persons_directions() {
        let mut m = Motion::default();
        let mut s = Swipes::default();
        drive(&mut m, &mut s, 0.0, 0.5, |_| (320.0, 240.0));
        // The image's x grows to the person's left.
        assert_eq!(drive(&mut m, &mut s, 0.5, 0.25, |f| (320.0 + 250.0 * f, 240.0)), vec![Dir::Left]);
        drive(&mut m, &mut s, 0.8, 1.0, |_| (570.0, 240.0));
        assert_eq!(drive(&mut m, &mut s, 1.8, 0.25, |f| (570.0 - 250.0 * f, 240.0)), vec![Dir::Right]);
        drive(&mut m, &mut s, 2.1, 1.0, |_| (320.0, 390.0));
        assert_eq!(drive(&mut m, &mut s, 3.1, 0.25, |f| (320.0, 390.0 - 250.0 * f)), vec![Dir::Up]);
    }

    #[test]
    fn slow_or_diagonal_moves_are_not_swipes() {
        let mut m = Motion::default();
        let mut s = Swipes::default();
        drive(&mut m, &mut s, 0.0, 0.5, |_| (320.0, 240.0));
        // The same distance over 1.5 s.
        assert!(drive(&mut m, &mut s, 0.5, 1.5, |f| (320.0 + 250.0 * f, 240.0)).is_empty());
        assert!(drive(&mut m, &mut s, 2.0, 0.25, |f| (570.0 - 150.0 * f, 240.0 + 150.0 * f)).is_empty());
    }

    #[test]
    fn the_way_back_does_not_swipe() {
        let mut m = Motion::default();
        let mut s = Swipes::default();
        drive(&mut m, &mut s, 0.0, 0.5, |_| (320.0, 240.0));
        let mut got = drive(&mut m, &mut s, 0.5, 0.25, |f| (320.0 + 250.0 * f, 240.0));
        got.extend(drive(&mut m, &mut s, 0.75, 0.3, |f| (570.0 - 250.0 * f, 240.0)));
        assert_eq!(got, vec![Dir::Left]);
    }

    #[test]
    fn raising_the_hand_into_view_is_not_a_swipe() {
        let mut m = Motion::default();
        let mut s = Swipes::default();
        assert!(drive(&mut m, &mut s, 0.0, 0.25, |f| (320.0, 450.0 - 250.0 * f)).is_empty());
    }

    #[test]
    fn distances_are_in_palm_lengths() {
        // Half the size, half the travel: still a swipe.
        let small = |x: f32, y: f32| hand(x, y).map(|p| [320.0 + (p[0] - 320.0) / 2.0, 240.0 + (p[1] - 240.0) / 2.0, 0.0]);
        let mut m = Motion::default();
        let mut s = Swipes::default();
        let mut got = Vec::new();
        for i in 0..=30 {
            let t = i as f64 / 30.0;
            let x = if t < 0.5 { 320.0 } else { 320.0 + 200.0 * ((t - 0.5) / 0.25).min(1.0) as f32 };
            m.push(t, &small(x, 240.0));
            got.extend(s.check(&mut m, &SWIPE));
        }
        assert_eq!(got, vec![Dir::Left]);
    }

    #[test]
    fn pointer_accelerates_and_ignores_tremor() {
        let mv = |s: Step| if let Step::Move(x, _) = s { x } else { 0 };
        // The same 0.6 palm length moved quickly (in 0.1 s) and slowly (in 1 s), then held still
        // until the smoothing settles. Jumping is off here.
        let total = |frames: usize| {
            let mut p = Pointer::default();
            let mut sum = 0;
            for i in 0..=frames + 30 {
                let x = 60.0 * (i.min(frames) as f32 / frames as f32);
                sum += mv(p.step(i as f64 / 30.0, x, 0.0, 100.0, 1.0, false));
            }
            sum
        };
        let (fast, slow) = (total(3), total(30));
        assert!(fast > 2 * slow, "fast {fast}, slow {slow}");
        // A slow, deliberate 0.6 palm move (most of a wrist turn) stays small enough to aim within
        // a grid cell: about 250 points.
        assert!((150..=320).contains(&slow), "slow {slow}");
        let mut r = Pointer::default();
        let mut moved = 0;
        for i in 0..60 {
            // Half a pixel of tremor on a 100 px palm.
            moved += mv(r.step(i as f64 / 30.0, (i % 2) as f32 * 0.5, (i % 3) as f32 * 0.5, 100.0, 1.0, true)).abs();
        }
        assert_eq!(moved, 0);
    }

    #[test]
    fn a_flick_jumps_once_then_slow_moves_aim() {
        let mut p = Pointer::default();
        let mut steps = Vec::new();
        let mut t = 0.0;
        let at = |p: &mut Pointer, x: f32, y: f32, t: &mut f64| {
            let s = p.step(*t, x, y, 100.0, 1.0, true);
            *t += 1.0 / 30.0;
            s
        };
        for _ in 0..10 {
            at(&mut p, 0.0, 0.0, &mut t);
        }
        // Flick right and a little up: 0.6 palm in 0.1 s, then swing back.
        for i in 1..=3 {
            steps.push(at(&mut p, 20.0 * i as f32, -6.0 * i as f32, &mut t));
        }
        for i in 1..=3 {
            steps.push(at(&mut p, 60.0 - 10.0 * i as f32, -18.0, &mut t));
        }
        let jumps: Vec<_> = steps.iter().filter(|s| matches!(s, Step::Jump(..))).collect();
        assert_eq!(jumps, vec![&Step::Jump(1, 0)]);
        assert!(!steps.iter().any(|s| matches!(s, Step::Move(..))), "{steps:?}");
        // Settled, then a slow move aims normally.
        for _ in 0..10 {
            at(&mut p, 30.0, -18.0, &mut t);
        }
        let mut moved = 0;
        for i in 1..=20 {
            if let Step::Move(x, _) = at(&mut p, 30.0 + i as f32, -18.0, &mut t) {
                moved += x;
            }
        }
        assert!(moved > 10, "{moved}");
    }

    #[test]
    fn a_diagonal_flick_jumps_diagonally() {
        let mut p = Pointer::default();
        for i in 0..10 {
            p.step(i as f64 / 30.0, 0.0, 0.0, 100.0, 1.0, true);
        }
        let mut got = Step::Still;
        for i in 1..=4 {
            let s = p.step((10 + i) as f64 / 30.0, -15.0 * i as f32, 15.0 * i as f32, 100.0, 1.0, true);
            if matches!(s, Step::Jump(..)) {
                got = s;
            }
        }
        assert_eq!(got, Step::Jump(-1, 1));
    }

    #[test]
    fn a_hand_already_moving_does_not_swipe() {
        let mut m = Motion::default();
        let mut s = Swipes::default();
        drive(&mut m, &mut s, 0.0, 0.5, |_| (100.0, 240.0));
        // Steady travel at about 2 palm lengths/s that speeds up into a swipe-sized stretch: a hand
        // moving across, not a flick from rest.
        let mut got = drive(&mut m, &mut s, 0.5, 0.4, |f| (100.0 + 80.0 * f, 240.0));
        got.extend(drive(&mut m, &mut s, 0.9, 0.25, |f| (180.0 + 260.0 * f, 240.0)));
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn rewind_undoes_recent_moves() {
        let mut p = Pointer::default();
        let mut total = (0, 0);
        for i in 0..10 {
            if let Step::Move(x, y) = p.step(i as f64 / 30.0, i as f32 * 5.0, 0.0, 100.0, 1.0, false) {
                total = (total.0 + x, total.1 + y);
            }
        }
        let last3: i32 = p.recent.iter().rev().take_while(|r| 9.0 / 30.0 - r.0 <= 0.07).map(|r| r.1).sum();
        assert_eq!(p.rewind(9.0 / 30.0, 0.07).0, -last3);
    }

    #[test]
    fn scroll_follows_the_hand() {
        let mut s = Scroller::default();
        s.step(300.0, 100.0, 1.0, false);
        // Hand up by half a palm: the page moves up, i.e. scrolls down.
        assert_eq!(s.step(250.0, 100.0, 1.0, false), 450);
        assert_eq!(s.step(300.0, 100.0, 1.0, true), 450);
    }

    #[test]
    fn pinch_latch_holds_through_wobble() {
        let mut l = PinchLatch::default();
        // One stray frame doesn't close it; two in a row do.
        assert!(!l.update(true, 0.2, 0.3, 0.0));
        assert!(!l.update(false, 0.5, 0.3, 0.03));
        assert!(!l.update(true, 0.2, 0.3, 0.06));
        assert!(l.update(true, 0.2, 0.3, 0.12));
        // The pose drops out and the gap wobbles above the threshold, but not far.
        assert!(l.update(false, 0.4, 0.3, 0.15));
        // Clearly open, but only for one frame.
        assert!(l.update(false, 0.6, 0.3, 0.18));
        assert!(l.update(false, 0.3, 0.3, 0.21));
        // Open for longer.
        assert!(l.update(false, 0.6, 0.3, 0.24));
        assert!(!l.update(false, 0.6, 0.3, 0.32));
        // A small gap alone doesn't close it: it needs the pinch pose.
        assert!(!l.update(false, 0.1, 0.3, 0.35));
        assert!(!l.update(false, 0.1, 0.3, 0.45));
    }
}
