//! A video's pictures read by GStreamer, for converting (convert.rs): its
//! own `gst-launch-1.0` with whatever decoders the computer has installed,
//! scaled to the size asked for and written as raw I420 frames to a pipe.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::convert::Take;
use crate::video::Planes;

/// Every picture of the video at `path`, `w` by `h` (w a multiple of 8, h
/// even, so the planes have no padding), until `take` says stop.
pub fn frames(path: &Path, w: usize, h: usize, take: &mut Take<'_>) -> Result<(), String> {
    let caps = format!("video/x-raw,format=I420,width={w},height={h},pixel-aspect-ratio=1/1");
    let mut child = Command::new("gst-launch-1.0")
        .arg("-q")
        .arg("filesrc")
        .arg(format!("location=\"{}\"", path.display()))
        .args(["!", "decodebin", "!", "videoconvert", "!", "videoscale", "!", &caps, "!", "fdsink", "fd=1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| tr!("Install GStreamer to send videos like this one as H.264; it is sent as it is."))?;
    let mut out = child.stdout.take().ok_or("no pipe")?;
    let mut frame = vec![0u8; w * h * 3 / 2];
    let (mut any, mut going) = (false, true);
    while going && out.read_exact(&mut frame).is_ok() {
        any = true;
        let (y, chroma) = frame.split_at(w * h);
        let (u, v) = chroma.split_at(w * h / 4);
        going = take(&Planes { width: w, height: h, y, u, v, strides: [w, w / 2, w / 2] });
    }
    let _ = child.kill();
    let _ = child.wait();
    if !any {
        return Err(tr!("This computer can't read this video, so it is sent as it is."));
    }
    Ok(())
}
