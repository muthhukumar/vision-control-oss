//! Built-in poses from the 21 landmarks, by rules on finger extension (see SPEC: explainable, no
//! training). Each finger is read as extended, half or curled from its own joint angle and how far
//! its tip reaches from the wrist, both rotation-invariant, so a pose reads the same whichever way
//! the hand is turned. Only the direction checks (thumbs up/down, open palm pointing up) use the
//! image's "up". Every threshold is in `Tuning`, which the app's Tune panel edits live.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pose {
    OpenPalm,
    Fist,
    Pinch,
    Point,
    Peace,
    Three,
    ThumbsUp,
    ThumbsDown,
    /// All five fingertips curved towards one point, as if holding a ball.
    Grip,
}

impl Pose {
    pub const ALL: [Pose; 9] = [
        Pose::OpenPalm,
        Pose::Fist,
        Pose::Pinch,
        Pose::Point,
        Pose::Peace,
        Pose::Three,
        Pose::ThumbsUp,
        Pose::ThumbsDown,
        Pose::Grip,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Pose::OpenPalm => "open_palm",
            Pose::Fist => "fist",
            Pose::Pinch => "pinch",
            Pose::Point => "point",
            Pose::Peace => "peace",
            Pose::Three => "three",
            Pose::ThumbsUp => "thumbs_up",
            Pose::ThumbsDown => "thumbs_down",
            Pose::Grip => "grip",
        }
    }

    pub fn from_id(id: &str) -> Option<Pose> {
        Pose::ALL.into_iter().find(|p| p.id() == id)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Finger {
    Extended,
    Half,
    Curled,
}

/// Recognition thresholds, stored in `config.json` under `gestures.tuning`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Tuning {
    /// A finger counts as extended when its knuckle–middle joint–tip angle is above this (180° = straight).
    pub extended_bend: f32,
    /// …and as curled when it's below this.
    pub curled_bend: f32,
    /// Thumb and index tips closer than this, in palm lengths (wrist → middle knuckle), is a pinch.
    pub pinch_gap: f32,
    /// Thumbs up/down: how far the thumb may lean from straight up or down, in degrees.
    pub thumb_tolerance: f32,
    /// Open palm only counts with the fingers pointing up (a hand resting at your side doesn't).
    pub palm_up_only: bool,
    /// …within this many degrees of straight up.
    pub palm_up_tolerance: f32,
    /// Open palm only counts with the palm, not the back of the hand, towards the camera.
    pub palm_facing_only: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            extended_bend: 150.0,
            curled_bend: 110.0,
            pinch_gap: 0.2,
            thumb_tolerance: 60.0,
            palm_up_only: true,
            palm_up_tolerance: 50.0,
            palm_facing_only: false,
        }
    }
}

/// The raw measurements behind a reading, shown live in the Tune panel.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Metrics {
    /// Wrist → middle knuckle, in degrees from straight up on screen; negative leans left.
    pub hand_angle: f32,
    /// Thumb knuckle → tip, in degrees from straight up (0) to straight down (180).
    pub thumb_angle: f32,
    /// Thumb tip to index tip, in palm lengths.
    pub pinch_gap: f32,
    /// The palm (not the back of the hand) faces the camera.
    pub palm_facing: bool,
    /// Thumb to pinky, degrees (180 = straight).
    pub bends: [f32; 5],
}

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    /// Thumb, index, middle, ring, pinky.
    pub fingers: [Finger; 5],
    pub pose: Option<Pose>,
    pub metrics: Metrics,
}

const WRIST: usize = 0;
const THUMB_MCP: usize = 2;
const THUMB_TIP: usize = 4;
const INDEX_MCP: usize = 5;
const INDEX_TIP: usize = 8;
const MIDDLE_MCP: usize = 9;
const PINKY_MCP: usize = 17;

