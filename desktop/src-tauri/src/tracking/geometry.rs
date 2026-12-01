//! Rotated regions of interest and the affine crops that feed the models, following MediaPipe's
//! `DetectionsToRects`, `HandLandmarksToRect` and `RectTransformation` calculators. Everything is in
//! frame pixels with y pointing down; a rotation of 0 means the fingers point up.

use std::f32::consts::PI;

/// A square crop of the frame: center, side length and rotation (radians, clockwise on screen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub cx: f32,
    pub cy: f32,
    pub size: f32,
    pub rotation: f32,
}

/// Palm ROI: the detector's box grows to cover the whole hand and moves toward the fingers.
pub const PALM_SCALE: f32 = 2.6;
pub const PALM_SHIFT_Y: f32 = -0.5;
/// Tracking ROI from the previous frame's landmarks.
pub const TRACK_SCALE: f32 = 2.0;
pub const TRACK_SHIFT_Y: f32 = -0.1;

/// The landmarks MediaPipe uses to place the tracking ROI: wrist, thumb base, and the MCP and PIP
/// joints of the four fingers. Fingertips are left out because they move the most.
const PALM_LANDMARKS: [usize; 12] = [0, 1, 2, 3, 5, 6, 9, 10, 13, 14, 17, 18];
const WRIST: usize = 0;
const MIDDLE_MCP: usize = 9;

pub fn normalize_radians(a: f32) -> f32 {
    a - 2.0 * PI * ((a + PI) / (2.0 * PI)).floor()
}

/// The rotation that turns the vector `from → to` so it points straight up.
pub fn rotation_to_up(from: (f32, f32), to: (f32, f32)) -> f32 {
    normalize_radians(PI / 2.0 - (-(to.1 - from.1)).atan2(to.0 - from.0))
}

fn rotate((x, y): (f32, f32), r: f32) -> (f32, f32) {
    let (s, c) = r.sin_cos();
    (x * c - y * s, x * s + y * c)
}

/// Scales a rotated `w × h` rect to a square of `max(w, h) * scale` and shifts it along its own
/// y axis by `shift_y * h` (negative = toward the fingers).
pub fn transform_rect(cx: f32, cy: f32, w: f32, h: f32, rotation: f32, scale: f32, shift_y: f32) -> Roi {
    let (dx, dy) = rotate((0.0, h * shift_y), rotation);
    Roi { cx: cx + dx, cy: cy + dy, size: w.max(h) * scale, rotation }
}

/// ROI from a palm detection: box in pixels (x1, y1, x2, y2) and keypoint 0 (wrist) and 2
/// (middle-finger MCP) for the rotation.
pub fn roi_from_palm(bbox: [f32; 4], wrist: (f32, f32), middle_mcp: (f32, f32)) -> Roi {
    let [x1, y1, x2, y2] = bbox;
    let rotation = rotation_to_up(wrist, middle_mcp);
    transform_rect((x1 + x2) / 2.0, (y1 + y2) / 2.0, x2 - x1, y2 - y1, rotation, PALM_SCALE, PALM_SHIFT_Y)
}

