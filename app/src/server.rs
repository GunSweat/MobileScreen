//! Waits for phones, asks the user, then streams.

use crate::capture;
use crate::protocol::{self, Hello, Mode, Slot};
use crate::state::{Request, Session, Shared};
use eframe::egui::ColorImage;
use std::io::{self, Write};
use std::net::{Shutdown, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(10);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);

pub fn start(state: Shared) -> io::Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", protocol::PORT))?;
    let discovery = UdpSocket::bind(("0.0.0.0", protocol::PORT))?;
    std::thread::spawn(move || answer_discovery(discovery));
    std::thread::spawn(move || serve(listener, state));
    Ok(())
}

fn answer_discovery(socket: UdpSocket) {
    let mut reply = protocol::OFFER.to_vec();
    reply.extend(gethostname::gethostname().to_string_lossy().as_bytes());
    let mut buffer = [0; 16];
    loop {
        if let Ok((length, from)) = socket.recv_from(&mut buffer)
            && &buffer[..length] == protocol::DISCOVER
        {
            let _ = socket.send_to(&reply, from);
        }
    }
}

fn serve(listener: TcpListener, state: Shared) {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    for link in listener.incoming().flatten() {
        let state = state.clone();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        std::thread::spawn(move || {
            let result = handle(link, id, &state);
            let mut state = state.lock().unwrap();
            // A newer session may have replaced this one; leave that alone.
            if state.session.as_ref().is_some_and(|s| s.id == id) {
                state.session = None;
                state.picture = None;
                state.error = result.err().and_then(explain);
                state.redraw();
            }
        });
    }
}

/// Waits for Accept or Deny. A phone that gives up counts as denied, so it
/// does not leave its question behind.
fn wait_for_answer(link: &TcpStream, answered: &mpsc::Receiver<bool>) -> bool {
    let asked = Instant::now();
    if link
        .set_read_timeout(Some(Duration::from_millis(200)))
        .is_err()
    {
        return false;
    }
    while asked.elapsed() < ANSWER_TIMEOUT {
        if let Ok(answer) = answered.try_recv() {
            return answer;
        }
        // The phone sends nothing now, so this only times out or sees the end.
        match link.peek(&mut [0]) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            _ => break,
        }
    }
    false
}

/// A phone hanging up is normal and not worth a red message.
fn explain(error: io::Error) -> Option<String> {
    use io::ErrorKind::*;
    match error.kind() {
        UnexpectedEof | BrokenPipe | ConnectionReset | ConnectionAborted => None,
        WouldBlock | TimedOut => Some("The phone stopped answering".into()),
        _ => Some(error.to_string()),
    }
}

fn handle(mut link: TcpStream, id: u64, state: &Shared) -> io::Result<()> {
    link.set_nodelay(true)?;
    link.set_read_timeout(Some(TIMEOUT))?;
    link.set_write_timeout(Some(TIMEOUT))?;
    let Hello { mode, name } = protocol::read_hello(&mut link)?;

    let (answer, answered) = mpsc::channel();
    {
        let mut state = state.lock().unwrap();
        if state.request.is_some() {
            return link.write_all(&[protocol::BUSY]);
        }
        state.request = Some(Request {
            name: name.clone(),
            mode,
            answer,
        });
        state.redraw();
    }
    let accepted = auto_accept() || wait_for_answer(&link, &answered);
    link.set_read_timeout(Some(TIMEOUT))?;
    {
        let mut state = state.lock().unwrap();
        state.request = None;
        state.redraw();
        if !accepted {
            return link.write_all(&[protocol::DENIED]);
        }
        // One session at a time; the newest accepted one wins.
        if let Some(old) = state.session.take() {
            let _ = old.link.shutdown(Shutdown::Both);
        }
        state.picture = None;
        state.error = None;
        state.session = Some(Session {
            id,
            name,
            mode,
            link: link.try_clone()?,
        });
    }

    match mode {
        Mode::ViewPc => {
            let slot = Arc::new(Slot::default());
            let _capture = match capture::start(slot.clone()) {
                Ok(capture) => capture,
                Err(message) => {
                    link.write_all(&[protocol::FAILED])?;
                    return Err(io::Error::other(message));
                }
            };
            link.write_all(&[protocol::ACCEPTED])?;
            protocol::send_frames(&mut link, &slot)
        }
        Mode::SharePhone => {
            link.write_all(&[protocol::ACCEPTED])?;
            protocol::receive_frames(&mut link, |jpeg| {
                let picture = decode(jpeg).map_err(io::Error::other)?;
                let mut state = state.lock().unwrap();
                if state.session.as_ref().is_some_and(|s| s.id == id) {
                    state.picture = Some(picture);
                    state.redraw();
                }
                Ok(())
            })
        }
    }
}

fn decode(jpeg: &[u8]) -> Result<ColorImage, image::ImageError> {
    let mut reader =
        image::ImageReader::with_format(io::Cursor::new(jpeg), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let picture = reader.decode()?.to_rgb8();
    let size = [picture.width() as usize, picture.height() as usize];
    Ok(ColorImage::from_rgb(size, picture.as_raw()))
}

/// Lets debug builds be tested without clicking. Release builds always ask.
fn auto_accept() -> bool {
    cfg!(debug_assertions) && std::env::var_os("MOBILESCREEN_ACCEPT").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// Connects like a phone, presses Accept or Deny, and returns what the phone got.
    fn ask(accept: bool) -> Vec<u8> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut phone = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let state = Shared::default();
        let server = state.clone();
        std::thread::spawn(move || handle(listener.accept().unwrap().0, 1, &server));
        phone.write_all(b"MSCR\x01\x02\x00\x01x").unwrap();
        let answer = loop {
            if let Some(request) = &state.lock().unwrap().request {
                break request.answer.clone();
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        // Nothing may reach the phone before the user decides.
        phone
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        assert!(phone.read(&mut [0]).is_err());
        phone.set_read_timeout(Some(TIMEOUT)).unwrap();
        answer.send(accept).unwrap();
        let mut status = vec![0];
        phone.read_exact(&mut status).unwrap();
        status
    }

    #[test]
    fn the_user_decides_who_connects() {
        assert_eq!(ask(false), [protocol::DENIED]);
        assert_eq!(ask(true), [protocol::ACCEPTED]);
    }

    #[test]
    fn a_phone_that_gives_up_leaves_no_question() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut phone = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        phone.write_all(b"MSCR\x01\x01\x00\x01x").unwrap();
        drop(phone);
        let state = Shared::default();
        let started = Instant::now();
        let _ = handle(listener.accept().unwrap().0, 1, &state);
        assert!(started.elapsed() < TIMEOUT);
        assert!(state.lock().unwrap().request.is_none());
    }
}
