//! The desktop portal asks which screen to share and gives us a PipeWire
//! stream; GStreamer turns that stream into JPEG frames on its standard output.

use super::{MAX_SIDE, QUALITY};
use crate::protocol::Slot;
use ashpd::desktop::Session;
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, OnceLock};

pub struct Capture {
    child: Child,
    portal: Option<Session<Screencast>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(session) = self.portal.take() {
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

pub fn start(slot: Arc<Slot>) -> Result<Capture, String> {
    // For trying out the link without sharing a real screen.
    if std::env::var_os("MOBILESCREEN_TEST_SOURCE").is_some() {
        let source = ["videotestsrc", "is-live=true", "pattern=ball"];
        return pipeline(&source.map(String::from), Stdio::null(), None, slot);
    }
    let (session, node, remote) = runtime()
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
            let remote = portal
                .open_pipe_wire_remote(&session, Default::default())
                .await?;
            Ok::<_, ashpd::Error>((session, node, remote))
        })
        .map_err(|e| format!("Screen sharing was not allowed: {e}"))?;
    let node = node.ok_or("No screen was chosen")?;
    let source = [
        "pipewiresrc".to_string(),
        "fd=0".into(),
        format!("path={node}"),
        "do-timestamp=true".into(),
        "keepalive-time=1000".into(),
    ];
    pipeline(&source, Stdio::from(remote), Some(session), slot)
}

fn pipeline(
    source: &[String],
    input: Stdio,
    portal: Option<Session<Screencast>>,
    slot: Arc<Slot>,
) -> Result<Capture, String> {
    let size =
        format!("video/x-raw,width=[1,{MAX_SIDE}],height=[1,{MAX_SIDE}],pixel-aspect-ratio=1/1");
    let quality = format!("quality={QUALITY}");
    let rest = [
        "!",
        "videorate",
        "drop-only=true",
        "max-rate=30",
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
    std::thread::spawn(move || {
        let mut frames = Splitter::default();
        let mut chunk = vec![0; 64 * 1024];
        while let Ok(read @ 1..) = output.read(&mut chunk) {
            frames.feed(&chunk[..read], |frame| slot.put(frame));
        }
        slot.close("The screen capture stopped");
    });
    Ok(Capture { child, portal })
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
