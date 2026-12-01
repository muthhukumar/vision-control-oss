//! One Euro filter (Casiez et al. 2012): a low-pass filter whose cutoff rises with speed, so a
//! still hand doesn't jitter and a moving one doesn't lag. Speed is measured in hand sizes per
//! second (`value_scale` = 1 / hand size), like MediaPipe's landmark smoothing, so the same
//! settings work for a hand near or far from the camera.

use std::f32::consts::PI;

/// MediaPipe's hand-landmark settings.
pub const MIN_CUTOFF: f32 = 0.05;
pub const BETA: f32 = 80.0;
pub const D_CUTOFF: f32 = 1.0;

#[derive(Clone, Debug)]
pub struct OneEuro {
    min_cutoff: f32,
    beta: f32,
    d_cutoff: f32,
    prev: Option<(f32, f64)>,
    dx: f32,
}

fn alpha(cutoff: f32, dt: f32) -> f32 {
    let tau = 1.0 / (2.0 * PI * cutoff);
    1.0 / (1.0 + tau / dt)
}

impl OneEuro {
    pub fn new(min_cutoff: f32, beta: f32, d_cutoff: f32) -> Self {
        OneEuro { min_cutoff, beta, d_cutoff, prev: None, dx: 0.0 }
    }

    /// Filters `x` sampled at `t` seconds.
    pub fn filter(&mut self, x: f32, t: f64, value_scale: f32) -> f32 {
        let Some((prev, t_prev)) = self.prev else {
            self.prev = Some((x, t));
            return x;
        };
        let dt = (t - t_prev) as f32;
        if dt <= 0.0 {
            return prev;
        }
        let dx = (x - prev) * value_scale / dt;
        self.dx += alpha(self.d_cutoff, dt) * (dx - self.dx);
        let cutoff = self.min_cutoff + self.beta * self.dx.abs();
        let out = prev + alpha(cutoff, dt) * (x - prev);
        self.prev = Some((out, t));
        out
    }
}

/// One filter per landmark coordinate.
pub struct HandSmoother {
    filters: Vec<OneEuro>,
}

impl Default for HandSmoother {
    fn default() -> Self {
        HandSmoother { filters: vec![OneEuro::new(MIN_CUTOFF, BETA, D_CUTOFF); 21 * 3] }
    }
}

impl HandSmoother {
    /// Smooths landmarks in pixels; `hand_size` is in pixels too.
    pub fn apply(&mut self, lm: &[[f32; 3]; 21], t: f64, hand_size: f32) -> [[f32; 3]; 21] {
        let scale = 1.0 / hand_size.max(1.0);
        let mut out = *lm;
        for (i, p) in out.iter_mut().enumerate() {
            for (k, v) in p.iter_mut().enumerate() {
                *v = self.filters[i * 3 + k].filter(*v, t, scale);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_sample_passes_through() {
        let mut f = OneEuro::new(MIN_CUTOFF, BETA, D_CUTOFF);
        assert_eq!(f.filter(5.0, 0.0, 1.0), 5.0);
    }

    #[test]
    fn constant_signal_stays_constant() {
        let mut f = OneEuro::new(MIN_CUTOFF, BETA, D_CUTOFF);
        for i in 0..30 {
            assert!((f.filter(2.5, i as f64 / 30.0, 1.0) - 2.5).abs() < 1e-6);
        }
    }

    #[test]
    fn damps_jitter_on_a_still_hand() {
        // ±1 px noise on a hand 100 px across, at 30 fps.
        let mut f = OneEuro::new(MIN_CUTOFF, BETA, D_CUTOFF);
        let mut max_dev: f32 = 0.0;
        for i in 0..90 {
            let noise = if i % 2 == 0 { 1.0 } else { -1.0 };
            let y = f.filter(100.0 + noise, i as f64 / 30.0, 1.0 / 100.0);
            if i > 30 {
                max_dev = max_dev.max((y - 100.0).abs());
            }
        }
        assert!(max_dev < 0.5, "jitter left: {max_dev}");
    }

    #[test]
    fn follows_fast_motion_with_little_lag() {
        // A hand 100 px across moving 600 px/s (6 hand sizes per second).
        let mut f = OneEuro::new(MIN_CUTOFF, BETA, D_CUTOFF);
        let mut y = 0.0;
        let mut x = 0.0;
        for i in 0..30 {
            x = i as f32 * 20.0;
            y = f.filter(x, i as f64 / 30.0, 1.0 / 100.0);
        }
        assert!(x - y < 10.0, "lag {} px", x - y);
    }

    #[test]
    fn repeated_timestamp_keeps_last_value() {
        let mut f = OneEuro::new(1.0, 0.0, 1.0);
        f.filter(0.0, 0.0, 1.0);
        let a = f.filter(10.0, 0.1, 1.0);
        assert_eq!(f.filter(50.0, 0.1, 1.0), a);
    }
}
