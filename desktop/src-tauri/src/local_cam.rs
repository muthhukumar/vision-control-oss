//! Cameras attached to this computer (built-in or USB), captured with nokhwa on its own thread.
//! Frames are scaled to at most 640 px wide and JPEG-encoded, so they look the same to the hub
//! as frames from a phone.

use crate::hub::Hub;
use image::codecs::jpeg::JpegEncoder;
use image::{imageops, ExtendedColorType, ImageBuffer, Rgb};
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{ApiBackend, CameraFormat, CameraIndex, FrameFormat, RequestedFormat, RequestedFormatType, Resolution};
use nokhwa::Camera;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

const MAX_WIDTH: u32 = 640;
const JPEG_QUALITY: u8 = 75;

#[derive(Clone)]
pub struct LocalInfo {
    /// `local:<index>`
    pub id: String,
    pub name: String,
    index: CameraIndex,
}

pub fn list() -> Vec<LocalInfo> {
    nokhwa::query(ApiBackend::Auto)
        .unwrap_or_default()
        .into_iter()
        .map(|c| {
            let index = c.index().clone();
            LocalInfo { id: format!("local:{index}"), name: c.human_name(), index }
        })
        .collect()
}

pub struct Capture {
    pub id: String,
    stop: Arc<AtomicBool>,
}

impl Capture {
    /// Signals the capture thread to stop; it releases the camera after its current frame.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start(info: LocalInfo, hub: Arc<Hub>) -> Capture {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let id = info.id.clone();
    std::thread::Builder::new()
        .name(format!("camera {}", info.id))
        .spawn(move || {
            if let Err(e) = run(&info, &hub, &flag) {
                if !flag.load(Ordering::Relaxed) {
                    hub.camera_error(&info.id, format!("{}: {e}", info.name));
                }
            }
        })
        .expect("spawn camera thread");
    Capture { id, stop }
}

fn run(info: &LocalInfo, hub: &Hub, stop: &AtomicBool) -> Result<(), String> {
    ensure_permission()?;
    let mut cam = open(&info.index)?;
    cam.open_stream().map_err(|e| e.to_string())?;
    let mut jpeg = Vec::with_capacity(64 * 1024);
    while !stop.load(Ordering::Relaxed) {
        let frame = cam.frame().map_err(|e| e.to_string())?;
        let started = Instant::now();
        let decoded = frame.decode_image::<RgbFormat>().map_err(|e| e.to_string())?;
        let (w, h) = decoded.dimensions();
        let mut img: ImageBuffer<Rgb<u8>, Vec<u8>> =
            ImageBuffer::from_raw(w, h, decoded.into_raw()).ok_or("bad frame size")?;
        if w > MAX_WIDTH {
            let nh = (h as f32 * MAX_WIDTH as f32 / w as f32).round() as u32;
            img = imageops::resize(&img, MAX_WIDTH, nh, imageops::FilterType::Triangle);
        }
        jpeg.clear();
        JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
            .encode(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        let latency = started.elapsed().as_secs_f64() * 1000.0;
        hub.on_frame(&info.id, &jpeg, true, Some(latency));
    }
    let _ = cam.stop_stream();
    Ok(())
}

/// Prefers about 640×480 @ 30 fps, falling back to whatever the camera offers.
fn open(index: &CameraIndex) -> Result<Camera, String> {
    let wanted = [
        RequestedFormatType::Closest(CameraFormat::new(Resolution::new(640, 480), FrameFormat::MJPEG, 30)),
        RequestedFormatType::Closest(CameraFormat::new(Resolution::new(640, 480), FrameFormat::NV12, 30)),
        RequestedFormatType::AbsoluteHighestFrameRate,
        RequestedFormatType::None,
    ];
    let mut last = String::new();
    for w in wanted {
        match Camera::new(index.clone(), RequestedFormat::new::<RgbFormat>(w)) {
            Ok(c) => return Ok(c),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

#[cfg(target_os = "macos")]
fn ensure_permission() -> Result<(), String> {
    if nokhwa::nokhwa_check() {
        return Ok(());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    nokhwa::nokhwa_initialize(move |granted| {
        let _ = tx.send(granted);
    });
    match rx.recv_timeout(std::time::Duration::from_secs(60)) {
        Ok(true) => Ok(()),
        _ => Err("camera access was not granted (System Settings → Privacy & Security → Camera)".into()),
    }
}

#[cfg(not(target_os = "macos"))]
fn ensure_permission() -> Result<(), String> {
    Ok(())
}
