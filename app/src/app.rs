//! What the window and the phone session share.

use crate::capture::Capture;
use crate::settings::Settings;
use eframe::egui::ColorImage;
use pmb::frames::Slot;
use pmb::host::Host;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The PC screen while a phone watches it.
#[derive(Clone)]
pub struct Source {
    pub slot: Arc<Slot>,
    pub capture: Arc<Mutex<Capture>>,
}

#[derive(Default)]
pub struct App {
    pub settings: Mutex<Settings>,
    /// Paused with the button on the PC. The phone cannot undo this.
    pub paused_here: AtomicBool,
    pub paused_by_phone: AtomicBool,
    pub source: Mutex<Option<Source>>,
    /// The newest picture of the phone's screen.
    pub picture: Mutex<Option<Arc<ColorImage>>>,
    /// Counts pictures, so the window knows when to upload a new one.
    pub pictures: AtomicU64,
}

pub type Shared = Arc<App>;

/// What replaces the screen while paused.
fn black() -> Vec<u8> {
    let mut jpeg = Vec::new();
    let picture = image::RgbImage::new(64, 64);
    // Encoding a small black square into memory cannot fail.
    let _ = picture.write_to(
        &mut std::io::Cursor::new(&mut jpeg),
        image::ImageFormat::Jpeg,
    );
    jpeg
}

impl App {
    pub fn paused(&self) -> bool {
        self.paused_here.load(Ordering::Relaxed) || self.paused_by_phone.load(Ordering::Relaxed)
    }

    /// Makes the PC screen match the two pause buttons.
    pub fn apply_pause(&self) {
        if let Some(source) = self.source.lock().unwrap().as_ref() {
            source.slot.pause(self.paused().then(black));
        }
    }

    /// Restarts the PC capture if the settings changed.
    pub fn apply_settings(&self, host: &Host) {
        let source = self.source.lock().unwrap().clone();
        if let Some(source) = source {
            let settings = *self.settings.lock().unwrap();
            if let Err(e) = source.capture.lock().unwrap().apply(settings) {
                // The window may be holding the status lock right now.
                let host = host.clone();
                std::thread::spawn(move || host.fail(e));
            }
        }
    }
}
