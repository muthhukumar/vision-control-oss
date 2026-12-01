//! The gesture dial, after DropDial's drag-and-drop wheel: pinch and hold to open it, move the hand
//! towards one of eight slices, let go to run it. Letting go near the centre cancels. Choosing by
//! direction is far more reliable than telling nine poses apart, and nothing runs until the pinch
//! is let go over a lit slice.
//!
//! The dial opens the moment the pinch closes, but is only drawn once it has been held for
//! `SHOW_AFTER`: someone who knows where a slice is can pinch, flick and let go without waiting.
//! A slice set to repeat (volume) fires while it stays lit, as a held key would.
//!
//! Pure state, in palm lengths and seconds, so every rule is tested here. `Control` feeds it the
//! pinch point each frame.

use crate::tracking::smoothing::OneEuro;

pub const SLICES: usize = 8;

/// Drawn after the pinch has been held this long.
const SHOW_AFTER: f64 = 0.15;
/// A slice lights once the hand is this far from where the pinch started (palm lengths)…
const AIM_RADIUS: f32 = 0.35;
/// …and goes dark again back inside this.
const CENTRE_RADIUS: f32 = 0.25;
/// The lit slice holds until the hand is this many degrees past its edge, so it doesn't flicker
/// between two neighbours.
const STICKY_DEG: f32 = 8.0;
const SMOOTH_MIN_CUTOFF: f32 = 1.5;
const SMOOTH_BETA: f32 = 2.0;

/// How a slice fires.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fire {
    /// Once, when the pinch is let go over it.
    Release,
    /// After being lit for `delay`, then every `interval` while it stays lit. Let go before the
    /// first one, it fires once.
    Repeat { delay: f64, interval: f64 },
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum DialEvent {
    /// Run this slice.
    Fire(usize),
}

/// What the overlay draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialState {
    pub shown: bool,
    pub lit: Option<usize>,
    /// The hand from the dial's centre, in units of `AIM_RADIUS` (1 = on the inner edge of the
    /// slices), person-oriented with y down. Clamped to 2.
    pub aim: (f32, f32),
}

struct Active {
    since: f64,
    origin: (f32, f32),
    filter: (OneEuro, OneEuro),
    aim: (f32, f32),
    lit: Option<usize>,
    /// The lit slice repeated at least once (so letting go doesn't fire it again).
    repeated: bool,
    next_repeat: f64,
}

#[derive(Default)]
pub struct Dial {
    /// Per slice, clockwise from the top: `None` is an empty slice.
    slices: Vec<Option<Fire>>,
    active: Option<Active>,
}

/// The slice in the direction (dx, dy), with y down: 0 is up, 2 right, 4 down, 6 left.
pub fn slice_at(dx: f32, dy: f32) -> usize {
    let deg = dx.atan2(-dy).to_degrees().rem_euclid(360.0);
    ((deg / 45.0).round() as usize) % SLICES
}

/// Degrees between the direction (dx, dy) and the middle of slice `i`.
fn off_centre(dx: f32, dy: f32, i: usize) -> f32 {
    let deg = dx.atan2(-dy).to_degrees();
    let d = (deg - i as f32 * 45.0).rem_euclid(360.0);
    d.min(360.0 - d)
}

impl Dial {
    pub fn set_slices(&mut self, slices: Vec<Option<Fire>>) {
        self.slices = slices;
        self.slices.resize(SLICES, None);
    }

    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    /// The pinch closed with the pinch point at (x, y) (pixels, person-oriented).
    pub fn open(&mut self, t: f64, x: f32, y: f32) {
        let mut filter = (OneEuro::new(SMOOTH_MIN_CUTOFF, SMOOTH_BETA, 1.0), OneEuro::new(SMOOTH_MIN_CUTOFF, SMOOTH_BETA, 1.0));
        let origin = (filter.0.filter(x, t, 1.0), filter.1.filter(y, t, 1.0));
        self.active = Some(Active { since: t, origin, filter, aim: (0.0, 0.0), lit: None, repeated: false, next_repeat: 0.0 });
    }

