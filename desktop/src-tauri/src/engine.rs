//! The mode state machine: disengaged ⇄ engaged, plus a pause that overrides both. It turns the
//! per-frame pose into events and knows nothing about cameras, threads or the OS, so every rule is
//! unit-tested here.
//!
//! - A pose only counts once it's held for `pose_hold` (the "stable" pose). A one-frame flicker to
//!   another pose or to no pose doesn't end it, so a held fist doesn't fire twice.
//! - Holding the engage pose for `engage_hold` toggles control. It then has to be let go before it
//!   can toggle again, so holding it longer doesn't flip control back.
//! - While engaged, a stable pose with a mapping fires it once it has been held for the rule's
//!   delay: `once` then waits out its cooldown, `repeat` fires again every interval while held.
//! - After a pose that fired is let go, other poses stay quiet for `release_gap`: opening a fist
//!   passes through thumbs-up-like shapes, and those mustn't fire.
//! - No hand for `auto_off` turns control off. Pausing turns it off and ignores everything.

use crate::config::Trigger;
use crate::gestures::Pose;
use crate::motion::Dir;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gesture {
    Pose(Pose),
    Swipe(Dir),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Runs an action.
    Fire,
    /// Enters cursor mode.
    Cursor,
    /// Scrolls while the pose is held (the hand's movement is handled outside). Entered from the
    /// dial, it lasts until the engage pose, and a pinch grabs the page.
    Scroll,
}

pub struct Rule {
    pub gesture: Gesture,
    pub kind: Kind,
    pub trigger: Trigger,
    pub interval: f64,
    pub cooldown: f64,
    /// Time the pose must be held before it first fires (at least `pose_hold`).
    pub delay: f64,
}

