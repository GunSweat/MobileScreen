//! The wire format, shared with `Protocol.kt` on the phone.
//!
//! The phone connects over TCP and sends `"MSCR"`, a version byte, a mode byte,
//! and its name (u16 length + UTF-8). The PC answers with one status byte.
//! Then whoever shows its screen sends frames (u32 length + JPEG) and the other
//! side answers each with one byte. All numbers are big-endian.

use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// TCP for sessions, UDP for finding the PC.
pub const PORT: u16 = 47600;
pub const DISCOVER: &[u8] = b"MSCR?";
pub const OFFER: &[u8] = b"MSCR!";
const MAGIC: &[u8; 4] = b"MSCR";
const VERSION: u8 = 1;
const MAX_FRAME: usize = 16 * 1024 * 1024;
const MAX_NAME: usize = 200;
/// Frames on the way before the sender waits. More would only add delay.
const WINDOW: usize = 2;

pub const ACCEPTED: u8 = 0;
pub const DENIED: u8 = 1;
pub const BUSY: u8 = 2;
pub const FAILED: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    /// The phone shows the PC screen.
    ViewPc,
    /// The PC shows the phone screen.
    SharePhone,
}

pub struct Hello {
    pub mode: Mode,
    pub name: String,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn read_hello(input: &mut impl Read) -> io::Result<Hello> {
    let mut head = [0; 8];
    input.read_exact(&mut head)?;
    if &head[..4] != MAGIC || head[4] != VERSION {
        return Err(invalid("not a MobileScreen phone of this version"));
    }
    let mode = match head[5] {
        1 => Mode::ViewPc,
        2 => Mode::SharePhone,
        _ => return Err(invalid("unknown mode")),
    };
    let length = usize::from(u16::from_be_bytes([head[6], head[7]]));
    if length > MAX_NAME {
        return Err(invalid("name too long"));
    }
    let mut name = vec![0; length];
    input.read_exact(&mut name)?;
    // The name is shown in the Accept question.
    let name = String::from_utf8_lossy(&name)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    Ok(Hello { mode, name })
}

fn write_frame(output: &mut impl Write, frame: &[u8]) -> io::Result<()> {
    output.write_all(&(frame.len() as u32).to_be_bytes())?;
    output.write_all(frame)
}

fn read_frame(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > MAX_FRAME {
        return Err(invalid("bad frame length"));
    }
    let mut frame = vec![0; length];
    input.read_exact(&mut frame)?;
    Ok(frame)
}

/// Holds only the newest frame, so a slow link skips frames instead of lagging.
#[derive(Default)]
pub struct Slot {
    inner: Mutex<Latest>,
    changed: Condvar,
}

#[derive(Default)]
struct Latest {
    frame: Option<Arc<Vec<u8>>>,
    number: u64,
    closed: Option<String>,
}

impl Slot {
    pub fn put(&self, frame: Vec<u8>) {
        let mut latest = self.inner.lock().unwrap();
        latest.frame = Some(Arc::new(frame));
        latest.number += 1;
        self.changed.notify_all();
    }

    pub fn close(&self, reason: &str) {
        self.inner
            .lock()
            .unwrap()
            .closed
            .get_or_insert_with(|| reason.into());
        self.changed.notify_all();
    }

    /// Waits for a frame newer than `seen`. After `repeat` without one, returns
    /// the last frame again, so a still screen does not look like a dead link.
    fn next(&self, seen: &mut u64, repeat: Duration) -> io::Result<Arc<Vec<u8>>> {
        let mut latest = self.inner.lock().unwrap();
        loop {
            if let Some(reason) = &latest.closed {
                return Err(io::Error::other(reason.clone()));
            }
            let (guard, wait) = self
                .changed
                .wait_timeout_while(latest, repeat, |l| l.number == *seen && l.closed.is_none())
                .unwrap();
            latest = guard;
            if latest.closed.is_none()
                && (latest.number != *seen || wait.timed_out())
                && let Some(frame) = &latest.frame
            {
                *seen = latest.number;
                return Ok(frame.clone());
            }
        }
    }
}

/// Sends frames until the link or the source fails.
pub fn send_frames(link: &mut (impl Read + Write), slot: &Slot) -> io::Result<()> {
    let (mut seen, mut unanswered) = (0, 0);
    loop {
        while unanswered >= WINDOW {
            link.read_exact(&mut [0])?;
            unanswered -= 1;
        }
        let frame = slot.next(&mut seen, Duration::from_secs(1))?;
        write_frame(link, &frame)?;
        unanswered += 1;
    }
}

/// Receives frames until the link fails or `show` rejects one.
pub fn receive_frames(
    link: &mut (impl Read + Write),
    mut show: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    loop {
        show(&read_frame(link)?)?;
        link.write_all(&[1])?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(mode: u8, name: &str) -> Vec<u8> {
        let mut bytes = b"MSCR\x01".to_vec();
        bytes.push(mode);
        bytes.extend((name.len() as u16).to_be_bytes());
        bytes.extend(name.as_bytes());
        bytes
    }

    #[test]
    fn reads_hello_and_cleans_the_name() {
        let parsed = read_hello(&mut &hello(2, "Pix\nel")[..]).unwrap();
        assert_eq!(parsed.mode, Mode::SharePhone);
        assert_eq!(parsed.name, "Pixel");
    }

    #[test]
    fn rejects_strangers() {
        assert!(read_hello(&mut &b"GET / HTTP/1.1\r\n"[..]).is_err());
        assert!(read_hello(&mut &hello(9, "x")[..]).is_err());
        assert!(read_hello(&mut &hello(1, &"x".repeat(201))[..]).is_err());
    }

    #[test]
    fn frames_round_trip_and_huge_lengths_fail() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, b"picture").unwrap();
        assert_eq!(read_frame(&mut &bytes[..]).unwrap(), b"picture");
        assert!(read_frame(&mut &[0xff; 4][..]).is_err());
        assert!(read_frame(&mut &[0; 4][..]).is_err());
    }

    #[test]
    fn slot_keeps_only_the_newest_and_repeats_it() {
        let slot = Slot::default();
        slot.put(vec![1]);
        slot.put(vec![2]);
        let mut seen = 0;
        let short = Duration::from_millis(10);
        assert_eq!(*slot.next(&mut seen, short).unwrap(), [2]);
        assert_eq!(*slot.next(&mut seen, short).unwrap(), [2]);
        slot.close("gone");
        assert!(slot.next(&mut seen, short).is_err());
    }
}
