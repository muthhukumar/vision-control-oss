//! The two ONNX models (OpenCV Zoo exports of MediaPipe's 2023-02 hand models), run with ONNX
//! Runtime. Both are embedded in the binary so there are no resource paths to resolve.
//!
//! On macOS the CoreML provider runs them (Neural Engine/GPU, about 1 ms for landmarks and 6 ms
//! for the palm on an M1, against 16 and 25 ms on the CPU); anything CoreML can't take falls back
//! to the CPU, and other platforms use the CPU. The palm model is `palm_detection_coreml.onnx`,
//! the original with two export quirks fixed so CoreML accepts it (`tools/patch_palm_for_coreml.py`).
//!
//! - palm_detection: `input_1` [1,192,192,3] RGB 0..1 → `Identity` [1,2016,18] (box cx, cy, w, h
//!   then 7 keypoints x, y; pixels of the 192 input, relative to the anchor) and `Identity_1`
//!   [1,2016,1] (score logits).
//! - hand_landmark: `input_1` [1,224,224,3] → `Identity` [1,63] (21 × x, y, z in crop pixels),
//!   `Identity_1` [1,1] presence, `Identity_2` [1,1] handedness, `Identity_3` [1,63] world landmarks.

use super::anchors::{palm_anchors, INPUT as PALM_INPUT};
use super::geometry::{crop, Roi};
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::TensorRef;

static PALM_MODEL: &[u8] = include_bytes!("../../models/palm_detection_coreml.onnx");
static LANDMARK_MODEL: &[u8] = include_bytes!("../../models/hand_landmark.onnx");

const LANDMARK_INPUT: usize = 224;
const PALM_THRESHOLD: f32 = 0.5;
const NMS_IOU: f32 = 0.3;
/// CPU threads per model, for whatever runs on the CPU.
const THREADS: usize = 4;

/// A palm detection in frame pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Palm {
    pub bbox: [f32; 4],
    pub keypoints: [(f32, f32); 7],
    pub score: f32,
}

pub struct Hand {
    /// 21 landmarks in frame pixels; z is relative depth on the same scale as x.
    pub landmarks: [[f32; 3]; 21],
    pub presence: f32,
    /// The model's "right hand" probability, for the person's actual hand.
    pub right: f32,
}

fn session(model: &[u8]) -> ort::Result<Session> {
    // ort's default optimization level leaves conv fusions out; Level3 halves CPU time.
    let mut builder = Session::builder()?.with_optimization_level(GraphOptimizationLevel::Level3)?.with_intra_threads(THREADS)?;
    #[cfg(target_os = "macos")]
    {
        let mut coreml = ort::ep::coreml::CoreML::default();
        if let Some(dir) = dirs::cache_dir() {
            coreml = coreml.with_model_cache_dir(dir.join("Mudra").join("coreml").display());
        }
        builder = builder.with_execution_providers([coreml.build()])?;
    }
    Ok(builder.commit_from_memory(model)?)
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-80.0, 80.0)).exp())
}

pub struct PalmDetector {
    session: Session,
    anchors: Vec<(f32, f32)>,
    input: Vec<f32>,
}

impl PalmDetector {
    pub fn new() -> ort::Result<Self> {
        Ok(PalmDetector {
            session: session(PALM_MODEL)?,
            anchors: palm_anchors(),
            input: vec![0.0; PALM_INPUT * PALM_INPUT * 3],
        })
    }

    /// The most confident palm, if any. The frame is letterboxed (centered, black bars) to a square.
    pub fn detect(&mut self, rgb: &[u8], w: usize, h: usize) -> ort::Result<Option<Palm>> {
        let side = w.max(h) as f32;
        let roi = Roi { cx: w as f32 / 2.0, cy: h as f32 / 2.0, size: side, rotation: 0.0 };
        crop(rgb, w, h, &roi, PALM_INPUT, &mut self.input, false);
        let input = TensorRef::from_array_view(([1usize, PALM_INPUT, PALM_INPUT, 3], &self.input[..]))?;
        let out = self.session.run(ort::inputs!["input_1" => input])?;
        let (_, raw) = out["Identity"].try_extract_tensor::<f32>()?;
        let (_, scores) = out["Identity_1"].try_extract_tensor::<f32>()?;
        let best = best_palm(raw, scores, &self.anchors);
        // Letterbox-normalized → frame pixels.
        let (px, py) = ((side - w as f32) / 2.0, (side - h as f32) / 2.0);
        Ok(best.map(|mut p| {
            p.bbox = [p.bbox[0] * side - px, p.bbox[1] * side - py, p.bbox[2] * side - px, p.bbox[3] * side - py];
            for k in p.keypoints.iter_mut() {
                *k = (k.0 * side - px, k.1 * side - py);
            }
            p
        }))
    }
}

