//! A WebM or Matroska file's pictures (video.rs): matroska-demuxer reads
//! the file, and VP8 and VP9 go to libvpx's decoders (flaq-vpx), AV1 to
//! rav1d (av1.rs). All three are royalty-free and built into the app, so a
//! WebM plays the same on every computer.

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};

use matroska_demuxer::{Frame, MatroskaFile, TrackType};

use crate::av1;
use crate::video::Planes;

#[derive(Clone, Copy)]
enum Codec {
    Vpx(flaq_vpx::Codec),
    Av1,
}

/// One frame's bytes, when it shows, and whether decoding may start there.
struct Sample {
    at: f32,
    key: bool,
    data: Vec<u8>,
}

pub struct Track {
    codec: Codec,
    samples: Vec<Sample>,
}

/// The picture track, read whole, its length and size.
pub fn open(bytes: Vec<u8>) -> Result<(Track, f32, u16, u16), String> {
    let unreadable = |e: matroska_demuxer::DemuxError| e.to_string();
    let mut file = MatroskaFile::open(Cursor::new(bytes)).map_err(unreadable)?;
    let video = file
        .tracks()
        .iter()
        .find(|t| t.track_type() == TrackType::Video)
        .ok_or_else(|| tr!("This video has no pictures."))?;
    let codec = match video.codec_id() {
        "V_VP8" => Codec::Vpx(flaq_vpx::Codec::Vp8),
        "V_VP9" => Codec::Vpx(flaq_vpx::Codec::Vp9),
        "V_AV1" => Codec::Av1,
        _ => return Err(tr!("This video's kind can't play here, so it opens in your video player.")),
    };
    let number = video.track_number().get();
    let size = video.video().map_or((0, 0), |v| (v.pixel_width().get(), v.pixel_height().get()));
    let scale = file.info().timestamp_scale().get() as f64 / 1e9;
    let length = file.info().duration();
    let (mut frame, mut samples) = (Frame::default(), Vec::new());
    while file.next_frame(&mut frame).map_err(unreadable)? {
        if frame.track == number {
            let key = frame.is_keyframe.unwrap_or(samples.is_empty());
            let data = std::mem::take(&mut frame.data);
            samples.push(Sample { at: (frame.timestamp as f64 * scale) as f32, key, data });
        }
    }
    let last = samples.last().map_or(0.0, |s| s.at);
    let seconds = length.map_or(last, |d| (d * scale) as f32).max(last);
    Ok((Track { codec, samples }, seconds, size.0 as u16, size.1 as u16))
}

fn threads() -> u32 {
    std::thread::available_parallelism().map_or(2, |n| n.get().min(4) as u32)
}

/// Each picture from `from` seconds to `emit`, until it says stop.
pub fn decode(t: &Track, from: f32, stop: &AtomicBool, emit: &mut dyn FnMut(f32, &Planes<'_>) -> bool) {
    let start = t.samples.iter().rposition(|s| s.key && s.at <= from + 0.001).unwrap_or(0);
    // Pictures before `from` are decoded, as the ones after need them, but
    // not shown.
    let mut wanted = |at: f32, p: &Planes<'_>| at + 0.02 < from || emit(at, p);
    match t.codec {
        Codec::Vpx(codec) => {
            let Some(mut decoder) = flaq_vpx::Decoder::new(codec, threads()) else { return };
            for s in &t.samples[start..] {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if !decoder.decode(&s.data) {
                    continue;
                }
                while let Some(p) = decoder.picture() {
                    let planes = Planes {
                        width: p.width,
                        height: p.height,
                        y: p.planes[0],
                        u: p.planes[1],
                        v: p.planes[2],
                        strides: p.strides,
                    };
                    if !wanted(s.at, &planes) {
                        return;
                    }
                }
            }
        }
        Codec::Av1 => {
            let Some(mut decoder) = av1::Decoder::new(threads() as i32) else { return };
            for s in &t.samples[start..] {
                if stop.load(Ordering::Relaxed) || !decoder.decode(&s.data, s.at, &mut wanted) {
                    return;
                }
            }
            decoder.finish(&mut wanted);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// Pictures decoded from `from`, and the times they show at.
    fn shown(bytes: &[u8], from: f32) -> (u16, u16, Vec<f32>) {
        let (track, seconds, w, h) = open(bytes.to_vec()).expect("it opens");
        assert!((0.4..0.6).contains(&seconds), "{seconds}");
        let mut times = Vec::new();
        decode(&track, from, &AtomicBool::new(false), &mut |at, p| {
            assert_eq!((p.width, p.height), (64, 36));
            times.push(at);
            true
        });
        (w, h, times)
    }

    #[test]
    fn vp8_vp9_and_av1_play_with_their_sound() {
        let clips: [&[u8]; 3] = [
            include_bytes!("../tests/media/tiny-vp8.webm"),
            include_bytes!("../tests/media/tiny-vp9.webm"),
            include_bytes!("../tests/media/tiny-av1.webm"),
        ];
        for clip in clips {
            let (w, h, times) = shown(clip, 0.0);
            assert_eq!((w, h, times.len()), (64, 36, 5));
            assert!(times.windows(2).all(|t| t[1] > t[0]));
            assert!(shown(clip, 0.3).2.iter().all(|at| *at >= 0.28), "earlier pictures aren't shown");
            let sound = crate::audio::decode(clip.to_vec(), "webm").expect("its sound decodes");
            assert!((0.4..0.6).contains(&sound.seconds()), "{}", sound.seconds());
        }
        assert!(crate::video::poster(&crate::video::open(clips[2].to_vec()).unwrap(), None).is_some());
    }

    /// How fast the clips in FLAQ_CLIPS decode: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn speed() {
        let Ok(dir) = std::env::var("FLAQ_CLIPS") else { return };
        for name in ["vp8.webm", "vp9.webm", "av1.webm"] {
            let (track, seconds, w, h) = open(std::fs::read(format!("{dir}/{name}")).unwrap()).unwrap();
            let (started, mut n) = (Instant::now(), 0);
            decode(&track, 0.0, &AtomicBool::new(false), &mut |_, _| {
                n += 1;
                true
            });
            let took = started.elapsed().as_secs_f32();
            println!("{name} {w}x{h}: {n} pictures of {seconds:.1}s in {took:.2}s, {:.0} a second", n as f32 / took);
        }
    }
}
