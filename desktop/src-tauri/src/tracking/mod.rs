//! Hand tracking on its own thread. The hub hands over every frame from the selected input; the
//! worker keeps only the newest one (a frame that arrives while it is busy replaces the waiting
//! one), so tracking never falls behind the camera.
//!
//! Per frame: if no hand is tracked, run the palm detector and build an ROI from the palm; run the
//! landmark model on that ROI; if presence ≥ 0.5, smooth the landmarks, emit them and derive the
//! next frame's ROI from them. Otherwise drop back to detection. Results go to the UI as `vc://hand`,
//! and the pose read from them goes to `Control`, which decides what fires.

mod anchors;
mod geometry;
mod models;
pub mod smoothing;

use crate::control::{Control, HandInput};
use crate::gestures::{self, Finger, Metrics, Pose, Tuning};
use geometry::{roi_from_landmarks, roi_from_palm, Roi};
use models::{LandmarkModel, PalmDetector};
use serde::Serialize;
use smoothing::HandSmoother;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const PRESENCE: f32 = 0.5;
/// A gap this long (input switched, phone paused) starts tracking over.
const STALE_SECS: f64 = 0.5;
/// With no frames at all, the control state machine is still ticked this often (for auto-off).
const IDLE_TICK: Duration = Duration::from_millis(250);

struct Job {
    source: String,
    jpeg: Vec<u8>,
    mirrored: bool,
    at: Instant,
}

#[derive(Default)]
struct Meter {
    frames: u32,
    infer_ms: f64,
    hands: u32,
    presence: f32,
}

pub struct Tracker {
    slot: Mutex<Option<Job>>,
    ready: Condvar,
    meter: Mutex<Meter>,
    epoch: Instant,
}

#[derive(Serialize, Clone)]
pub struct HandView {
    /// 21 points, x and y normalized to the frame (0..1), z on the x scale. `None` = no hand.
    landmarks: Option<Vec<[f32; 3]>>,
    /// "left" | "right", for the person's actual hand.
    handedness: Option<&'static str>,
    score: f32,
    infer_ms: f32,
    mirrored: bool,
    /// The pose read from this frame alone (before any debouncing).
    pose: Option<Pose>,
    /// Thumb to pinky.
    fingers: Option<[Finger; 5]>,
    /// The measurements behind the pose, for the Tune panel.
    metrics: Option<Metrics>,
}

impl Tracker {
    pub fn start(app: AppHandle, control: Arc<Control>) -> Arc<Self> {
        let t = Arc::new(Tracker {
            slot: Mutex::new(None),
            ready: Condvar::new(),
            meter: Mutex::new(Meter::default()),
            epoch: Instant::now(),
        });
        let w = t.clone();
        std::thread::Builder::new()
            .name("hand tracking".into())
            .spawn(move || match Worker::new() {
                Ok(mut worker) => w.run(&mut worker, &app, &control),
                Err(e) => eprintln!("mudra: hand tracking disabled, models failed to load: {e}"),
            })
            .expect("spawn tracking thread");
        t
    }

    /// Offers a frame; replaces any frame the worker hasn't started on yet.
    pub fn push(&self, source: &str, jpeg: &[u8], mirrored: bool) {
        let job = Job { source: source.to_string(), jpeg: jpeg.to_vec(), mirrored, at: Instant::now() };
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(job);
        self.ready.notify_one();
    }

    /// Frames tracked and their mean inference time since the last call.
    pub fn take_stats(&self) -> (u32, Option<f64>) {
        let mut m = self.meter.lock().unwrap_or_else(|e| e.into_inner());
        let out = (m.frames, (m.frames > 0).then(|| m.infer_ms / m.frames as f64));
        // Dev builds log a line per second, so tracking can be checked from the terminal.
        #[cfg(debug_assertions)]
        if m.frames > 0 {
            eprintln!(
                "mudra: tracked {} fps, {:.1} ms, hand in {} frames (presence {:.2})",
                m.frames,
                out.1.unwrap_or(0.0),
                m.hands,
                if m.hands > 0 { m.presence / m.hands as f32 } else { 0.0 }
            );
        }
        *m = Meter::default();
        out
    }

