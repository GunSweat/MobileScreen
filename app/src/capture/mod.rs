//! Grabbing the PC screen as JPEG frames.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Capture, start};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Capture, start};
