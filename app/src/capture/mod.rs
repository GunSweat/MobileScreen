//! Grabbing the PC screen as JPEG frames.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::start;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::start;

/// The longer side of a sent picture is at most this.
const MAX_SIDE: u32 = 1600;
const QUALITY: u8 = 70;
