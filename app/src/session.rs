//! One phone's session, in either direction.

use crate::app::{Shared, Source};
use crate::capture;
use pmb::frames::{self, Slot};
use pmb::host::{Host, Session};
use pmb::wire::Message;
use std::io;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

/// The phone shows the PC screen.
pub const VIEW_PC: u8 = 1;
/// The PC shows the phone screen.
pub const SHARE_PHONE: u8 = 2;

pub fn run(session: &mut Session, app: &Shared, host: &OnceLock<Host>) -> io::Result<()> {
    app.paused_by_phone.store(false, Ordering::Relaxed);
    app.paused_here.store(false, Ordering::Relaxed);
    match session.mode {
        VIEW_PC => view(session, app, host),
        SHARE_PHONE => show(session, app),
        _ => Err(io::Error::other("The phone asked for something unknown")),
    }
}

fn view(session: &mut Session, app: &Shared, host: &OnceLock<Host>) -> io::Result<()> {
    let slot = Arc::new(Slot::default());
    let settings = *app.settings.lock().unwrap();
    let capture = capture::start(slot.clone(), settings).map_err(io::Error::other)?;
    let (sender, receiving) = session.ready()?;
    *app.source.lock().unwrap() = Some(Source {
        slot: slot.clone(),
        capture: Arc::new(Mutex::new(capture)),
    });
    // Pause may have been pressed while this was being set up.
    app.apply_pause();
    if app.paused_here.load(Ordering::Relaxed) {
        sender.control("hostpause", 1);
    }
    let (shared, host) = (app.clone(), host.get().cloned());
    let result = frames::send(&sender, receiving, &slot, move |key, value| {
        if key == "pause" {
            shared
                .paused_by_phone
                .store(value == "1", Ordering::Relaxed);
            shared.apply_pause();
        } else if shared.settings.lock().unwrap().set(key, value)
            && let Some(host) = &host
        {
            shared.apply_settings(host);
        }
        if let Some(host) = &host {
            host.redraw();
        }
    });
    // Stops the capture, unless a newer session has put its own here.
    let mut source = app.source.lock().unwrap();
    if source.as_ref().is_some_and(|s| Arc::ptr_eq(&s.slot, &slot)) {
        *source = None;
    }
    result
}

fn show(session: &mut Session, app: &Shared) -> io::Result<()> {
    *app.picture.lock().unwrap() = None;
    let (sender, mut receiving) = session.ready()?;
    loop {
        match receiving.receive()? {
            Message::Data(jpeg) => {
                let picture = decode(&jpeg).map_err(io::Error::other)?;
                if !session.is_current() {
                    return Ok(());
                }
                *app.picture.lock().unwrap() = Some(Arc::new(picture));
                app.pictures.fetch_add(1, Ordering::Relaxed);
                sender.send(Message::Ack)?;
            }
            Message::Control(key, value) if key == "pause" => {
                app.paused_by_phone.store(value == "1", Ordering::Relaxed);
            }
            // The phone says what it is using, for the controls in the window.
            Message::Control(key, value) => {
                app.settings.lock().unwrap().set(&key, &value);
            }
            _ => {}
        }
        session.redraw();
    }
}

fn decode(jpeg: &[u8]) -> Result<eframe::egui::ColorImage, image::ImageError> {
    let mut reader =
        image::ImageReader::with_format(io::Cursor::new(jpeg), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let picture = reader.decode()?.to_rgb8();
    let size = [picture.width() as usize, picture.height() as usize];
    Ok(eframe::egui::ColorImage::from_rgb(size, picture.as_raw()))
}