/// A pinch also needs the index tip out in front (in palm lengths from the wrist), not folded into
/// the palm as in a fist. This, not the finger states, tells them apart: in a pinch from a pointing
/// or gripping hand the index and thumb are bent as much as in a fist (about 1.2 against 0.8).
const PINCH_REACH: f32 = 1.0;
/// Ball grip: at least three fingertips this far from the wrist (in palm lengths), so curved out
/// in front rather than folded into the palm as in a fist…
const GRIP_REACH: f32 = 1.0;
/// …and the thumb tip opposite them, within this of the fingertips' centre, rather than out to the
/// side as in a relaxed hand.
const GRIP_THUMB: f32 = 1.0;

/// Where the fingertips meet: the centre of all five tips. In a ball grip it's the middle of the
/// ball, and rotating the wrist sweeps it around, so it's what the cursor follows.
pub fn fingertip_centre(lm: &[[f32; 3]; 21]) -> [f32; 3] {
    centre(&[lm[4], lm[8], lm[12], lm[16], lm[20]])
}

fn centre(p: &[[f32; 3]]) -> [f32; 3] {
    let n = p.len() as f32;
    let s = p.iter().fold([0.0; 3], |a, q| [a[0] + q[0], a[1] + q[1], a[2] + q[2]]);
    [s[0] / n, s[1] / n, s[2] / n]
}

/// Reads a hand from landmarks in pixels (x, y, and z on the x scale), as the camera sees it (not
/// mirrored). `right` is the person's actual hand, from the landmark model.
pub fn read(lm: &[[f32; 3]; 21], right: bool, t: &Tuning) -> Reading {
    let palm = dist(lm[WRIST], lm[MIDDLE_MCP]).max(1e-3);
    let hand = sub(lm[MIDDLE_MCP], lm[WRIST]);
    let thumb_v = sub(lm[THUMB_TIP], lm[THUMB_MCP]);
    // Seen from the front, a right palm has the thumb on the image's right (the person's left), so
    // wrist → index knuckle → pinky knuckle turns one way; the back of the hand turns the other.
    let (vi, vp) = (sub(lm[INDEX_MCP], lm[WRIST]), sub(lm[PINKY_MCP], lm[WRIST]));
    let cross = vi[0] * vp[1] - vi[1] * vp[0];
    let metrics = Metrics {
        hand_angle: hand[0].atan2(-hand[1]).to_degrees(),
        thumb_angle: (-thumb_v[1] / thumb_v[0].hypot(thumb_v[1]).max(1e-3)).clamp(-1.0, 1.0).acos().to_degrees(),
        pinch_gap: dist(lm[THUMB_TIP], lm[INDEX_TIP]) / palm,
        palm_facing: if right { cross < 0.0 } else { cross > 0.0 },
        bends: [
            angle(lm[THUMB_MCP], lm[3], lm[THUMB_TIP]),
            angle(lm[5], lm[6], lm[8]),
            angle(lm[9], lm[10], lm[12]),
            angle(lm[13], lm[14], lm[16]),
            angle(lm[17], lm[18], lm[20]),
        ],
    };
    let fingers = [thumb(lm, t), finger(lm, 5, t), finger(lm, 9, t), finger(lm, 13, t), finger(lm, 17, t)];
    Reading { fingers, pose: pose(lm, &fingers, &metrics, t), metrics }
}

fn pose(lm: &[[f32; 3]; 21], f: &[Finger; 5], m: &Metrics, t: &Tuning) -> Option<Pose> {
    use Finger::*;
    let palm = dist(lm[WRIST], lm[MIDDLE_MCP]).max(1e-3);
    let [thumb, index, middle, ring, pinky] = *f;
    // In a fist the tucked thumb often lies right by the curled index tip; the reach tells them apart.
    if m.pinch_gap < t.pinch_gap && dist(lm[WRIST], lm[INDEX_TIP]) > PINCH_REACH * palm {
        return Some(Pose::Pinch);
    }
    if is_grip(lm, f, palm) {
        return Some(Pose::Grip);
    }
    let ext = |x: Finger| x == Extended;
    match (ext(index), ext(middle), ext(ring), ext(pinky)) {
        (true, true, true, true) if thumb != Curled => {
            let up = !t.palm_up_only || m.hand_angle.abs() <= t.palm_up_tolerance;
            let facing = !t.palm_facing_only || m.palm_facing;
            return (up && facing).then_some(Pose::OpenPalm);
        }
        (true, true, true, false) => return Some(Pose::Three),
        (true, true, false, false) => return Some(Pose::Peace),
        (true, false, false, false) => return Some(Pose::Point),
        (false, false, false, false) => {}
        _ => return None,
    }
    // All four fingers folded. A half-bent one is allowed, but most must be properly curled, so a
    // relaxed, half-open hand isn't read as a fist.
    if f[1..].iter().filter(|&&x| x == Curled).count() < 3 {
        return None;
    }
    match thumb {
        Extended if m.thumb_angle <= t.thumb_tolerance => Some(Pose::ThumbsUp),
        Extended if m.thumb_angle >= 180.0 - t.thumb_tolerance => Some(Pose::ThumbsDown),
        Extended => None,
        _ => Some(Pose::Fist),
    }
}

