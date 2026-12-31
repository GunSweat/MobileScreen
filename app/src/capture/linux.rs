//! The desktop portal asks which screen to share and gives us a PipeWire
//! stream; GStreamer turns that stream into JPEG frames on its standard output.

use crate::settings::Settings;
use ashpd::desktop::Session;
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use pmb::frames::Slot;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

pub struct Capture {
    child: Child,
    /// Set before the child is killed on purpose.
    retired: Arc<AtomicBool>,
    /// The screen the user chose; `None` for the test picture.
    chosen: Option<(Session<Screencast>, u32)>,
    settings: Settings,
    slot: Arc<Slot>,
}

impl Capture {
    /// Restarts the pipeline with new settings, without asking the user again.
    pub fn apply(&mut self, settings: Settings) -> Result<(), String> {
        if settings == self.settings {
            return Ok(());
        }
        let (source, input) = source(self.chosen.as_ref())?;
        self.stop();
        (self.child, self.retired) = pipeline(&source, input, settings, self.slot.clone())
            .inspect_err(|e| self.slot.close(e))?;
        self.settings = settings;
        Ok(())
    }

    fn stop(&mut self) {
        self.retired.store(true, Ordering::Relaxed);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
        if let Some((session, _)) = self.chosen.take() {
            let _ = runtime().block_on(session.close());
        }
    }
}

/// One runtime for the whole program: the portal keeps its D-Bus connection on it.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

/// Asks the desktop which screen or window to share.
fn choose() -> Result<(Session<Screencast>, u32), String> {
    let (session, node) = runtime()
        .block_on(async {
            let portal = Screencast::new().await?;
            let session = portal.create_session(Default::default()).await?;
            let options = SelectSourcesOptions::default()
                .set_sources(SourceType::MONITOR | SourceType::WINDOW)
                .set_cursor_mode(CursorMode::EMBEDDED);
            portal.select_sources(&session, options).await?;
            let chosen = portal
                .start(&session, None, Default::default())
                .await?
                .response()?;
            let node = chosen.streams().first().map(|s| s.pipe_wire_node_id());
            Ok::<_, ashpd::Error>((session, node))
        })
        .map_err(|e| format!("Screen sharing was not allowed: {e}"))?;
    Ok((session, node.ok_or("No screen was chosen")?))
}

/// The first element of the pipeline and what it reads from.
fn source(chosen: Option<&(Session<Screencast>, u32)>) -> Result<(Vec<String>, Stdio), String> {
    let Some((session, node)) = chosen else {
        let source = ["videotestsrc", "is-live=true", "pattern=ball"];
        return Ok((source.map(String::from).to_vec(), Stdio::null()));
    };
    let remote = runtime()
        .block_on(async {
            Screencast::new()
                .await?
                .open_pipe_wire_remote(session, Default::default())
                .await
        })
        .map_err(|e| format!("Screen sharing stopped: {e}"))?;
    let source = vec![
        "pipewiresrc".to_string(),
        "fd=0".into(),
        format!("path={node}"),
        "do-timestamp=true".into(),
        "keepalive-time=1000".into(),
    ];
    Ok((source, Stdio::from(remote)))
}

pub fn start(slot: Arc<Slot>, settings: Settings) -> Result<Capture, String> {
    // For trying out the link without sharing a real screen.
    let chosen = match std::env::var_os("MOBILESCREEN_TEST_SOURCE") {
        Some(_) => None,
        None => Some(choose()?),
    };
    let (source, input) = source(chosen.as_ref())?;
    let (child, retired) = pipeline(&source, input, settings, slot.clone())?;
    Ok(Capture {
        child,
        retired,
        chosen,
        settings,
        slot,
    })
}

fn pipeline(
    source: &[String],
    input: Stdio,
    settings: Settings,
    slot: Arc<Slot>,
) -> Result<(Child, Arc<AtomicBool>), String> {
    let Settings { side, quality, fps } = settings;
    let size = format!("video/x-raw,width=[1,{side}],height=[1,{side}],pixel-aspect-ratio=1/1");
    let quality = format!("quality={quality}");
    let rate = format!("max-rate={fps}");
    let rest = [
        "!",
        "videorate",
        "drop-only=true",
        &rate,
        "!",
        "videoconvert",
        "!",
        "videoscale",
        "!",
        &size,
        "!",
        "jpegenc",
        &quality,
        "!",
        "fdsink",
        "fd=1",
        "sync=false",
    ];
    let mut child = Command::new("gst-launch-1.0")
        .arg("-q")
        .args(source)
        .args(rest)
        .stdin(input)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run gst-launch-1.0 (install GStreamer): {e}"))?;
    let mut output = child.stdout.take().expect("piped");
    let retired = Arc::new(AtomicBool::new(false));
    let replaced = retired.clone();
    std::thread::spawn(move || {
        let mut frames = Splitter::default();
        let mut chunk = vec![0; 64 * 1024];
        while let Ok(read @ 1..) = output.read(&mut chunk) {
            frames.feed(&chunk[..read], |frame| slot.put(frame));
        }
        if !replaced.load(Ordering::Relaxed) {
            slot.close("The screen capture stopped");
        }
    });
    Ok((child, retired))
}

/// Cuts a stream of JPEG pictures apart at their end markers.
#[derive(Default)]
struct Splitter {
    buffer: Vec<u8>,
}

impl Splitter {
    fn feed(&mut self, data: &[u8], mut emit: impl FnMut(Vec<u8>)) {
        // The marker may be split between two reads.
        let mut from = self.buffer.len().saturating_sub(1);
        self.buffer.extend_from_slice(data);
        while let Some(at) = self.buffer[from..]
            .windows(2)
            .position(|w| w == [0xff, 0xd9])
        {
            let rest = self.buffer.split_off(from + at + 2);
            emit(std::mem::replace(&mut self.buffer, rest));
            from = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_pictures_at_any_read_boundary() {
        let stream = [0xff, 0xd8, 1, 0xff, 0xd9, 0xff, 0xd8, 2, 0xff, 0xd9];
        for size in 1..=stream.len() {
            let mut splitter = Splitter::default();
            let mut frames = Vec::new();
            for chunk in stream.chunks(size) {
                splitter.feed(chunk, |f| frames.push(f));
            }
            assert_eq!(frames, [&stream[..5], &stream[5..]], "read size {size}");
        }
    }
}
