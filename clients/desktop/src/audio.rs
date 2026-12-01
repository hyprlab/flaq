//! Playing sound files and voice messages in the app, as Discord does: one
//! at a time, from any point. A file is decoded here (symphonia: MP3, AAC,
//! FLAC, Vorbis, WAV) to 16-bit samples, so playing is the same on Linux and
//! Windows; the samples go to the system: on Linux into PipeWire's or
//! PulseAudio's player (or ALSA's), on Windows into PlaySound, from a WAV of
//! the part still to play. Where playback is is kept by the clock.

#[cfg(not(target_os = "windows"))]
use std::io::Write;
use std::process::Child;
#[cfg(not(target_os = "windows"))]
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// A sound, decoded: interleaved samples, and how to read them.
pub struct Pcm {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

impl Pcm {
    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / (self.rate as f32 * self.channels.max(1) as f32)
    }

    /// The loudness of `bars` stretches, 0 to 1, for a waveform.
    pub fn waveform(&self, bars: usize) -> Vec<f32> {
        let per = (self.samples.len() / bars.max(1)).max(1);
        let peaks: Vec<f32> = self
            .samples
            .chunks(per)
            .take(bars)
            .map(|c| (c.iter().map(|s| (*s as f32).powi(2)).sum::<f32>() / c.len() as f32).sqrt())
            .collect();
        let top = peaks.iter().copied().fold(1.0, f32::max);
        peaks.into_iter().map(|p| (p / top).clamp(0.06, 1.0)).collect()
    }
}

/// Decodes a sound file's bytes; `ext` hints at its kind. Opus goes to
/// opus-pure (from Ogg, or from WebM as symphonia reads it), the rest to
/// symphonia; a video's sound is its first audio track.
pub fn decode(bytes: Vec<u8>, ext: &str) -> Option<Pcm> {
    if matches!(ext, "opus" | "ogg" | "oga")
        && let Some(pcm) = opus(&bytes)
    {
        return Some(pcm);
    }
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| {
            t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some()
        })?
        .clone();
    if track.codec_params.codec == symphonia::core::codecs::CODEC_TYPE_OPUS {
        return opus_track(format.as_mut(), &track);
    }
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).ok()?;
    let (mut rate, mut channels, mut samples) = (track.codec_params.sample_rate.unwrap_or(44_100), 0u16, Vec::new());
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track.id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let spec = *decoded.spec();
        (rate, channels) = (spec.rate, spec.channels.count() as u16);
        let mut buffer = SampleBuffer::<i16>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        samples.extend_from_slice(buffer.samples());
    }
    (!samples.is_empty()).then_some(Pcm { rate, channels: channels.max(1), samples })
}

/// An Ogg Opus file, as 48 kHz samples.
fn opus(bytes: &[u8]) -> Option<Pcm> {
    use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, Trim};
    let mut reader = OggOpusReader::new(std::io::Cursor::new(bytes)).ok()?;
    let channels = reader.head().channel_count as usize;
    let mut decoder = reader.head().decoder(48_000).ok()?;
    let mut trim = Trim::new(reader.head(), 48_000, channels).ok()?;
    let mut block = vec![0.0f32; MAX_PACKET_SAMPLES * channels];
    let mut samples = Vec::new();
    for packet in reader.packets() {
        let packet = packet.ok()?;
        let n = decoder.decode(&packet.data, MAX_PACKET_SAMPLES, &mut block).ok()?;
        samples
            .extend(trim.keep(&packet, &block[..n * channels]).iter().map(|s| (s.clamp(-1.0, 1.0) * 32_767.0) as i16));
    }
    (!samples.is_empty()).then_some(Pcm { rate: 48_000, channels: channels as u16, samples })
}

/// An Opus track inside another container (WebM), as 48 kHz samples, less
/// the samples its header says to skip at the start.
fn opus_track(
    format: &mut dyn symphonia::core::formats::FormatReader,
    track: &symphonia::core::formats::Track,
) -> Option<Pcm> {
    use opus_pure::{MAX_PACKET_SAMPLES, OpusDecoder};
    let head = track.codec_params.extra_data.as_deref().filter(|h| h.starts_with(b"OpusHead") && h.len() >= 12);
    let channels = head.map_or(track.codec_params.channels.map_or(2, |c| c.count()), |h| h[9] as usize).clamp(1, 2);
    let skip = head.map_or(0, |h| u16::from_le_bytes([h[10], h[11]]) as usize) * channels;
    let mut decoder = OpusDecoder::new(48_000, channels).ok()?;
    let mut block = vec![0.0f32; MAX_PACKET_SAMPLES * channels];
    let mut samples = Vec::new();
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track.id {
            continue;
        }
        let Ok(n) = decoder.decode(&packet.data, MAX_PACKET_SAMPLES, &mut block) else { continue };
        samples.extend(block[..n * channels].iter().map(|s| (s.clamp(-1.0, 1.0) * 32_767.0) as i16));
    }
    samples.drain(..skip.min(samples.len()));
    (!samples.is_empty()).then_some(Pcm { rate: 48_000, channels: channels as u16, samples })
}