/// ROI for the next frame from this frame's landmarks (pixels): the palm joints' bounding box,
/// measured in the hand's own rotated frame.
pub fn roi_from_landmarks(lm: &[[f32; 3]; 21]) -> Roi {
    let p = |i: usize| (lm[i][0], lm[i][1]);
    let rotation = rotation_to_up(p(WRIST), p(MIDDLE_MCP));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &i in &PALM_LANDMARKS {
        let (x, y) = p(i);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    let center = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (mut a0, mut b0, mut a1, mut b1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &i in &PALM_LANDMARKS {
        let (x, y) = p(i);
        let (a, b) = rotate((x - center.0, y - center.1), -rotation);
        (a0, b0, a1, b1) = (a0.min(a), b0.min(b), a1.max(a), b1.max(b));
    }
    let (dx, dy) = rotate(((a0 + a1) / 2.0, (b0 + b1) / 2.0), rotation);
    transform_rect(center.0 + dx, center.1 + dy, a1 - a0, b1 - b0, rotation, TRACK_SCALE, TRACK_SHIFT_Y)
}

impl Roi {
    /// Maps a point in crop coordinates (0..1 across, 0..1 down) to frame pixels.
    pub fn to_frame(&self, u: f32, v: f32) -> (f32, f32) {
        let (dx, dy) = rotate(((u - 0.5) * self.size, (v - 0.5) * self.size), self.rotation);
        (self.cx + dx, self.cy + dy)
    }
}

/// Samples `roi` out of an RGB8 frame into an `n × n` RGB f32 tensor (NHWC, values 0..1) with
/// bilinear filtering. Outside the frame it repeats the edge pixel (`clamp`) or writes black.
pub fn crop(rgb: &[u8], w: usize, h: usize, roi: &Roi, n: usize, out: &mut [f32], clamp: bool) {
    debug_assert_eq!(out.len(), n * n * 3);
    let (s, c) = roi.rotation.sin_cos();
    let step = roi.size / n as f32;
    // Frame position of the crop's pixel (0, 0) center, and the per-pixel steps along u and v.
    let half = (n as f32 - 1.0) / 2.0;
    let (ux, uy) = (c * step, s * step);
    let (vx, vy) = (-s * step, c * step);
    let ox = roi.cx - half * ux - half * vx;
    let oy = roi.cy - half * uy - half * vy;
    let (wf, hf) = ((w - 1) as f32, (h - 1) as f32);
    for j in 0..n {
        let (mut x, mut y) = (ox + j as f32 * vx, oy + j as f32 * vy);
        for i in 0..n {
            let o = (j * n + i) * 3;
            // Pixel centers sit at integer coordinates here.
            let (sx, sy) = (x - 0.5, y - 0.5);
            if !clamp && (sx < -1.0 || sy < -1.0 || sx > wf + 1.0 || sy > hf + 1.0) {
                out[o..o + 3].fill(0.0);
            } else {
                let (sx, sy) = (sx.clamp(0.0, wf), sy.clamp(0.0, hf));
                let (x0, y0) = (sx as usize, sy as usize);
                let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
                let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
                let px = |xx: usize, yy: usize, k: usize| rgb[(yy * w + xx) * 3 + k] as f32;
                for k in 0..3 {
                    let top = px(x0, y0, k) * (1.0 - fx) + px(x1, y0, k) * fx;
                    let bot = px(x0, y1, k) * (1.0 - fx) + px(x1, y1, k) * fx;
                    out[o + k] = (top * (1.0 - fy) + bot * fy) * (1.0 / 255.0);
                }
            }
            x += ux;
            y += uy;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn rotation_of_upright_and_sideways_hands() {
        // Fingers up (MCP above the wrist): no rotation.
        assert!(near(rotation_to_up((100.0, 200.0), (100.0, 100.0)), 0.0));
        // Fingers pointing right: a quarter turn clockwise.
        assert!(near(rotation_to_up((100.0, 100.0), (200.0, 100.0)), PI / 2.0));
        // Fingers pointing left.
        assert!(near(rotation_to_up((200.0, 100.0), (100.0, 100.0)), -PI / 2.0));
        // Fingers down: ±π.
        assert!(near(rotation_to_up((100.0, 100.0), (100.0, 200.0)).abs(), PI));
    }

    #[test]
    fn normalize_wraps_into_pi_range() {
        assert!(near(normalize_radians(3.0 * PI / 2.0), -PI / 2.0));
        assert!(near(normalize_radians(-3.0 * PI / 2.0), PI / 2.0));
        assert!(near(normalize_radians(0.3), 0.3));
    }

    #[test]
    fn palm_roi_grows_and_shifts_toward_fingers() {
        // Upright palm box 100×100 centered at (300, 300).
        let r = roi_from_palm([250.0, 250.0, 350.0, 350.0], (300.0, 340.0), (300.0, 260.0));
        assert!(near(r.rotation, 0.0));
        assert!(near(r.size, 260.0));
        assert!(near(r.cx, 300.0) && near(r.cy, 250.0));
        // Same palm with fingers pointing right: the shift goes right instead of up.
        let r = roi_from_palm([250.0, 250.0, 350.0, 350.0], (260.0, 300.0), (340.0, 300.0));
        assert!(near(r.rotation, PI / 2.0));
        assert!(near(r.cx, 350.0) && near(r.cy, 300.0));
    }

    /// An upright hand-like set of landmarks: wrist at the bottom, finger joints above it.
    fn upright_hand() -> [[f32; 3]; 21] {
        let mut lm = [[0.0f32; 3]; 21];
        lm[0] = [300.0, 400.0, 0.0];
        for (k, &i) in [1usize, 2, 3, 4].iter().enumerate() {
            lm[i] = [260.0 - k as f32 * 10.0, 380.0 - k as f32 * 20.0, 0.0];
        }
        for f in 0..4 {
            let x = 260.0 + f as f32 * 30.0;
            for j in 0..4 {
                lm[5 + f * 4 + j] = [x, 320.0 - j as f32 * 30.0, 0.0];
            }
        }
        lm
    }

    #[test]
    fn landmark_roi_upright() {
        let lm = upright_hand();
        let r = roi_from_landmarks(&lm);
        // Wrist (300, 400) → middle MCP lm[9] = (290, 320): nearly upright, slightly tilted left.
        assert!(r.rotation.abs() < 0.2);
        // Palm joints span x 240..350 and y 290..400 → 110 tall, so size ≈ 2 × 110.
        assert!((r.size - 220.0).abs() < 15.0, "size {}", r.size);
        // Center moves up by about 0.1 × height from the box center (345).
        assert!(r.cy < 345.0 && r.cy > 325.0, "cy {}", r.cy);
    }

    #[test]
    fn landmark_roi_follows_rotation() {
        // Rotate the upright hand a quarter turn clockwise around (300, 300): fingers point right.
        let mut lm = upright_hand();
        for p in lm.iter_mut() {
            let (x, y) = rotate((p[0] - 300.0, p[1] - 300.0), PI / 2.0);
            p[0] = 300.0 + x;
            p[1] = 300.0 + y;
        }
        let up = roi_from_landmarks(&upright_hand());
        let r = roi_from_landmarks(&lm);
        assert!(near(normalize_radians(r.rotation - up.rotation), PI / 2.0));
        assert!(near(r.size, up.size));
        let (ex, ey) = rotate((up.cx - 300.0, up.cy - 300.0), PI / 2.0);
        assert!(near(r.cx, 300.0 + ex) && near(r.cy, 300.0 + ey));
    }

    #[test]
    fn to_frame_maps_crop_corners() {
        let r = Roi { cx: 100.0, cy: 100.0, size: 50.0, rotation: PI / 2.0 };
        let (x, y) = r.to_frame(0.5, 0.5);
        assert!(near(x, 100.0) && near(y, 100.0));
        // Crop top (fingers) maps to the frame's right when rotated a quarter turn.
        let (x, y) = r.to_frame(0.5, 0.0);
        assert!(near(x, 125.0) && near(y, 100.0));
    }

    #[test]
    fn crop_identity_and_rotation() {
        // 4×4 frame with a distinct value per pixel (red channel = index * 10).
        let (w, h) = (4, 4);
        let mut rgb = vec![0u8; w * h * 3];
        for i in 0..w * h {
            rgb[i * 3] = (i * 10) as u8;
        }
        let mut out = vec![0.0; 4 * 4 * 3];
        let roi = Roi { cx: 2.0, cy: 2.0, size: 4.0, rotation: 0.0 };
        crop(&rgb, w, h, &roi, 4, &mut out, true);
        for i in 0..16 {
            assert!(near(out[i * 3] * 255.0, (i * 10) as f32), "pixel {i}");
        }
        // A quarter turn clockwise: the crop's up points right and its left points up, so the
        // crop's top-left pixel comes from the frame's top-right pixel (index 3).
        let roi = Roi { rotation: PI / 2.0, ..roi };
        crop(&rgb, w, h, &roi, 4, &mut out, true);
        assert!(near(out[0] * 255.0, 30.0));
        // Black outside the frame when not clamping.
        let far = Roi { cx: 100.0, cy: 100.0, size: 4.0, rotation: 0.0 };
        crop(&rgb, w, h, &far, 4, &mut out, false);
        assert!(out.iter().all(|&v| v == 0.0));
    }
}