    fn run(&self, worker: &mut Worker, app: &AppHandle, control: &Control) {
        let mut had_hand = false;
        loop {
            let job = {
                let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(j) = slot.take() {
                        break Some(j);
                    }
                    let (s, timeout) = self.ready.wait_timeout(slot, IDLE_TICK).unwrap_or_else(|e| e.into_inner());
                    slot = s;
                    if timeout.timed_out() {
                        break None;
                    }
                }
            };
            let Some(job) = job else {
                control.idle();
                continue;
            };
            let t = job.at.duration_since(self.epoch).as_secs_f64();
            let Some((view, input)) = worker.process(&job, t, &control.tuning()) else { continue };
            control.on_frame(input);
            {
                let mut m = self.meter.lock().unwrap_or_else(|e| e.into_inner());
                m.frames += 1;
                m.infer_ms += view.infer_ms as f64;
                if view.landmarks.is_some() {
                    m.hands += 1;
                    m.presence += view.score;
                }
            }
            // While no hand is in view, only the transition is worth telling the UI about.
            let has_hand = view.landmarks.is_some();
            if has_hand || had_hand {
                let _ = app.emit("vc://hand", view);
            }
            had_hand = has_hand;
        }
    }
}

struct Worker {
    palm: PalmDetector,
    landmarks: LandmarkModel,
    smoother: HandSmoother,
    roi: Option<Roi>,
    source: String,
    last_t: f64,
}

impl Worker {
    fn new() -> ort::Result<Self> {
        Ok(Worker {
            palm: PalmDetector::new()?,
            landmarks: LandmarkModel::new()?,
            smoother: HandSmoother::default(),
            roi: None,
            source: String::new(),
            last_t: f64::MIN,
        })
    }

    fn reset(&mut self) {
        self.roi = None;
        self.smoother = HandSmoother::default();
    }

    /// `None` if the frame couldn't be decoded or a model failed.
    fn process(&mut self, job: &Job, t: f64, tuning: &Tuning) -> Option<(HandView, Option<HandInput>)> {
        if job.source != self.source || t - self.last_t > STALE_SECS {
            self.source = job.source.clone();
            self.reset();
        }
        self.last_t = t;
        let img = image::load_from_memory_with_format(&job.jpeg, image::ImageFormat::Jpeg).ok()?.into_rgb8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let rgb = img.as_raw();
        let started = Instant::now();
        let result = self.track(rgb, w, h, t);
        let infer_ms = started.elapsed().as_secs_f32() * 1000.0;
        let hand = match result {
            Ok(h) => h,
            Err(e) => {
                eprintln!("mudra: tracking error: {e}");
                self.reset();
                return None;
            }
        };
        let mut view = HandView {
            landmarks: None,
            handedness: None,
            score: 0.0,
            infer_ms,
            mirrored: job.mirrored,
            pose: None,
            fingers: None,
            metrics: None,
        };
        let mut input = None;
        if let Some((lm, presence, right)) = hand {
            let reading = gestures::read(&lm, right > 0.5, tuning);
            input = Some(HandInput { landmarks: lm, pose: reading.pose, pinch_gap: reading.metrics.pinch_gap });
            view.pose = reading.pose;
            view.fingers = Some(reading.fingers);
            view.metrics = Some(reading.metrics);
            let (wf, hf) = (w as f32, h as f32);
            view.landmarks = Some(lm.iter().map(|p| [p[0] / wf, p[1] / hf, p[2] / wf]).collect());
            // Checked with a real hand on the phone's camera: the score is for the person's
            // actual right hand on frames as the camera sees them (not mirrored).
            view.handedness = Some(if right > 0.5 { "right" } else { "left" });
            view.score = presence;
        }
        Some((view, input))
    }

    /// Smoothed landmarks (pixels), presence and the model's handedness score, or `None` if no hand.
    #[allow(clippy::type_complexity)]
    fn track(&mut self, rgb: &[u8], w: usize, h: usize, t: f64) -> ort::Result<Option<([[f32; 3]; 21], f32, f32)>> {
        let mut hand = None;
        if let Some(roi) = self.roi {
            hand = Some(self.landmarks.run(rgb, w, h, &roi)?).filter(|h| h.presence >= PRESENCE);
        }
        // Not tracking, or the tracked hand just slipped out of its ROI: look for a palm in this
        // same frame, so a fast move doesn't cost a frame of overlay.
        if hand.is_none() {
            self.reset();
            if let Some(p) = self.palm.detect(rgb, w, h)? {
                let roi = roi_from_palm(p.bbox, p.keypoints[0], p.keypoints[2]);
                hand = Some(self.landmarks.run(rgb, w, h, &roi)?).filter(|h| h.presence >= PRESENCE);
            }
        }
        let Some(hand) = hand else { return Ok(None) };
        self.roi = Some(roi_from_landmarks(&hand.landmarks));
        let smoothed = self.smoother.apply(&hand.landmarks, t, hand_size(&hand.landmarks));
        Ok(Some((smoothed, hand.presence, hand.right)))
    }
}

/// Mean of the landmarks' bounding-box width and height, in pixels.
fn hand_size(lm: &[[f32; 3]; 21]) -> f32 {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in lm {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    ((x1 - x0) + (y1 - y0)) / 2.0
}
