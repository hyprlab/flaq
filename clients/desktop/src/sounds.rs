//! Flaq's own sounds, made here rather than recorded: a soft two-note
//! chime for a message and a brighter three-note one for a mention; in a
//! call, rising notes for someone joining and falling ones for leaving,
//! short blips for mute and deafen, and the ring of a call coming in. Each is
//! written once as a WAV file in the cache and played by the system: on
//! Linux by PipeWire's or PulseAudio's player, on Windows by PlaySound, so
//! no audio library is bundled and both sound alike.

use std::path::PathBuf;
use std::sync::OnceLock;

const RATE: u32 = 44_100;

#[derive(Clone, Copy)]
pub enum Sound {
    Message,
    Mention,
    Join,
    Leave,
    Mute,
    Unmute,
    Deafen,
    Undeafen,
    Ring,
}

impl Sound {
    /// Its notes: (frequency in Hz, start in seconds), each ringing out.
    fn notes(self) -> &'static [(f32, f32)] {
        match self {
            Sound::Message => &[(880.0, 0.0), (1318.5, 0.09)],
            Sound::Mention => &[(987.8, 0.0), (1318.5, 0.08), (1760.0, 0.16)],
            Sound::Join => &[(587.3, 0.0), (880.0, 0.1)],
            Sound::Leave => &[(880.0, 0.0), (587.3, 0.1)],
            Sound::Mute => &[(698.5, 0.0), (523.3, 0.06)],
            Sound::Unmute => &[(523.3, 0.0), (698.5, 0.06)],
            Sound::Deafen => &[(523.3, 0.0), (392.0, 0.07), (329.6, 0.14)],
            Sound::Undeafen => &[(329.6, 0.0), (392.0, 0.07), (523.3, 0.14)],
            Sound::Ring => &[(659.3, 0.0), (830.6, 0.14), (987.8, 0.28), (1318.5, 0.42), (987.8, 0.7), (1318.5, 0.84)],
        }
    }

    fn name(self) -> &'static str {
        match self {
            Sound::Message => "message",
            Sound::Mention => "mention",
            Sound::Join => "join",
            Sound::Leave => "leave",
            Sound::Mute => "mute",
            Sound::Unmute => "unmute",
            Sound::Deafen => "deafen",
            Sound::Undeafen => "undeafen",
            Sound::Ring => "ring",
        }
    }

    /// How long it rings out, in seconds.
    fn length(self) -> f32 {
        if matches!(self, Sound::Ring) { 1.4 } else { 0.6 }
    }
}

/// The sound as 16-bit mono WAV.
fn wav(sound: Sound) -> Vec<u8> {
    let length = sound.length();
    let count = (RATE as f32 * length) as usize;
    let mut samples = vec![0f32; count];
    for (freq, start) in sound.notes() {
        let first = (start * RATE as f32) as usize;
        for (i, s) in samples.iter_mut().enumerate().skip(first) {
            let t = (i - first) as f32 / RATE as f32;
            let attack = (t / 0.004).min(1.0);
            let ring = (-t * 9.0).exp();
            let tone = (std::f32::consts::TAU * freq * t).sin() + 0.25 * (std::f32::consts::TAU * freq * 2.0 * t).sin();
            *s += 0.22 * attack * ring * tone;
        }
    }
    let pcm: Vec<i16> = samples.iter().map(|s| (s.clamp(-1.0, 1.0) * 32_767.0) as i16).collect();
    wav_of(&pcm, RATE, 1)
}

/// 16-bit samples as a WAV file.
pub fn wav_of(samples: &[i16], rate: u32, channels: u16) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2 * channels as u32).to_le_bytes());
    out.extend_from_slice(&(2 * channels).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}

fn file(sound: Sound) -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let dir = directories::BaseDirs::new()?.cache_dir().join("flaq").join("sounds");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    });
    let path = dir.as_ref()?.join(format!("{}-1.wav", sound.name()));
    if !path.exists() {
        std::fs::write(&path, wav(sound)).ok()?;
    }
    Some(path)
}

/// Plays the sound without waiting for it.
pub fn play(sound: Sound) {
    std::thread::spawn(move || {
        let Some(path) = file(sound) else { return };
        play_file(&path);
    });
}

#[cfg(not(target_os = "windows"))]
fn play_file(path: &std::path::Path) {
    for player in ["pw-play", "paplay", "aplay"] {
        let ran = std::process::Command::new(player)
            .arg(path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if ran.is_ok_and(|s| s.success()) {
            return;
        }
    }
}

#[cfg(target_os = "windows")]
fn play_file(path: &std::path::Path) {
    use std::os::windows::ffi::OsStrExt;
    type PlaySoundW = unsafe extern "system" fn(*const u16, *const core::ffi::c_void, u32) -> i32;
    const SND_FILENAME: u32 = 0x0002_0000;
    const SND_NODEFAULT: u32 = 0x0002;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: winmm.dll is part of Windows, and PlaySoundW takes a
    // NUL-terminated path; played synchronously on this thread of its own.
    unsafe {
        let Ok(lib) = libloading::Library::new("winmm.dll") else { return };
        let Ok(play) = lib.get::<PlaySoundW>(b"PlaySoundW\0") else { return };
        play(wide.as_ptr(), std::ptr::null(), SND_FILENAME | SND_NODEFAULT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_of_the_right_length() {
        let bytes = wav(Sound::Mention);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(bytes.len(), 44 + (RATE as f32 * 0.6) as usize * 2);
    }
}
