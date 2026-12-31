//! Takes pictures of the primary monitor, up to 30 a second.

use super::{MAX_SIDE, QUALITY};
use crate::protocol::Slot;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbaImage};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use xcap::Monitor;

pub struct Capture {
    stop: Arc<AtomicBool>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start(slot: Arc<Slot>) -> Result<Capture, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        let reason = match run(&slot, &stopped) {
            Ok(()) => "Stopped".to_string(),
            Err(e) => format!("Screen capture failed: {e}"),
        };
        slot.close(&reason);
    });
    Ok(Capture { stop })
}

fn run(slot: &Slot, stop: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
    let monitors = Monitor::all()?;
    let monitor = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or(monitors.first())
        .ok_or("no monitor")?;
    while !stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        slot.put(encode(monitor.capture_image()?)?);
        std::thread::sleep(Duration::from_millis(33).saturating_sub(started.elapsed()));
    }
    Ok(())
}

fn encode(picture: RgbaImage) -> Result<Vec<u8>, image::ImageError> {
    let mut picture = DynamicImage::ImageRgba8(picture);
    if picture.width().max(picture.height()) > MAX_SIDE {
        picture = picture.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    let mut jpeg = Vec::new();
    // JPEG has no alpha channel.
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY).encode_image(&picture.to_rgb8())?;
    Ok(jpeg)
}