/// Fingers curved but none straight, their tips out in front of the palm, and the thumb across
/// from them. Checked after the pinch, so the thumb meeting the index is a pinch, not a grip.
fn is_grip(lm: &[[f32; 3]; 21], f: &[Finger; 5], palm: f32) -> bool {
    let tips = [lm[8], lm[12], lm[16], lm[20]];
    if f[1..].contains(&Finger::Extended) {
        return false;
    }
    let out = tips.iter().filter(|&&tip| dist(lm[WRIST], tip) > GRIP_REACH * palm).count();
    out >= 3 && dist(lm[THUMB_TIP], centre(&tips)) < GRIP_THUMB * palm
}

/// Index to pinky, from the MCP (knuckle) index of the finger.
fn finger(lm: &[[f32; 3]; 21], mcp: usize, t: &Tuning) -> Finger {
    let (m, p, tip) = (lm[mcp], lm[mcp + 1], lm[mcp + 3]);
    // 180° when the finger is straight; the tip-to-wrist ratio separates a straight finger
    // pointing out from one folded flat against the palm.
    let bend = angle(m, p, tip);
    let reach = dist(lm[WRIST], tip) / dist(lm[WRIST], p).max(1e-3);
    if bend > t.extended_bend && reach > 1.1 {
        Finger::Extended
    } else if bend < t.curled_bend || reach < 1.0 {
        Finger::Curled
    } else {
        Finger::Half
    }
}

