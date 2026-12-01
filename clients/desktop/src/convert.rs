//! Videos the apps can't play everywhere, HEVC above all (what iPhones
//! record), converted to H.264 by the sender's app before uploading, so no
//! one needs an HEVC decoder to watch them (docs/DESKTOP.md#videos).
//!
//! Nothing patent-encumbered is shipped for it. The computer's own decoder
//! reads the pictures, licensed with the system or installed by its owner:
//! GStreamer on Linux (convert_gst.rs), Media Foundation on Windows
//! (convert_mf.rs). Cisco's OpenH264, which the app downloads for playing
//! videos (h264.rs), encodes them. The sound, AAC as phones record it, is
//! copied over unchanged, never decoded. A video the computer can't read is
//! sent as it is, to open in the reader's own player.

use std::io::Cursor;
use std::path::Path;

use mp4::{
    AacConfig, AvcConfig, MediaConfig, MediaType, Mp4Config, Mp4Reader, Mp4Sample, Mp4Writer, TrackConfig, TrackType,
};
use openh264::OpenH264API;
use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, RateControlMode};
use openh264::formats::YUVSlices;

use crate::video::Planes;

/// The longest side a converted video keeps, as Discord's own encodes do.
const LONGEST: usize = 1280;

/// A frame source's planes, at the size asked for, to `take` until it says stop.
pub type Take<'a> = dyn FnMut(&Planes<'_>) -> bool + 'a;

/// What the source holds: its picture track's size and turn, frame
/// times, and its AAC sound if any.
struct Source {
    width: usize,
    height: usize,
    /// Degrees clockwise the picture shows turned (a phone held upright).
    turn: u16,
    timescale: u32,
    deltas: Vec<u32>,
    sound: Option<(u32, AacConfig, Vec<Mp4Sample>)>,
}

/// Whether a video should be converted before it is sent: an MP4 or
/// QuickTime file whose pictures aren't H.264, with AAC sound or none.
pub fn wanted(bytes: &[u8], mime: &str) -> bool {
    matches!(mime, "video/mp4" | "video/quicktime") && source(bytes).is_some()
}

/// The turn a track's matrix (its a, b, c and d) gives.
fn turn_of(abcd: (i32, i32, i32, i32)) -> u16 {
    match abcd {
        (0, b, c, 0) if b > 0 && c < 0 => 90,
        (a, 0, 0, d) if a < 0 && d < 0 => 180,
        (0, b, c, 0) if b < 0 && c > 0 => 270,
        _ => 0,
    }
}

fn source(bytes: &[u8]) -> Option<Source> {
    let mut reader = Mp4Reader::read_header(Cursor::new(bytes), bytes.len() as u64).ok()?;
    let tracks = reader.tracks();
    let (_, video) = tracks.iter().find(|(_, t)| t.track_type().ok() == Some(TrackType::Video))?;
    if video.media_type().ok() == Some(MediaType::H264) {
        return None;
    }
    let audio = tracks.iter().find(|(_, t)| t.track_type().ok() == Some(TrackType::Audio));
    if audio.is_some_and(|(_, t)| t.media_type().ok() != Some(MediaType::AAC)) {
        return None;
    }
    let deltas = video
        .trak
        .mdia
        .minf
        .stbl
        .stts
        .entries
        .iter()
        .flat_map(|e| std::iter::repeat_n(e.sample_delta, e.sample_count as usize));
    let mut out = Source {
        width: video.width() as usize,
        height: video.height() as usize,
        turn: {
            let m = &video.trak.tkhd.matrix;
            turn_of((m.a, m.b, m.c, m.d))
        },
        timescale: video.timescale().max(1),
        deltas: deltas.collect(),
        sound: None,
    };
    if let Some((&id, t)) = audio {
        let config = AacConfig {
            bitrate: t.bitrate(),
            profile: t.audio_profile().ok()?,
            freq_index: t.sample_freq_index().ok()?,
            chan_conf: t.channel_config().ok()?,
        };
        let (timescale, count) = (t.timescale(), t.sample_count());
        let samples = (1..=count).filter_map(|i| reader.read_sample(id, i).ok().flatten()).collect();
        out.sound = Some((timescale, config, samples));
    }
    (out.width >= 16 && out.height >= 16).then_some(out)
}

