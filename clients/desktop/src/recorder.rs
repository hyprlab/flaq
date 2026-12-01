//! Recording a voice message: the microphone at 48 kHz, one channel, as
//! 16-bit samples, taken on Linux from PipeWire's or PulseAudio's recorder
//! (or ALSA's) and on Windows from the waveIn API; then encoded to Opus in
//! Ogg by opus-pure, the format voice messages are sent in, sealed like any
//! file. Nothing is bundled and nothing leaves the computer unsealed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const RATE: u32 = 48_000;
/// Discord's limit on a voice message.
pub const LONGEST: f32 = 20.0 * 60.0;

pub struct Recording {
    pub started: Instant,
    samples: Arc<Mutex<Vec<i16>>>,
    stop: Arc<AtomicBool>,
}

impl Recording {
    pub fn seconds(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    /// Stops, and gives what was recorded.
    pub fn finish(self) -> Vec<i16> {
        self.stop.store(true, Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(120));
        std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn cancel(self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Starts recording, or says why it can't.
pub fn start() -> Result<Recording, String> {
    let samples = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    capture(samples.clone(), stop.clone())?;
    Ok(Recording { started: Instant::now(), samples, stop })
}

#[cfg(not(target_os = "windows"))]
fn capture(samples: Arc<Mutex<Vec<i16>>>, stop: Arc<AtomicBool>) -> Result<(), String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let rate = RATE.to_string();
    let recorders: [(&str, Vec<String>); 3] = [
        (
            "pw-record",
            vec![
                "--rate".into(),
                rate.clone(),
                "--channels".into(),
                "1".into(),
                "--format".into(),
                "s16".into(),
                "-".into(),
            ],
        ),
        ("parecord", vec!["--raw".into(), format!("--rate={rate}"), "--channels=1".into(), "--format=s16le".into()]),
        (
            "arecord",
            vec![
                "-q".into(),
                "-t".into(),
                "raw".into(),
                "-f".into(),
                "S16_LE".into(),
                "-r".into(),
                rate,
                "-c".into(),
                "1".into(),
            ],
        ),
    ];
    let mut child = recorders
        .iter()
        .find_map(|(cmd, args)| Command::new(cmd).args(args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok())
        .ok_or_else(|| tr!("No microphone recorder was found. Install PipeWire or PulseAudio's tools."))?;
    let mut out = child.stdout.take().ok_or_else(|| tr!("The recorder didn't start."))?;
    std::thread::spawn(move || {
        let mut buf = [0u8; 4800];
        while !stop.load(Ordering::Relaxed) {
            let Ok(n) = out.read(&mut buf) else { break };
            if n == 0 {
                break;
            }
            let mut held = samples.lock().unwrap_or_else(|e| e.into_inner());
            held.extend(buf[..n - n % 2].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)));
        }
        let _ = child.kill();
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(target_os = "windows")]
fn capture(samples: Arc<Mutex<Vec<i16>>>, stop: Arc<AtomicBool>) -> Result<(), String> {
    #[repr(C)]
    struct WaveFormat {
        tag: u16,
        channels: u16,
        rate: u32,
        bytes_per_second: u32,
        block: u16,
        bits: u16,
        extra: u16,
    }
    #[repr(C)]
    struct Header {
        data: *mut u8,
        length: u32,
        recorded: u32,
        user: usize,
        flags: u32,
        loops: u32,
        next: *mut Header,
        reserved: usize,
    }
    type Open = unsafe extern "system" fn(*mut isize, u32, *const WaveFormat, usize, usize, u32) -> u32;
    type WithHeader = unsafe extern "system" fn(isize, *mut Header, u32) -> u32;
    type Plain = unsafe extern "system" fn(isize) -> u32;
    const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    const DONE: u32 = 0x1;
    const BUFFERS: usize = 4;
    const BYTES: usize = 9_600; // 100 ms

    // SAFETY: winmm.dll is part of Windows; each call follows the waveIn
    // documentation, and the buffers and headers outlive the device, which
    // is reset and closed before they are freed on this thread.
    let opened = unsafe {
        let lib = libloading::Library::new("winmm.dll").map_err(|e| e.to_string())?;
        let open: Open = *lib.get(b"waveInOpen\0").map_err(|e| e.to_string())?;
        let format =
            WaveFormat { tag: 1, channels: 1, rate: RATE, bytes_per_second: RATE * 2, block: 2, bits: 16, extra: 0 };
        let mut device: isize = 0;
        if open(&mut device, WAVE_MAPPER, &format, 0, 0, 0) != 0 {
            return Err(tr!("No microphone could be opened."));
        }
        (lib, device)
    };
    std::thread::spawn(move || {
        let (lib, device) = opened;
        // SAFETY: as above.
        unsafe {
            let (Ok(prepare), Ok(add), Ok(start), Ok(reset), Ok(unprepare), Ok(close)) = (
                lib.get::<WithHeader>(b"waveInPrepareHeader\0"),
                lib.get::<WithHeader>(b"waveInAddBuffer\0"),
                lib.get::<Plain>(b"waveInStart\0"),
                lib.get::<Plain>(b"waveInReset\0"),
                lib.get::<WithHeader>(b"waveInUnprepareHeader\0"),
                lib.get::<Plain>(b"waveInClose\0"),
            ) else {
                return;
            };
            let size = std::mem::size_of::<Header>() as u32;
            let mut memory: Vec<Vec<u8>> = (0..BUFFERS).map(|_| vec![0u8; BYTES]).collect();
            let mut headers: Vec<Header> = memory
                .iter_mut()
                .map(|m| Header {
                    data: m.as_mut_ptr(),
                    length: BYTES as u32,
                    recorded: 0,
                    user: 0,
                    flags: 0,
                    loops: 0,
                    next: std::ptr::null_mut(),
                    reserved: 0,
                })
                .collect();
            for h in headers.iter_mut() {
                prepare(device, h, size);
                add(device, h, size);
            }
            start(device);
            while !stop.load(Ordering::Relaxed) {
                for h in headers.iter_mut() {
                    if h.flags & DONE != 0 {
                        let got = std::slice::from_raw_parts(h.data, h.recorded as usize);
                        let mut held = samples.lock().unwrap_or_else(|e| e.into_inner());
                        held.extend(got.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)));
                        drop(held);
                        h.flags &= !DONE;
                        add(device, h, size);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            reset(device);
            for h in headers.iter_mut() {
                unprepare(device, h, size);
            }
            close(device);
        }
    });
    Ok(())
}

/// Samples to an Ogg Opus file, made for speech.
pub fn encode(samples: &[i16]) -> Option<Vec<u8>> {
    use opus_pure::{Application, MAX_PACKET_BYTES, OggOpusWriter, OpusEncoder, OpusHead};
    let frame = (RATE / 50) as usize;
    let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).ok()?;
    encoder.bitrate_bps = 32_000;
    let head = OpusHead::for_encoder(&encoder, RATE);
    let pre_skip = head.pre_skip as usize;
    let mut out = Vec::new();
    let mut writer = OggOpusWriter::new(&mut out, head).ok()?;
    let pcm: Vec<f32> = samples.iter().map(|s| *s as f32 / 32_768.0).collect();
    let frames = (pcm.len() + pre_skip).div_ceil(frame);
    let final_granule = (pre_skip + pcm.len()) as u64;
    let mut packet = vec![0u8; MAX_PACKET_BYTES];
    let mut block = vec![0.0f32; frame];
    for i in 0..frames {
        let start = (i * frame).min(pcm.len());
        let end = (start + frame).min(pcm.len());
        block[..end - start].copy_from_slice(&pcm[start..end]);
        block[end - start..].fill(0.0);
        let n = encoder.encode(&block, frame, &mut packet).ok()?;
        if i + 1 == frames {
            let duration = final_granule.saturating_sub(writer.granule() as u64);
            writer.write_packet_with_duration(&packet[..n], duration as u32).ok()?;
        } else {
            writer.write_packet(&packet[..n]).ok()?;
        }
    }
    writer.finish().ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_recording_encodes_and_plays_back() {
        let samples: Vec<i16> = (0..48_000).map(|i| ((i as f32 / 20.0).sin() * 8000.0) as i16).collect();
        let ogg = super::encode(&samples).expect("it encodes");
        let pcm = crate::audio::decode(ogg, "ogg").expect("it decodes");
        assert!((pcm.seconds() - 1.0).abs() < 0.05, "{}", pcm.seconds());
    }
}