    /// A frame with the pinch still held.
    pub fn update(&mut self, t: f64, x: f32, y: f32, palm: f32) -> Vec<DialEvent> {
        let mut out = Vec::new();
        let Some(a) = &mut self.active else { return out };
        let palm = palm.max(1e-3);
        let (sx, sy) = (a.filter.0.filter(x, t, 1.0 / palm), a.filter.1.filter(y, t, 1.0 / palm));
        let (dx, dy) = ((sx - a.origin.0) / palm, (sy - a.origin.1) / palm);
        a.aim = (dx, dy);
        let r = dx.hypot(dy);
        let lit = match a.lit {
            _ if r < CENTRE_RADIUS => None,
            None if r < AIM_RADIUS => None,
            Some(i) if off_centre(dx, dy, i) <= 22.5 + STICKY_DEG => Some(i),
            _ => Some(slice_at(dx, dy)),
        };
        if lit != a.lit {
            a.lit = lit;
            a.repeated = false;
            if let Some(Some(Fire::Repeat { delay, .. })) = lit.map(|i| self.slices[i]) {
                a.next_repeat = t + delay;
            }
        }
        if let Some(i) = a.lit {
            if let Some(Fire::Repeat { interval, .. }) = self.slices[i] {
                if t >= a.next_repeat {
                    a.repeated = true;
                    a.next_repeat = (a.next_repeat + interval).max(t);
                    out.push(DialEvent::Fire(i));
                }
            }
        }
        out
    }

    /// The pinch was let go: runs the lit slice, unless it already repeated.
    pub fn release(&mut self) -> Vec<DialEvent> {
        match self.active.take() {
            Some(Active { lit: Some(i), repeated: false, .. }) if self.slices[i].is_some() => vec![DialEvent::Fire(i)],
            _ => Vec::new(),
        }
    }

    /// Closes without running anything (hand lost, control off).
    pub fn cancel(&mut self) {
        self.active = None;
    }