/// The size a converted video has: turned upright, its longest side at
/// most LONGEST, both even.
fn size_out(s: &Source) -> (usize, usize) {
    let (w, h) = if s.turn % 180 == 90 { (s.height, s.width) } else { (s.width, s.height) };
    let scale = (LONGEST as f32 / w.max(h) as f32).min(1.0);
    let even = |n: usize| ((n as f32 * scale) as usize).max(2) & !1;
    (even(w), even(h))
}

/// `src` turned upright and scaled to (ow, oh), as I420 planes: each
/// output pixel takes the nearest source pixel, the luma averaged over a
/// two by two block when shrinking, which keeps edges from shimmering.
fn resample(src: &Planes<'_>, turn: u16, ow: usize, oh: usize) -> [Vec<u8>; 3] {
    let (w, h) = (src.width, src.height);
    let (rw, rh) = if turn % 180 == 90 { (h, w) } else { (w, h) };
    // Where a pixel of the upright picture comes from in the source.
    let from = |rx: usize, ry: usize| -> (usize, usize) {
        match turn {
            90 => (ry, h - 1 - rx),
            180 => (w - 1 - rx, h - 1 - ry),
            270 => (w - 1 - ry, rx),
            _ => (rx, ry),
        }
    };
    let shrink = rw > ow * 3 / 2;
    let mut y = vec![0u8; ow * oh];
    for oy in 0..oh {
        for ox in 0..ow {
            let (rx, ry) = (ox * rw / ow, oy * rh / oh);
            y[oy * ow + ox] = if shrink {
                let (x1, y1) = ((rx + 1).min(rw - 1), (ry + 1).min(rh - 1));
                let sum: u32 = [(rx, ry), (x1, ry), (rx, y1), (x1, y1)]
                    .iter()
                    .map(|&(a, b)| {
                        let (sx, sy) = from(a, b);
                        src.y[sy * src.strides[0] + sx] as u32
                    })
                    .sum();
                (sum / 4) as u8
            } else {
                let (sx, sy) = from(rx, ry);
                src.y[sy * src.strides[0] + sx]
            };
        }
    }
    let (cw, ch) = (ow / 2, oh / 2);
    let chroma = |plane: &[u8], stride: usize| -> Vec<u8> {
        let mut out = vec![128u8; cw * ch];
        for cy in 0..ch {
            for cx in 0..cw {
                let (sx, sy) = from(cx * 2 * rw / ow, cy * 2 * rh / oh);
                out[cy * cw + cx] = plane[(sy / 2) * stride + sx / 2];
            }
        }
        out
    };
    [y, chroma(src.u, src.strides[1]), chroma(src.v, src.strides[2])]
}