/// Decodes every anchor above the threshold, then blends the top cluster MediaPipe-style
/// (weighted NMS: boxes overlapping the best one are averaged by score). Coordinates stay
/// normalized to the square input.
pub fn best_palm(raw: &[f32], logits: &[f32], anchors: &[(f32, f32)]) -> Option<Palm> {
    let n = PALM_INPUT as f32;
    let mut found: Vec<Palm> = Vec::new();
    for (i, &(ax, ay)) in anchors.iter().enumerate() {
        let score = sigmoid(logits[i]);
        if score < PALM_THRESHOLD {
            continue;
        }
        let r = &raw[i * 18..i * 18 + 18];
        let (cx, cy, bw, bh) = (r[0] / n + ax, r[1] / n + ay, r[2] / n, r[3] / n);
        let mut keypoints = [(0.0, 0.0); 7];
        for (k, kp) in keypoints.iter_mut().enumerate() {
            *kp = (r[4 + k * 2] / n + ax, r[5 + k * 2] / n + ay);
        }
        found.push(Palm { bbox: [cx - bw / 2.0, cy - bh / 2.0, cx + bw / 2.0, cy + bh / 2.0], keypoints, score });
    }
    let best = found.iter().max_by(|a, b| a.score.total_cmp(&b.score))?.clone();
    let mut sum = Palm { bbox: [0.0; 4], keypoints: [(0.0, 0.0); 7], score: best.score };
    let mut total = 0.0;
    for p in found.iter().filter(|p| iou(&p.bbox, &best.bbox) > NMS_IOU) {
        total += p.score;
        for k in 0..4 {
            sum.bbox[k] += p.bbox[k] * p.score;
        }
        for k in 0..7 {
            sum.keypoints[k].0 += p.keypoints[k].0 * p.score;
            sum.keypoints[k].1 += p.keypoints[k].1 * p.score;
        }
    }
    sum.bbox.iter_mut().for_each(|v| *v /= total);
    sum.keypoints.iter_mut().for_each(|k| *k = (k.0 / total, k.1 / total));
    Some(sum)
}

fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let iw = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let ih = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let inter = iw * ih;
    let union = (a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

pub struct LandmarkModel {
    session: Session,
    input: Vec<f32>,
}

impl LandmarkModel {
    pub fn new() -> ort::Result<Self> {
        Ok(LandmarkModel { session: session(LANDMARK_MODEL)?, input: vec![0.0; LANDMARK_INPUT * LANDMARK_INPUT * 3] })
    }

    pub fn run(&mut self, rgb: &[u8], w: usize, h: usize, roi: &Roi) -> ort::Result<Hand> {
        crop(rgb, w, h, roi, LANDMARK_INPUT, &mut self.input, true);
        let input = TensorRef::from_array_view(([1usize, LANDMARK_INPUT, LANDMARK_INPUT, 3], &self.input[..]))?;
        let out = self.session.run(ort::inputs!["input_1" => input])?;
        let (_, lm) = out["Identity"].try_extract_tensor::<f32>()?;
        let (_, presence) = out["Identity_1"].try_extract_tensor::<f32>()?;
        let (_, right) = out["Identity_2"].try_extract_tensor::<f32>()?;
        let n = LANDMARK_INPUT as f32;
        let mut landmarks = [[0.0f32; 3]; 21];
        for (i, p) in landmarks.iter_mut().enumerate() {
            let (x, y) = roi.to_frame(lm[i * 3] / n, lm[i * 3 + 1] / n);
            *p = [x, y, lm[i * 3 + 2] / n * roi.size];
        }
        Ok(Hand { landmarks, presence: presence[0], right: right[0] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_blends_the_top_cluster() {
        let anchors = palm_anchors();
        let mut raw = vec![0.0f32; 2016 * 18];
        let mut logits = vec![-10.0f32; 2016];
        // Two overlapping detections on neighbouring anchors, and one weak far-away one.
        for (i, dx, score) in [(300usize, 0.0f32, 4.0f32), (301, 4.0, 2.0), (1500, 0.0, 0.5)] {
            logits[i] = score;
            let r = &mut raw[i * 18..i * 18 + 18];
            r[0] = dx;
            r[2] = 48.0;
            r[3] = 48.0;
            r[4 + 4] = 10.0; // keypoint 2 x offset
        }
        let p = best_palm(&raw, &logits, &anchors).expect("a palm");
        assert!((p.score - sigmoid(4.0)).abs() < 1e-6);
        let (ax, ay) = anchors[300];
        // Weighted center x lies between the two boxes, closer to the stronger one.
        let cx = (p.bbox[0] + p.bbox[2]) / 2.0;
        let w1 = sigmoid(4.0);
        let w2 = sigmoid(2.0);
        let expected = ax + (w2 * 4.0 / 192.0) / (w1 + w2);
        assert!((cx - expected).abs() < 1e-5, "{cx} vs {expected}");
        assert!(((p.bbox[3] - p.bbox[1]) - 0.25).abs() < 1e-5);
        assert!((p.keypoints[0].1 - ay).abs() < 1e-5);
        assert!(p.keypoints[2].0 > p.keypoints[0].0);
    }

    #[test]
    fn nothing_above_threshold() {
        let anchors = palm_anchors();
        assert!(best_palm(&vec![0.0; 2016 * 18], &vec![-1.0; 2016], &anchors).is_none());
    }

    #[test]
    fn models_load_and_run_on_a_blank_frame() {
        let (w, h) = (640, 480);
        let rgb = vec![40u8; w * h * 3];
        let mut palm = PalmDetector::new().unwrap();
        assert!(palm.detect(&rgb, w, h).unwrap().is_none());
        let mut lm = LandmarkModel::new().unwrap();
        let hand = lm.run(&rgb, w, h, &Roi { cx: 320.0, cy: 240.0, size: 300.0, rotation: 0.0 }).unwrap();
        assert!(hand.presence < 0.5, "presence on a blank frame: {}", hand.presence);
    }
}