    pub fn state(&self, t: f64) -> Option<DialState> {
        let a = self.active.as_ref()?;
        let c = |v: f32| (v / AIM_RADIUS).clamp(-2.0, 2.0);
        Some(DialState { shown: t - a.since >= SHOW_AFTER, lit: a.lit, aim: (c(a.aim.0), c(a.aim.1)) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALM: f32 = 100.0;
    const FPS: f64 = 30.0;

    fn dial() -> Dial {
        let mut d = Dial::default();
        let mut s = vec![Some(Fire::Release); SLICES];
        s[0] = Some(Fire::Repeat { delay: 0.4, interval: 0.2 });
        s[5] = None;
        d.set_slices(s);
        d
    }

    /// Opens at the origin, moves to (x, y) palm lengths over `secs`, holds for `hold` seconds.
    fn gesture(d: &mut Dial, x: f32, y: f32, secs: f64, hold: f64) -> (Vec<DialEvent>, f64) {
        d.open(0.0, 0.0, 0.0);
        let mut out = Vec::new();
        let n = (secs * FPS).ceil().max(1.0) as usize;
        let mut t = 0.0;
        for i in 1..=n + (hold * FPS) as usize {
            t = i as f64 / FPS;
            let k = (i.min(n) as f32) / n as f32;
            out.extend(d.update(t, x * k * PALM, y * k * PALM, PALM));
        }
        (out, t)
    }

    #[test]
    fn slices_go_clockwise_from_the_top() {
        assert_eq!(slice_at(0.0, -1.0), 0);
        assert_eq!(slice_at(1.0, -1.0), 1);
        assert_eq!(slice_at(1.0, 0.0), 2);
        assert_eq!(slice_at(0.0, 1.0), 4);
        assert_eq!(slice_at(-1.0, 0.0), 6);
        assert_eq!(slice_at(-1.0, -0.9), 7);
    }

    #[test]
    fn move_and_let_go_runs_the_slice() {
        let mut d = dial();
        let (ev, t) = gesture(&mut d, 0.8, 0.0, 0.3, 0.2);
        assert!(ev.is_empty());
        assert_eq!(d.state(t).unwrap().lit, Some(2));
        assert!(d.state(t).unwrap().shown);
        assert_eq!(d.release(), vec![DialEvent::Fire(2)]);
        assert!(!d.is_open());
    }

    #[test]
    fn letting_go_in_the_middle_cancels() {
        let mut d = dial();
        // A small wobble isn't a choice.
        gesture(&mut d, 0.2, 0.1, 0.3, 0.5);
        assert_eq!(d.release(), vec![]);
        // Nor is going out and coming back.
        let mut d = dial();
        gesture(&mut d, 0.8, 0.0, 0.3, 0.2);
        let mut t = 0.6;
        for _ in 0..20 {
            t += 1.0 / FPS;
            d.update(t, 0.0, 0.0, PALM);
        }
        assert_eq!(d.state(t).unwrap().lit, None);
        assert_eq!(d.release(), vec![]);
    }

    #[test]
    fn a_quick_flick_fires_before_the_dial_is_drawn() {
        let mut d = dial();
        d.open(0.0, 0.0, 0.0);
        let mut t = 0.0;
        for i in 1..=3 {
            t = i as f64 / FPS;
            d.update(t, 0.0, i as f32 * 0.3 * PALM, PALM);
        }
        assert!(!d.state(t).unwrap().shown);
        assert_eq!(d.release(), vec![DialEvent::Fire(4)]);
    }

    #[test]
    fn an_empty_slice_does_nothing() {
        let mut d = dial();
        gesture(&mut d, -0.6, 0.6, 0.3, 0.2);
        assert_eq!(d.release(), vec![]);
    }

    #[test]
    fn the_lit_slice_holds_near_its_edge() {
        let mut d = dial();
        gesture(&mut d, 0.8, 0.0, 0.3, 0.1);
        // 27° above the right-hand slice's middle: past its edge (22.5°), but within the margin.
        let a = 27f32.to_radians();
        let mut t = 0.5;
        for _ in 0..10 {
            t += 1.0 / FPS;
            d.update(t, 0.8 * a.cos() * PALM, -0.8 * a.sin() * PALM, PALM);
        }
        assert_eq!(d.state(t).unwrap().lit, Some(2));
    }

    #[test]
    fn a_repeat_slice_fires_while_held_and_not_again_on_release() {
        let mut d = dial();
        let (ev, _) = gesture(&mut d, 0.0, -0.8, 0.2, 1.0);
        // Lit at about 0.1 s; first at +0.4, then every 0.2 s until 1.2 s: 4 times.
        assert_eq!(ev.len(), 4, "{ev:?}");
        assert!(ev.iter().all(|e| *e == DialEvent::Fire(0)));
        assert_eq!(d.release(), vec![]);
        // A quick one fires once, on release.
        let mut d = dial();
        let (ev, _) = gesture(&mut d, 0.0, -0.8, 0.15, 0.1);
        assert!(ev.is_empty());
        assert_eq!(d.release(), vec![DialEvent::Fire(0)]);
    }

    #[test]
    fn distances_are_in_palm_lengths() {
        // A far-away (small) hand moving the same number of palm lengths picks the same slice.
        let mut d = dial();
        d.open(0.0, 0.0, 0.0);
        let mut t = 0.0;
        for i in 1..=10 {
            t = i as f64 / FPS;
            d.update(t, i as f32 * 0.08 * 40.0, 0.0, 40.0);
        }
        assert_eq!(d.state(t).unwrap().lit, Some(2));
        assert!(d.state(t).unwrap().aim.0 > 1.0);
    }
}