/// An encoded frame's NAL units, from the start codes OpenH264 writes.
fn nal_units(annex_b: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= annex_b.len() {
        if annex_b[i..i + 3] == [0, 0, 1] {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let ends = starts.iter().skip(1).map(|s| s - 3).chain([annex_b.len()]);
    starts.iter().zip(ends).map(|(&s, e)| annex_b[s..e].strip_suffix(&[0]).unwrap_or(&annex_b[s..e])).collect()
}

/// What the encoder made, ready for the file.
#[derive(Default)]
struct Encoded {
    sps: Vec<u8>,
    pps: Vec<u8>,
    /// Each frame: its NAL units length-prefixed, whether it is a
    /// keyframe, and which source frame it is (the encoder may skip some
    /// to keep to its bitrate; the one before then shows longer).
    frames: Vec<(Vec<u8>, bool, usize)>,
}

impl Encoded {
    fn add(&mut self, annex_b: &[u8], index: usize) {
        let (mut sample, mut key) = (Vec::new(), false);
        for nal in nal_units(annex_b) {
            match nal.first().map(|b| b & 0x1f) {
                Some(7) => self.sps = nal.to_vec(),
                Some(8) => self.pps = nal.to_vec(),
                Some(kind) => {
                    key |= kind == 5;
                    sample.extend_from_slice(&(nal.len() as u32).to_be_bytes());
                    sample.extend_from_slice(nal);
                }
                None => {}
            }
        }
        if !sample.is_empty() {
            self.frames.push((sample, key, index));
        }
    }
}

/// The MP4 file: the new pictures, and the sound as it was.
fn write(s: &Source, e: &Encoded, (w, h): (usize, usize)) -> Result<Vec<u8>, String> {
    let fail = |err: mp4::Error| err.to_string();
    let brands = ["isom", "iso2", "avc1", "mp41"].iter().filter_map(|b| b.parse().ok()).collect();
    let config = Mp4Config {
        major_brand: "isom".parse().map_err(fail)?,
        minor_version: 512,
        compatible_brands: brands,
        timescale: 1000,
    };
    let mut out = Mp4Writer::write_start(Cursor::new(Vec::new()), &config).map_err(fail)?;
    let avc =
        AvcConfig { width: w as u16, height: h as u16, seq_param_set: e.sps.clone(), pic_param_set: e.pps.clone() };
    let track = |timescale, media_conf| TrackConfig {
        track_type: if matches!(media_conf, MediaConfig::AacConfig(_)) { TrackType::Audio } else { TrackType::Video },
        timescale,
        language: "und".into(),
        media_conf,
    };
    out.add_track(&track(s.timescale, MediaConfig::AvcConfig(avc))).map_err(fail)?;
    let every = s.deltas.first().copied().unwrap_or(s.timescale / 30).max(1);
    let delta = |i: usize| s.deltas.get(i).copied().unwrap_or(every);
    let mut at = 0u64;
    for (n, (bytes, key, index)) in e.frames.iter().enumerate() {
        let next = e.frames.get(n + 1).map_or(index + 1, |f| f.2);
        let duration = (*index..next.max(index + 1)).map(delta).sum();
        let sample =
            Mp4Sample { start_time: at, duration, rendering_offset: 0, is_sync: *key, bytes: bytes.clone().into() };
        out.write_sample(1, &sample).map_err(fail)?;
        at += duration as u64;
    }
    if let Some((timescale, aac, samples)) = &s.sound {
        out.add_track(&track(*timescale, MediaConfig::AacConfig(aac.clone()))).map_err(fail)?;
        for sample in samples {
            out.write_sample(2, sample).map_err(fail)?;
        }
    }
    out.write_end().map_err(fail)?;
    let mut file = out.into_writer().into_inner();
    mark_sl_mp4(&mut file);
    Ok(file)
}

/// The sound's SL descriptor as encoders write it, `06 01 02` (tag 6,
/// one byte long, "predefined: MP4"): the `mp4` crate writes `06 00 00`,
/// which some readers (symphonia, which plays the sound here) refuse. It
/// ends the esds box, whose sizes already count its three bytes.
fn mark_sl_mp4(file: &mut [u8]) {
    let Some(at) = file.windows(4).position(|w| w == b"esds").filter(|at| *at >= 4) else { return };
    let size = u32::from_be_bytes([file[at - 4], file[at - 3], file[at - 2], file[at - 1]]) as usize;
    let end = at - 4 + size;
    if let Some(sl) = file.get_mut(end.saturating_sub(3)..end)
        && sl[0] == 6
    {
        sl.copy_from_slice(&[6, 1, 2]);
    }
}

/// The video as H.264 in MP4; `progress` hears how far along it is, from 0
/// to 1. An error says why it is sent as it is.
pub fn convert(bytes: &[u8], library: &Path, progress: &dyn Fn(f32)) -> Result<Vec<u8>, String> {
    let s = source(bytes).ok_or_else(|| tr!("This video is sent as it is."))?;
    let (ow, oh) = size_out(&s);
    let fps = s.timescale as f32 / s.deltas.first().copied().unwrap_or(s.timescale / 30).max(1) as f32;
    let bitrate = ((ow * oh) as f32 * fps * 0.1).clamp(500_000.0, 6_000_000.0) as u32;
    let config = EncoderConfig::new()
        .bitrate(BitRate::from_bps(bitrate))
        .max_frame_rate(FrameRate::from_hz(fps))
        .rate_control_mode(RateControlMode::Bitrate)
        .intra_frame_period(IntraFramePeriod::from_num_frames((fps * 2.0) as u32))
        .skip_frames(true);
    let api = OpenH264API::from_blob_path(library).map_err(|e| e.to_string())?;
    let mut encoder = Encoder::with_api_config(api, config).map_err(|e| e.to_string())?;
    let mut encoded = Encoded::default();
    let (total, mut done, mut failed) = (s.deltas.len().max(1), 0usize, None);
    let path = std::env::temp_dir().join(format!("flaq-convert-{}.mp4", std::process::id()));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let read = frames(&path, s.width & !7, s.height & !1, &mut |planes| {
        let [y, u, v] = resample(planes, s.turn, ow, oh);
        let slices = YUVSlices::new((&y, &u, &v), (ow, oh), (ow, ow / 2, ow / 2));
        match encoder.encode(&slices) {
            Ok(stream) => encoded.add(&stream.to_vec(), done),
            Err(err) => failed = Some(err.to_string()),
        }
        done += 1;
        progress((done as f32 / total as f32).min(1.0));
        failed.is_none()
    });
    let _ = std::fs::remove_file(&path);
    read?;
    if let Some(err) = failed {
        return Err(err);
    }
    if encoded.frames.is_empty() || encoded.sps.is_empty() {
        return Err(tr!("This computer can't read this video, so it is sent as it is."));
    }
    write(&s, &encoded, (ow, oh))
}

#[cfg(target_os = "linux")]
use crate::convert_gst::frames;
#[cfg(target_os = "windows")]
use crate::convert_mf::frames;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn frames(_: &Path, _: usize, _: usize, _: &mut Take<'_>) -> Result<(), String> {
    Err(tr!("This computer can't read this video, so it is sent as it is."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_and_shrinking() {
        // 4 by 2, luma 0..8 along the rows.
        let y: Vec<u8> = (0..8).collect();
        let uv = [128u8; 2];
        let p = Planes { width: 4, height: 2, y: &y, u: &uv, v: &uv, strides: [4, 2, 2] };
        assert_eq!(resample(&p, 0, 4, 2)[0], y);
        // Turned a quarter clockwise: 2 wide, 4 high, the bottom row first.
        assert_eq!(resample(&p, 90, 2, 4)[0], vec![4, 0, 5, 1, 6, 2, 7, 3]);
        assert_eq!(resample(&p, 180, 4, 2)[0], vec![7, 6, 5, 4, 3, 2, 1, 0]);
        assert_eq!(resample(&p, 270, 2, 4)[0], vec![3, 7, 2, 6, 1, 5, 0, 4]);
    }

    #[test]
    fn sizes_and_start_codes() {
        let s = Source { width: 1920, height: 1080, turn: 90, timescale: 600, deltas: vec![20], sound: None };
        assert_eq!(size_out(&s), (720, 1280));
        let units = nal_units(&[0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 4, 5]);
        assert_eq!(units, vec![&[0x67, 1, 2][..], &[0x68, 3], &[0x65, 4, 5]]);
    }
}

#[cfg(test)]
mod clips {
    use std::sync::atomic::AtomicBool;

    use super::*;

    /// Converts the HEVC clips in FLAQ_CLIPS with OpenH264 at FLAQ_H264,
    /// then plays each back: `cargo test -- --ignored converts`.
    #[test]
    #[ignore]
    fn converts() {
        let (Ok(dir), Ok(library)) = (std::env::var("FLAQ_CLIPS"), std::env::var("FLAQ_H264")) else { return };
        for name in ["hevc.mp4", "hevc.mov", "hevc-turned.mp4"] {
            let bytes = std::fs::read(format!("{dir}/{name}")).unwrap();
            let mime = if name.ends_with(".mov") { "video/quicktime" } else { "video/mp4" };
            assert!(wanted(&bytes, mime), "{name} is wanted");
            let started = std::time::Instant::now();
            let mp4 = convert(&bytes, Path::new(&library), &|_| {}).unwrap();
            let took = started.elapsed().as_secs_f32();
            assert!(!wanted(&mp4, "video/mp4"), "H.264 now");
            let clip = crate::video::open(mp4.clone()).expect("the app plays it");
            let mut n = 0;
            let library = Some(std::path::PathBuf::from(&library));
            let (tx, rx) = std::sync::mpsc::sync_channel(1000);
            crate::video::decode(
                std::sync::Arc::new(clip),
                library,
                0.0,
                tx,
                std::sync::Arc::new(AtomicBool::new(false)),
            );
            let first =
                rx.try_iter().inspect(|_| n += 1).next().map(|f| (f.image.size(0).width.0, f.image.size(0).height.0));
            n += rx.try_iter().count();
            let sound = crate::audio::decode(mp4.clone(), "mp4").map(|p| p.seconds());
            std::fs::write(format!("{dir}/out-{name}.mp4"), &mp4).unwrap();
            println!("{name}: {} bytes in {took:.1}s, {n} pictures, first {first:?}, sound {sound:?}", mp4.len());
        }
    }
}
