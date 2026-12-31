//! Takes pictures of the primary monitor, up to 30 a second.

use crate::settings::Settings;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbaImage};
use pmb::frames::Slot;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use xcap::Monitor;

pub struct Capture {
    stop: Arc<AtomicBool>,
    settings: Arc<Mutex<Settings>>,
}

impl Capture {
    /// Takes effect with the next picture.
    pub fn apply(&mut self, settings: Settings) -> Result<(), String> {
        *self.settings.lock().unwrap() = settings;
        Ok(())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start(slot: Arc<Slot>, settings: Settings) -> Result<Capture, String> {
    let settings = Arc::new(Mutex::new(settings));
    let current = settings.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        let reason = match run(&slot, &stopped, &current) {
            Ok(()) => "Stopped".to_string(),
            Err(e) => format!("Screen capture failed: {e}"),
        };
        slot.close(&reason);
    });
    Ok(Capture { stop, settings })
}

fn run(
    slot: &Slot,
    stop: &AtomicBool,
    settings: &Mutex<Settings>,
) -> Result<(), Box<dyn std::error::Error>> {
    let monitors = Monitor::all()?;
    let monitor = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or(monitors.first())
        .ok_or("no monitor")?;
    while !stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        let settings = *settings.lock().unwrap();
        slot.put(encode(monitor.capture_image()?, settings)?);
        let interval = Duration::from_secs(1) / settings.fps;
        std::thread::sleep(interval.saturating_sub(started.elapsed()));
    }
    Ok(())
}

fn encode(picture: RgbaImage, settings: Settings) -> Result<Vec<u8>, image::ImageError> {
    let mut picture = DynamicImage::ImageRgba8(picture);
    let side = settings.side;
    if picture.width().max(picture.height()) > side {
        picture = picture.thumbnail(side, side);
    }
    let mut jpeg = Vec::new();
    // JPEG has no alpha channel.
    JpegEncoder::new_with_quality(&mut jpeg, settings.quality).encode_image(&picture.to_rgb8())?;
    Ok(jpeg)
}