/// The thumb bends sideways across the palm, so it's judged by how far its tip sits from the
/// pinky's knuckle compared with its own knuckle.
fn thumb(lm: &[[f32; 3]; 21], t: &Tuning) -> Finger {
    let out = dist(lm[THUMB_TIP], lm[PINKY_MCP]) / dist(lm[THUMB_MCP], lm[PINKY_MCP]).max(1e-3);
    let bend = angle(lm[THUMB_MCP], lm[3], lm[THUMB_TIP]);
    if out > 1.15 && bend > t.extended_bend - 20.0 {
        Finger::Extended
    } else if out < 0.95 {
        Finger::Curled
    } else {
        Finger::Half
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Angle at `b` between `a` and `c`, in degrees.
fn angle(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let (u, v) = (sub(a, b), sub(c, b));
    let dot = u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let n = (dist(a, b) * dist(c, b)).max(1e-6);
    (dot / n).clamp(-1.0, 1.0).acos().to_degrees()
}

#[cfg(test)]
pub mod fixtures {
    //! Synthetic hands: a right hand, palm to the camera, wrist at the origin and fingers up (−y),
    //! built from joint angles, then turned and placed in a 640×480 frame. Curling bends the
    //! fingers towards the camera (−z), as a real hand closing would.

    /// Knuckles in palm lengths (wrist → middle knuckle ≈ 0.58), as in MediaPipe's layout.
    const MCP: [[f32; 2]; 4] = [[-0.18, -0.55], [0.0, -0.58], [0.17, -0.54], [0.32, -0.47]];
    const SEG: [[f32; 3]; 4] = [[0.25, 0.15, 0.13], [0.28, 0.17, 0.14], [0.26, 0.16, 0.13], [0.2, 0.12, 0.11]];
    const SPREAD: [f32; 4] = [-0.12, 0.0, 0.1, 0.22];

    pub const STRAIGHT: [f32; 3] = [0.0, 0.0, 0.0];
    pub const CURLED: [f32; 3] = [75.0, 100.0, 60.0];

    pub struct Hand {
        /// Flexion at MCP, PIP and DIP for index..pinky, in degrees.
        pub fingers: [[f32; 3]; 4],
        pub thumb: Thumb,
    }

    pub enum Thumb {
        Out,
        /// Folded across the palm, as in a fist.
        Tucked,
        /// The tip meets the index tip.
        Pinch,
        /// Opposite the fingertips, below them, as round a ball.
        Grip,
    }

    fn finger_points(i: usize, flex: [f32; 3]) -> [[f32; 3]; 4] {
        let mut p = [MCP[i][0], MCP[i][1], 0.0];
        let mut out = [p; 4];
        let mut phi = 0.0f32;
        for j in 0..3 {
            phi += flex[j].to_radians();
            let s = SPREAD[i];
            let d = [s.sin() * phi.cos(), -s.cos() * phi.cos(), -phi.sin()];
            p = [p[0] + d[0] * SEG[i][j], p[1] + d[1] * SEG[i][j], p[2] + d[2] * SEG[i][j]];
            out[j + 1] = p;
        }
        out
    }

    impl Hand {
        pub fn new(flex: [[f32; 3]; 4], thumb: Thumb) -> Self {
            Hand { fingers: flex, thumb }
        }

        /// Unit-space points before placement.
        fn points(&self) -> [[f32; 3]; 21] {
            let mut lm = [[0.0f32; 3]; 21];
            for i in 0..4 {
                let f = finger_points(i, self.fingers[i]);
                lm[5 + i * 4..9 + i * 4].copy_from_slice(&f);
            }
            let cmc = [-0.25, -0.1, 0.0];
            lm[1] = cmc;
            let chain = |dirs: [[f32; 3]; 3], lens: [f32; 3]| {
                let mut p = cmc;
                let mut out = [[0.0; 3]; 3];
                for j in 0..3 {
                    let d = dirs[j];
                    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    p = [p[0] + d[0] / n * lens[j], p[1] + d[1] / n * lens[j], p[2] + d[2] / n * lens[j]];
                    out[j] = p;
                }
                out
            };
            let t = match self.thumb {
                Thumb::Out => chain([[-0.75, -0.65, 0.0], [-0.65, -0.75, 0.0], [-0.6, -0.8, 0.0]], [0.22, 0.18, 0.15]),
                Thumb::Tucked => chain([[-0.2, -0.9, -0.4], [0.5, -0.5, -0.7], [0.9, 0.1, -0.4]], [0.2, 0.17, 0.15]),
                Thumb::Pinch => {
                    // Bend out from the knuckle, then reach the index tip.
                    let tip = lm[8];
                    let mcp = [cmc[0] - 0.12, cmc[1] - 0.14, -0.05];
                    let ip = [(mcp[0] + tip[0]) / 2.0 - 0.05, (mcp[1] + tip[1]) / 2.0, (mcp[2] + tip[2]) / 2.0];
                    [mcp, ip, [tip[0] - 0.02, tip[1] + 0.03, tip[2]]]
                }
                Thumb::Grip => {
                    let c = (0..4).map(|i| lm[8 + i * 4]).fold([0.0; 3], |a, q| [a[0] + q[0] / 4.0, a[1] + q[1] / 4.0, a[2] + q[2] / 4.0]);
                    let tip = [c[0] - 0.1, c[1] + 0.3, c[2]];
                    let mcp = [cmc[0] - 0.05, cmc[1] - 0.12, -0.12];
                    let ip = [(mcp[0] + tip[0]) / 2.0 - 0.04, (mcp[1] + tip[1]) / 2.0, (mcp[2] + tip[2]) / 2.0];
                    [mcp, ip, tip]
                }
            };
            lm[2..5].copy_from_slice(&t);
            lm
        }

        /// Turned `roll` degrees in the image plane, `yaw` around the vertical and `pitch` around
        /// the horizontal axis, 220 px per palm length, wrist near the frame's centre.
        pub fn place(&self, roll: f32, yaw: f32, pitch: f32) -> [[f32; 3]; 21] {
            let (r, y, p) = (roll.to_radians(), yaw.to_radians(), pitch.to_radians());
            self.points().map(|[x0, y0, z0]| {
                // pitch (x axis), then yaw (y axis), then roll (z axis)
                let (y1, z1) = (y0 * p.cos() - z0 * p.sin(), y0 * p.sin() + z0 * p.cos());
                let (x2, z2) = (x0 * y.cos() + z1 * y.sin(), -x0 * y.sin() + z1 * y.cos());
                let (x3, y3) = (x2 * r.cos() - y1 * r.sin(), x2 * r.sin() + y1 * r.cos());
                [320.0 + x3 * 220.0, 300.0 + y3 * 220.0, z2 * 220.0]
            })
        }
    }

    pub fn open_palm() -> Hand {
        Hand::new([STRAIGHT; 4], Thumb::Out)
    }
    pub fn fist() -> Hand {
        Hand::new([CURLED; 4], Thumb::Tucked)
    }
    pub fn point() -> Hand {
        Hand::new([STRAIGHT, CURLED, CURLED, CURLED], Thumb::Tucked)
    }
    pub fn peace() -> Hand {
        Hand::new([STRAIGHT, STRAIGHT, CURLED, CURLED], Thumb::Tucked)
    }
    pub fn three() -> Hand {
        Hand::new([STRAIGHT, STRAIGHT, STRAIGHT, CURLED], Thumb::Tucked)
    }
    pub fn thumb_out() -> Hand {
        Hand::new([CURLED; 4], Thumb::Out)
    }
    pub fn grip() -> Hand {
        Hand::new([[45.0, 45.0, 20.0], [40.0, 45.0, 20.0], [40.0, 45.0, 20.0], [45.0, 45.0, 20.0]], Thumb::Grip)
    }
    pub fn pinch() -> Hand {
        Hand::new([[35.0, 45.0, 25.0], [10.0, 15.0, 10.0], [10.0, 15.0, 10.0], [10.0, 15.0, 10.0]], Thumb::Pinch)
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    fn check(hand: Hand, want: Option<Pose>, rolls: &[f32]) {
        for &roll in rolls {
            for (yaw, pitch) in [(0.0, 0.0), (25.0, 0.0), (-25.0, 0.0), (0.0, 20.0), (0.0, -20.0)] {
                let r = read(&hand.place(roll, yaw, pitch), false, &Tuning::default());
                assert_eq!(r.pose, want, "roll {roll} yaw {yaw} pitch {pitch}: fingers {:?}", r.fingers);
            }
        }
    }

    const ROLLS: [f32; 5] = [-45.0, -20.0, 0.0, 20.0, 45.0];

    #[test]
    fn open_palm_reads_at_any_angle() {
        check(open_palm(), Some(Pose::OpenPalm), &ROLLS);
    }

    #[test]
    fn fist_reads_at_any_angle() {
        check(fist(), Some(Pose::Fist), &[-90.0, -45.0, 0.0, 45.0, 90.0]);
    }

    #[test]
    fn counting_poses() {
        check(point(), Some(Pose::Point), &ROLLS);
        check(peace(), Some(Pose::Peace), &ROLLS);
        check(three(), Some(Pose::Three), &ROLLS);
    }

    #[test]
    fn pinch_reads() {
        check(pinch(), Some(Pose::Pinch), &ROLLS);
    }

    #[test]
    fn thumbs_up_and_down_follow_the_screen() {
        // The built thumb points up-left at about 40° from vertical; turning the hand by 40° makes
        // it point straight up, and by −140° straight down.
        check(thumb_out(), Some(Pose::ThumbsUp), &[0.0, 20.0, 40.0, 60.0, 80.0]);
        check(thumb_out(), Some(Pose::ThumbsDown), &[-170.0, -140.0, -110.0]);
        // Sideways is neither.
        check(thumb_out(), None, &[-60.0, 130.0]);
    }

    #[test]
    fn half_open_hand_is_no_pose() {
        let relaxed = Hand::new([[30.0, 40.0, 20.0]; 4], Thumb::Out);
        let r = read(&relaxed.place(0.0, 0.0, 0.0), false, &Tuning::default());
        assert_eq!(r.pose, None, "{:?}", r.fingers);
    }

    #[test]
    fn open_hand_pointing_down_is_not_a_palm() {
        let t = Tuning::default();
        // Resting at your side: fingers down.
        assert_eq!(read(&open_palm().place(180.0, 0.0, 0.0), false, &t).pose, None);
        assert_eq!(read(&open_palm().place(120.0, 0.0, 0.0), false, &t).pose, None);
        let any = Tuning { palm_up_only: false, ..t };
        assert_eq!(read(&open_palm().place(180.0, 0.0, 0.0), false, &any).pose, Some(Pose::OpenPalm));
    }

    #[test]
    fn palm_facing_follows_handedness() {
        // The fixture has the thumb on the image's left: a left palm, or the back of a right hand.
        let lm = open_palm().place(0.0, 0.0, 0.0);
        assert!(read(&lm, false, &Tuning::default()).metrics.palm_facing);
        assert!(!read(&lm, true, &Tuning::default()).metrics.palm_facing);
        let strict = Tuning { palm_facing_only: true, ..Tuning::default() };
        assert_eq!(read(&lm, true, &strict).pose, None);
        assert_eq!(read(&lm, false, &strict).pose, Some(Pose::OpenPalm));
    }

    #[test]
    fn fist_with_thumb_by_the_index_tip_is_not_a_pinch() {
        // Thumb tucked so its tip lands right next to the curled index tip.
        let mut lm = fist().place(0.0, 0.0, 0.0);
        lm[4] = [lm[8][0] + 5.0, lm[8][1], lm[8][2]];
        lm[3] = [(lm[2][0] + lm[4][0]) / 2.0, (lm[2][1] + lm[4][1]) / 2.0 + 10.0, lm[4][2]];
        assert_ne!(read(&lm, false, &Tuning::default()).pose, Some(Pose::Pinch));
    }

    #[test]
    fn thumb_tolerance_widens_thumbs_up() {
        // About 25° past the default 60° tolerance.
        let lm = thumb_out().place(-45.0, 0.0, 0.0);
        assert_eq!(read(&lm, false, &Tuning::default()).pose, None);
        let wide = Tuning { thumb_tolerance: 89.0, ..Tuning::default() };
        assert_eq!(read(&lm, false, &wide).pose, Some(Pose::ThumbsUp));
    }

    #[test]
    fn ball_grip_reads_at_any_angle() {
        check(grip(), Some(Pose::Grip), &ROLLS);
        // A tighter grip, round a smaller ball.
        let small = Hand::new([[55.0, 55.0, 25.0]; 4], Thumb::Grip);
        check(small, Some(Pose::Grip), &[-20.0, 0.0, 20.0]);
    }

    #[test]
    fn fingertip_centre_is_inside_the_grip() {
        let lm = grip().place(0.0, 0.0, 0.0);
        let c = fingertip_centre(&lm);
        let palm = dist(lm[WRIST], lm[MIDDLE_MCP]);
        for tip in [4, 8, 12, 16, 20] {
            assert!(dist(c, lm[tip]) < 0.6 * palm, "tip {tip}");
        }
    }

    #[test]
    fn pinch_with_a_curled_index_is_still_a_pinch() {
        // From a pointing or gripping hand the index curls round to meet the thumb, and the other
        // fingers are folded: it must not read as a fist.
        let curled_pinch = Hand::new([[40.0, 70.0, 40.0], CURLED, CURLED, CURLED], Thumb::Pinch);
        check(curled_pinch, Some(Pose::Pinch), &ROLLS);
    }

    #[test]
    fn ids_round_trip() {
        for p in Pose::ALL {
            assert_eq!(Pose::from_id(p.id()), Some(p));
        }
    }
}