/// What is playing: which file, from where, since when.
pub struct Playing {
    pub file_id: i64,
    pub from: f32,
    pub started: Instant,
    pub length: f32,
}

impl Playing {
    pub fn at(&self) -> f32 {
        (self.from + self.started.elapsed().as_secs_f32()).min(self.length)
    }

    pub fn done(&self) -> bool {
        self.at() >= self.length
    }
}

static SINK: Mutex<Option<Child>> = Mutex::new(None);

/// Stops whatever is playing.
pub fn stop() {
    if let Some(mut child) = SINK.lock().ok().and_then(|mut s| s.take()) {
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(target_os = "windows")]
    play_wav(None);
}

/// Plays `pcm` from `from` seconds, stopping anything else first.
pub fn play(pcm: Arc<Pcm>, from: f32) {
    stop();
    let start = ((from.max(0.0) * pcm.rate as f32) as usize * pcm.channels as usize).min(pcm.samples.len());
    #[cfg(not(target_os = "windows"))]
    {
        let (rate, channels) = (pcm.rate.to_string(), pcm.channels.to_string());
        let players: [(&str, Vec<String>); 3] = [
            (
                "pw-cat",
                vec![
                    "--playback".into(),
                    "--raw".into(),
                    "--format".into(),
                    "s16".into(),
                    "--rate".into(),
                    rate.clone(),
                    "--channels".into(),
                    channels.clone(),
                    "-".into(),
                ],
            ),
            (
                "pacat",
                vec![
                    "--raw".into(),
                    "--format=s16le".into(),
                    format!("--rate={rate}"),
                    format!("--channels={channels}"),
                ],
            ),
            (
                "aplay",
                vec![
                    "-q".into(),
                    "-t".into(),
                    "raw".into(),
                    "-f".into(),
                    "S16_LE".into(),
                    "-r".into(),
                    rate,
                    "-c".into(),
                    channels,
                ],
            ),
        ];
        let child = players.iter().find_map(|(cmd, args)| {
            Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()
        });
        let Some(mut child) = child else { return };
        let Some(mut input) = child.stdin.take() else { return };
        if let Ok(mut sink) = SINK.lock() {
            *sink = Some(child);
        }
        std::thread::spawn(move || {
            for chunk in pcm.samples[start..].chunks(4096) {
                let bytes: Vec<u8> = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
                if input.write_all(&bytes).is_err() {
                    return;
                }
            }
        });
    }
    #[cfg(target_os = "windows")]
    {
        let wav = crate::sounds::wav_of(&pcm.samples[start..], pcm.rate, pcm.channels);
        let path = std::env::temp_dir().join("flaq-playing.wav");
        if std::fs::write(&path, wav).is_ok() {
            play_wav(Some(&path));
        }
    }
}

#[cfg(target_os = "windows")]
fn play_wav(path: Option<&std::path::Path>) {
    use std::os::windows::ffi::OsStrExt;
    type PlaySoundW = unsafe extern "system" fn(*const u16, *const core::ffi::c_void, u32) -> i32;
    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_FILENAME: u32 = 0x0002_0000;
    let wide: Option<Vec<u16>> = path.map(|p| p.as_os_str().encode_wide().chain(Some(0)).collect());
    // SAFETY: winmm.dll is part of Windows; PlaySoundW takes a NUL-terminated
    // path, or null to stop what is playing.
    unsafe {
        let Ok(lib) = libloading::Library::new("winmm.dll") else { return };
        let Ok(play) = lib.get::<PlaySoundW>(b"PlaySoundW\0") else { return };
        match &wide {
            Some(w) => play(w.as_ptr(), std::ptr::null(), SND_FILENAME | SND_ASYNC | SND_NODEFAULT),
            None => play(std::ptr::null(), std::ptr::null(), 0),
        };
        // The library stays loaded while the sound plays.
        std::mem::forget(lib);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_a_wav_and_draws_its_waveform() {
        let samples: Vec<i16> = (0..8000).map(|i| if i < 4000 { 1000 } else { 8000 }).collect();
        let bytes = crate::sounds::wav_of(&samples, 8000, 1);
        let pcm = decode(bytes, "wav").expect("a WAV decodes");
        assert_eq!((pcm.rate, pcm.channels, pcm.samples.len()), (8000, 1, 8000));
        assert!((pcm.seconds() - 1.0).abs() < 0.01);
        let bars = pcm.waveform(4);
        assert!(bars[0] < bars[3] && (bars[3] - 1.0).abs() < 0.01);
    }
}