pub struct EngineConfig {
    pub engage_pose: Pose,
    pub engage_hold: f64,
    pub auto_off: f64,
    pub pose_hold: f64,
    /// Quiet time for other poses after a fired pose is let go.
    pub release_gap: f64,
    pub rules: Vec<Rule>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Off {
    Toggled,
    NoHand,
    Paused,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Event {
    Engaged,
    Disengaged(Off),
    /// Index into `EngineConfig::rules`.
    Fire(usize),
    /// Cursor mode started (true) or ended (false) while control stays on.
    Cursor(bool),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Snapshot {
    pub engaged: bool,
    pub paused: bool,
    /// In cursor mode: the hand moves the pointer and pinches click.
    pub cursor: bool,
    /// The scroll pose is held: the hand's movement scrolls.
    pub scrolling: bool,
    pub pose: Option<Pose>,
    /// 0..1 while the engage pose is being held towards a toggle; 0 otherwise.
    pub progress: f32,
}

pub struct Engine {
    cfg: EngineConfig,
    engaged: bool,
    paused: bool,
    cursor: bool,
    /// Scroll mode entered from the dial (rather than a held pose).
    scroll_mode: bool,
    raw: Option<Pose>,
    raw_since: f64,
    stable: Option<Pose>,
    stable_since: f64,
    /// The hand last moved fast at this time; the engage pose only counts while it's still.
    still_since: f64,
    /// The engage pose already toggled during this hold.
    latched: bool,
    /// The stable pose's mapping already fired (once) or its next repeat time (repeat).
    fired: bool,
    next_repeat: f64,
    last_fire: Vec<f64>,
    last_hand: f64,
    /// The pose that last fired (`None` after a swipe) and the last time it was still in view.
    fired_pose: Option<Pose>,
    fired_seen: f64,
}

impl Engine {
    pub fn new(cfg: EngineConfig) -> Self {
        let n = cfg.rules.len();
        Engine {
            cfg,
            engaged: false,
            paused: false,
            cursor: false,
            scroll_mode: false,
            raw: None,
            raw_since: 0.0,
            stable: None,
            stable_since: 0.0,
            still_since: f64::MIN,
            latched: false,
            fired: false,
            next_repeat: 0.0,
            last_fire: vec![f64::MIN; n],
            last_hand: 0.0,
            fired_pose: None,
            fired_seen: f64::MIN,
        }
    }

    /// New settings, keeping the current state (engaged, paused, what's held).
    pub fn reconfigure(&mut self, cfg: EngineConfig) {
        self.last_fire = vec![f64::MIN; cfg.rules.len()];
        self.cfg = cfg;
        // Cursor mode only stays if something can still start it.
        if !self.cfg.rules.iter().any(|r| r.kind == Kind::Cursor) {
            self.cursor = false;
        }
    }

    fn engage_since(&self) -> f64 {
        self.stable_since.max(self.still_since)
    }

    fn scroll_rule(&self) -> Option<&Rule> {
        let pose = self.stable?;
        self.cfg.rules.iter().find(|r| r.kind == Kind::Scroll && r.gesture == Gesture::Pose(pose))
    }

    pub fn snapshot(&self, t: f64) -> Snapshot {
        let holding = !self.paused && !self.latched && self.stable == Some(self.cfg.engage_pose);
        let progress = if holding { ((t - self.engage_since()) / self.cfg.engage_hold).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let scrolling = !self.paused
            && self.engaged
            && !self.cursor
            && (self.scroll_mode
                || self.raw == self.stable && self.scroll_rule().is_some_and(|r| t - self.stable_since >= r.delay));
        Snapshot { engaged: self.engaged, paused: self.paused, cursor: self.cursor, scrolling, pose: self.stable, progress }
    }

    pub fn set_paused(&mut self, paused: bool) -> Vec<Event> {
        self.paused = paused;
        let mut out = Vec::new();
        if paused && self.engaged {
            self.leave_cursor(&mut out);
            self.engaged = false;
            out.push(Event::Disengaged(Off::Paused));
        }
        // Whatever is held when the pause ends must be let go first.
        self.latched = self.stable == Some(self.cfg.engage_pose);
        self.fired = true;
        out
    }

    /// The hand moved fast: holding the engage pose starts counting again, so a swipe made with
    /// an open hand doesn't also toggle control.
    pub fn moved(&mut self, t: f64) {
        self.still_since = t;
    }

    /// Cursor or scroll mode, chosen on the dial. Like cursor mode from a pose, the engage pose
    /// leaves it.
    pub fn enter(&mut self, kind: Kind) -> Vec<Event> {
        let mut out = Vec::new();
        if self.paused || !self.engaged {
            return out;
        }
        match kind {
            Kind::Cursor if !self.cursor => {
                self.scroll_mode = false;
                self.cursor = true;
                out.push(Event::Cursor(true));
            }
            Kind::Scroll => {
                self.leave_cursor(&mut out);
                self.scroll_mode = true;
            }
            _ => {}
        }
        out
    }

    /// Scrolling was chosen on the dial, not by holding a pose.
    pub fn in_scroll_mode(&self) -> bool {
        self.scroll_mode
    }

    /// Also leaves scroll mode.
    fn leave_cursor(&mut self, out: &mut Vec<Event>) {
        self.scroll_mode = false;
        if self.cursor {
            self.cursor = false;
            out.push(Event::Cursor(false));
        }
    }

    /// A swipe was seen. It fires its mapping while control is on, outside cursor mode and
    /// scrolling.
    pub fn swipe(&mut self, dir: Dir, t: f64) -> Vec<Event> {
        let mut out = Vec::new();
        if self.paused || !self.engaged || self.cursor || self.snapshot(t).scrolling {
            return out;
        }
        // Whatever pose the hand was in while swiping shouldn't fire as well, and the open palm
        // that swiped starts its engage hold again.
        self.fired = true;
        self.still_since = t;
        let Some(i) = self.cfg.rules.iter().position(|r| r.gesture == Gesture::Swipe(dir)) else { return out };
        if t - self.last_fire[i] < self.cfg.rules[i].cooldown {
            return out;
        }
        self.last_fire[i] = t;
        self.fired_pose = None;
        self.fired_seen = t;
        out.push(Event::Fire(i));
        if self.cfg.rules[i].kind == Kind::Cursor {
            self.cursor = true;
            out.push(Event::Cursor(true));
        }
        out
    }

    /// One tracked frame: the pose read from it (`None` if no hand or no known pose) and whether a
    /// hand was in view. Also call it now and then with no hand when frames stop arriving, so
    /// auto-off still happens.
    pub fn update(&mut self, pose: Option<Pose>, hand: bool, t: f64) -> Vec<Event> {
        let mut out = Vec::new();
        if hand {
            self.last_hand = t;
        }
        if pose.is_some() && pose == self.fired_pose {
            self.fired_seen = t;
        }
        if pose != self.raw {
            self.raw = pose;
            self.raw_since = t;
        }
        if t - self.raw_since >= self.cfg.pose_hold && self.raw != self.stable {
            self.stable = self.raw;
            // Measured from when the pose first appeared, not from when it became stable.
            self.stable_since = self.raw_since;
            self.fired = false;
            if self.stable != Some(self.cfg.engage_pose) {
                self.latched = false;
            }
        }
        if self.paused {
            return out;
        }

        if self.engaged && t - self.last_hand >= self.cfg.auto_off {
            self.leave_cursor(&mut out);
            self.engaged = false;
            out.push(Event::Disengaged(Off::NoHand));
        }

        if self.stable == Some(self.cfg.engage_pose) {
            if !self.latched && t - self.engage_since() >= self.cfg.engage_hold {
                self.latched = true;
                // The palm first leaves cursor or scroll mode; held again, it turns control off.
                if self.cursor || self.scroll_mode {
                    self.leave_cursor(&mut out);
                } else {
                    self.engaged = !self.engaged;
                    out.push(if self.engaged { Event::Engaged } else { Event::Disengaged(Off::Toggled) });
                }
                // The pose that toggled control on shouldn't also fire its own mapping.
                self.fired = true;
            }
            return out;
        }

        // In cursor and scroll mode the hand drives the pointer or the page; poses don't fire.
        if self.cursor || self.scroll_mode {
            return out;
        }
        // The stable pose lags the hand by `pose_hold`; nothing fires once the pose is gone.
        let Some(pose) = self.stable.filter(|_| self.engaged && self.raw == self.stable) else { return out };
        let Some(i) = self.cfg.rules.iter().position(|r| r.gesture == Gesture::Pose(pose)) else { return out };
        let rule = &self.cfg.rules[i];
        if rule.kind == Kind::Scroll || t - self.stable_since < rule.delay {
            return out;
        }
        if self.fired_pose != Some(pose) && t - self.fired_seen < self.cfg.release_gap {
            return out;
        }
        match rule.trigger {
            Trigger::Once => {
                if !self.fired && t - self.last_fire[i] >= rule.cooldown {
                    self.fired = true;
                    self.last_fire[i] = t;
                    self.fired_pose = Some(pose);
                    self.fired_seen = t;
                    out.push(Event::Fire(i));
                    if rule.kind == Kind::Cursor {
                        self.cursor = true;
                        out.push(Event::Cursor(true));
                    }
                }
            }
            Trigger::Repeat => {
                if !self.fired {
                    self.fired = true;
                    self.next_repeat = t + rule.interval;
                    self.fired_pose = Some(pose);
                    self.fired_seen = t;
                    out.push(Event::Fire(i));
                } else if t >= self.next_repeat {
                    // Catch up from the schedule, not from now, so a late frame doesn't slow the rate.
                    self.next_repeat = (self.next_repeat + rule.interval).max(t - rule.interval);
                    out.push(Event::Fire(i));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::Dir;
    use Pose::*;

    fn rule(gesture: Gesture, kind: Kind, trigger: Trigger) -> Rule {
        Rule { gesture, kind, trigger, interval: 0.2, cooldown: 0.8, delay: 0.0 }
    }

    fn engine() -> Engine {
        Engine::new(EngineConfig {
            engage_pose: OpenPalm,
            engage_hold: 1.0,
            auto_off: 5.0,
            pose_hold: 0.3,
            release_gap: 0.0,
            rules: vec![
                rule(Gesture::Pose(Fist), Kind::Fire, Trigger::Once),
                rule(Gesture::Pose(ThumbsUp), Kind::Fire, Trigger::Repeat),
                rule(Gesture::Pose(Point), Kind::Cursor, Trigger::Once),
                rule(Gesture::Pose(Pinch), Kind::Scroll, Trigger::Once),
                rule(Gesture::Swipe(Dir::Left), Kind::Fire, Trigger::Once),
            ],
        })
    }

    /// Feeds `pose` at 30 fps from `from` to `to` seconds and collects the events.
    fn run(e: &mut Engine, pose: Option<Pose>, from: f64, to: f64) -> Vec<Event> {
        let mut out = Vec::new();
        let mut t = from;
        while t < to - 1e-9 {
            out.extend(e.update(pose, pose.is_some(), t));
            t += 1.0 / 30.0;
        }
        out
    }

    fn engaged() -> Engine {
        let mut e = engine();
        assert_eq!(run(&mut e, Some(OpenPalm), 0.0, 1.1), vec![Event::Engaged]);
        e
    }

    fn fires(ev: &[Event]) -> usize {
        ev.iter().filter(|e| matches!(e, Event::Fire(_))).count()
    }

    #[test]
    fn nothing_fires_while_disengaged() {
        let mut e = engine();
        assert!(run(&mut e, Some(Fist), 0.0, 3.0).is_empty());
        assert!(run(&mut e, Some(ThumbsUp), 3.0, 6.0).is_empty());
    }

    #[test]
    fn palm_held_one_second_engages() {
        let mut e = engine();
        assert!(run(&mut e, Some(OpenPalm), 0.0, 0.95).is_empty());
        assert!(e.snapshot(0.95).progress > 0.9);
        assert_eq!(run(&mut e, Some(OpenPalm), 0.95, 1.1), vec![Event::Engaged]);
        // Holding on doesn't toggle it back.
        assert!(run(&mut e, Some(OpenPalm), 1.1, 4.0).is_empty());
        assert_eq!(e.snapshot(4.0).progress, 0.0);
    }

    #[test]
    fn palm_again_disengages() {
        let mut e = engaged();
        run(&mut e, None, 1.1, 1.6);
        assert_eq!(run(&mut e, Some(OpenPalm), 1.6, 2.8), vec![Event::Disengaged(Off::Toggled)]);
    }

    #[test]
    fn brief_palm_does_not_toggle() {
        let mut e = engine();
        assert!(run(&mut e, Some(OpenPalm), 0.0, 0.6).is_empty());
        assert!(run(&mut e, None, 0.6, 1.5).is_empty());
        assert!(!e.snapshot(1.5).engaged);
    }

    #[test]
    fn fist_fires_once_per_hold() {
        let mut e = engaged();
        let ev = run(&mut e, Some(Fist), 1.1, 4.0);
        assert_eq!(ev, vec![Event::Fire(0)]);
    }

    #[test]
    fn fist_needs_the_hold_time() {
        let mut e = engaged();
        assert!(run(&mut e, Some(Fist), 1.1, 1.35).is_empty());
        assert!(run(&mut e, None, 1.35, 2.0).is_empty());
    }

    #[test]
    fn one_frame_flicker_does_not_refire() {
        let mut e = engaged();
        let mut ev = run(&mut e, Some(Fist), 1.1, 2.0);
        ev.extend(e.update(None, true, 2.0));
        ev.extend(e.update(Some(Point), true, 2.03));
        ev.extend(run(&mut e, Some(Fist), 2.06, 3.0));
        assert_eq!(fires(&ev), 1);
    }

    #[test]
    fn cooldown_spaces_out_once() {
        let mut e = engaged();
        let mut ev = run(&mut e, Some(Fist), 1.1, 1.5); // fires at ~1.4
        ev.extend(run(&mut e, None, 1.5, 1.85));
        ev.extend(run(&mut e, Some(Fist), 1.85, 2.2)); // stable again at ~2.15, inside the cooldown
        assert_eq!(fires(&ev), 1);
        ev.extend(run(&mut e, None, 2.2, 2.6));
        ev.extend(run(&mut e, Some(Fist), 2.6, 3.2));
        assert_eq!(fires(&ev), 2);
    }

    #[test]
    fn thumbs_up_repeats_about_ten_times_in_two_seconds() {
        let mut e = engaged();
        // Becomes stable at 1.4 (after the 0.3 s hold), then 2 s of holding.
        let n = fires(&run(&mut e, Some(ThumbsUp), 1.1, 3.4));
        assert!((10..=11).contains(&n), "{n} fires");
    }

    #[test]
    fn no_hand_turns_control_off() {
        let mut e = engaged();
        let mut t = 1.1;
        let mut ev = Vec::new();
        // Frames may stop altogether; occasional idle ticks still get there.
        while t < 7.0 {
            ev.extend(e.update(None, false, t));
            t += 0.25;
        }
        assert_eq!(ev, vec![Event::Disengaged(Off::NoHand)]);
    }

    #[test]
    fn a_hand_in_view_keeps_control_on() {
        let mut e = engaged();
        // In view, but no known pose.
        let mut t = 1.1;
        while t < 9.0 {
            assert!(e.update(None, true, t).is_empty());
            t += 0.1;
        }
        assert!(e.snapshot(t).engaged);
    }

    #[test]
    fn pause_stops_everything() {
        let mut e = engaged();
        assert_eq!(e.set_paused(true), vec![Event::Disengaged(Off::Paused)]);
        assert!(run(&mut e, Some(OpenPalm), 1.1, 3.0).is_empty());
        assert!(run(&mut e, Some(Fist), 3.0, 4.0).is_empty());
        assert!(e.set_paused(false).is_empty());
        // A palm still held from before the pause ends must be let go first.
        assert!(run(&mut e, Some(Fist), 4.0, 4.5).is_empty());
        assert_eq!(run(&mut e, Some(OpenPalm), 4.5, 5.7), vec![Event::Engaged]);
    }

    #[test]
    fn delay_holds_back_the_first_fire() {
        let mut e = engaged();
        e.cfg.rules[1].delay = 0.8;
        // Stable at 1.4, but the delay counts from 1.1: nothing before 1.9.
        assert_eq!(fires(&run(&mut e, Some(ThumbsUp), 1.1, 1.85)), 0);
        assert_eq!(fires(&run(&mut e, Some(ThumbsUp), 1.85, 1.95)), 1);
    }

    #[test]
    fn releasing_a_fist_through_thumbs_up_fires_nothing_more() {
        let mut e = engaged();
        e.cfg.release_gap = 0.7;
        assert_eq!(fires(&run(&mut e, Some(Fist), 1.1, 2.0)), 1);
        // Opening the hand: the thumb comes out first for half a second.
        assert_eq!(fires(&run(&mut e, Some(ThumbsUp), 2.0, 2.5)), 0);
        // A deliberate thumbs up after the quiet time still works.
        assert!(fires(&run(&mut e, Some(ThumbsUp), 2.5, 3.5)) > 0);
    }

    #[test]
    fn reconfigure_keeps_control_on() {
        let mut e = engaged();
        e.reconfigure(EngineConfig { engage_pose: OpenPalm, engage_hold: 2.0, auto_off: 5.0, pose_hold: 0.3, release_gap: 0.5, rules: vec![] });
        assert!(!e.snapshot(1.2).cursor);
        assert!(e.snapshot(1.2).engaged);
        assert!(run(&mut e, Some(Fist), 1.2, 2.0).is_empty());
    }

    #[test]
    fn the_engaging_palm_fires_nothing_on_release() {
        let mut e = engaged();
        // Dropping straight to a fist fires the fist (a new pose), once.
        assert_eq!(fires(&run(&mut e, Some(Fist), 1.1, 2.0)), 1);
    }

    #[test]
    fn point_enters_cursor_mode_and_a_palm_leaves_it() {
        let mut e = engaged();
        let ev = run(&mut e, Some(Point), 1.1, 1.6);
        assert_eq!(ev, vec![Event::Fire(2), Event::Cursor(true)]);
        // In cursor mode, poses don't fire.
        assert!(run(&mut e, Some(Fist), 1.6, 3.0).is_empty());
        assert!(e.snapshot(3.0).cursor);
        // The palm leaves cursor mode but keeps control on…
        assert_eq!(run(&mut e, Some(OpenPalm), 3.0, 4.2), vec![Event::Cursor(false)]);
        assert!(e.snapshot(4.2).engaged);
        // …and once let go and held again, turns control off.
        run(&mut e, None, 4.2, 4.6);
        assert_eq!(run(&mut e, Some(OpenPalm), 4.6, 5.8), vec![Event::Disengaged(Off::Toggled)]);
    }

    #[test]
    fn the_dial_starts_scroll_mode_and_a_palm_leaves_it() {
        let mut e = engaged();
        run(&mut e, Some(Fist), 1.5, 1.6);
        assert!(e.enter(Kind::Scroll).is_empty());
        assert!(e.snapshot(1.7).scrolling);
        // Poses don't fire while scrolling.
        assert!(run(&mut e, Some(Fist), 2.0, 3.0).is_empty());
        let out = run(&mut e, Some(OpenPalm), 3.0, 4.5);
        assert!(!e.snapshot(4.5).scrolling);
        assert!(e.snapshot(4.5).engaged, "{out:?}");
        // Cursor mode from the dial.
        assert_eq!(e.enter(Kind::Cursor), vec![Event::Cursor(true)]);
        assert!(e.snapshot(4.6).cursor);
    }

    #[test]
    fn the_dial_needs_control_on() {
        let mut e = engine();
        assert!(e.enter(Kind::Cursor).is_empty());
        assert!(!e.snapshot(0.0).cursor);
    }

    #[test]
    fn losing_the_hand_ends_cursor_mode_too() {
        let mut e = engaged();
        run(&mut e, Some(Point), 1.1, 1.6);
        let ev = run(&mut e, None, 1.6, 7.0);
        assert_eq!(ev, vec![Event::Cursor(false), Event::Disengaged(Off::NoHand)]);
    }

    #[test]
    fn pinch_scrolls_while_held_and_fires_nothing() {
        let mut e = engaged();
        assert!(run(&mut e, Some(Pinch), 1.1, 1.3).is_empty());
        assert!(!e.snapshot(1.3).scrolling);
        assert!(run(&mut e, Some(Pinch), 1.3, 2.5).is_empty());
        assert!(e.snapshot(2.5).scrolling);
        // Stops as soon as the pinch is gone, before the debounce catches up.
        e.update(None, true, 2.5);
        assert!(!e.snapshot(2.5).scrolling);
    }

    #[test]
    fn swipes_fire_only_while_on_and_respect_their_cooldown() {
        let mut e = engine();
        assert!(e.swipe(Dir::Left, 0.5).is_empty());
        let mut e = engaged();
        assert_eq!(e.swipe(Dir::Left, 1.2), vec![Event::Fire(4)]);
        assert!(e.swipe(Dir::Left, 1.5).is_empty());
        assert_eq!(e.swipe(Dir::Left, 2.1), vec![Event::Fire(4)]);
        // Unmapped direction.
        assert!(e.swipe(Dir::Up, 3.5).is_empty());
    }

    #[test]
    fn a_swipe_quiets_the_pose_it_was_made_with() {
        let mut e = engaged();
        run(&mut e, None, 1.1, 1.5);
        e.cfg.release_gap = 0.7;
        // A fist swept sideways: the swipe fires, the fist doesn't.
        let mut ev = run(&mut e, Some(Fist), 1.5, 1.75);
        ev.extend(e.swipe(Dir::Left, 1.75));
        ev.extend(run(&mut e, Some(Fist), 1.75, 2.4));
        assert_eq!(ev, vec![Event::Fire(4)]);
    }

    #[test]
    fn a_moving_palm_does_not_toggle() {
        let mut e = engine();
        let mut t = 0.0;
        while t < 2.0 {
            e.moved(t);
            assert!(e.update(Some(OpenPalm), true, t).is_empty());
            t += 1.0 / 30.0;
        }
        // Held still afterwards, it does.
        assert_eq!(run(&mut e, Some(OpenPalm), 2.0, 3.1), vec![Event::Engaged]);
    }
}
