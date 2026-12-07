//! A stream's sound, as Discord shares it: everything the computer plays but
//! Flaq itself, or, sharing a window on Windows, that application alone.
//! On Linux each application's own output is recorded apart (`parec
//! --monitor-stream`, which PulseAudio and PipeWire's server both offer) and
//! mixed here; on Windows, WASAPI's process loopback (stream_audio_windows.rs).
//! Out comes 48 kHz stereo, ten milliseconds at a time.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::UnboundedSender;

pub const RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
/// Ten milliseconds of stereo.
pub const FRAME: usize = (RATE / 100 * CHANNELS) as usize;

/// Each application's sound waiting to be mixed, by a key of the source's.
#[derive(Clone, Default)]
pub struct Mix(Arc<Mutex<HashMap<u32, VecDeque<i16>>>>);

impl Mix {
    pub fn push(&self, key: u32, samples: &[i16]) {
        let mut all = self.0.lock().unwrap();
        let queue = all.entry(key).or_default();
        queue.extend(samples);
        let extra = queue.len().saturating_sub(FRAME * 20);
        queue.drain(..extra);
    }

    #[cfg(target_os = "linux")]
    pub fn remove(&self, key: u32) {
        self.0.lock().unwrap().remove(&key);
    }

    fn take(&self) -> Vec<i16> {
        let mut out = vec![0i32; FRAME];
        for queue in self.0.lock().unwrap().values_mut() {
            let n = FRAME.min(queue.len());
            for (o, s) in out.iter_mut().zip(queue.drain(..n)) {
                *o += s as i32;
            }
        }
        out.into_iter().map(|s| s.clamp(-32_768, 32_767) as i16).collect()
    }
}

/// The sound going out with a stream, until dropped.
pub struct StreamSound {
    stop: Arc<AtomicBool>,
}

impl Drop for StreamSound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl StreamSound {
    /// `only`: one application's process (a window shared on Windows); none
    /// for everything but Flaq.
    pub fn start(only: Option<u32>, send: UnboundedSender<Vec<i16>>) -> Self {
        let (stop, mix) = (Arc::new(AtomicBool::new(false)), Mix::default());
        let (halt, from) = (stop.clone(), mix.clone());
        std::thread::Builder::new()
            .name("flaq-stream-sound".into())
            .spawn(move || {
                let start = Instant::now();
                let mut n = 0u64;
                while !halt.load(Ordering::Relaxed) {
                    if send.send(from.take()).is_err() {
                        break;
                    }
                    n += 1;
                    std::thread::sleep(
                        (start + Duration::from_millis(n * 10)).saturating_duration_since(Instant::now()),
                    );
                }
            })
            .expect("the stream's sound thread starts");
        #[cfg(target_os = "linux")]
        linux::record(mix, stop.clone());
        #[cfg(windows)]
        crate::stream_audio_windows::record(only, mix, stop.clone());
        #[cfg(not(windows))]
        let _ = only;
        Self { stop }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::io::Read;
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::Mix;

    /// An application playing now: its stream's index, and its sink's name.
    fn playing() -> Vec<(u32, String)> {
        let json = |args: &[&str]| -> Option<serde_json::Value> {
            let out = Command::new("pactl").args(["-f", "json"]).args(args).output().ok()?;
            serde_json::from_slice(&out.stdout).ok()
        };
        let (Some(inputs), Some(sinks)) = (json(&["list", "sink-inputs"]), json(&["list", "sinks"])) else {
            return Vec::new();
        };
        let names: HashMap<u64, String> = sinks
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| Some((s["index"].as_u64()?, s["name"].as_str()?.to_owned())))
            .collect();
        inputs
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| !ours(&i["properties"]))
            .filter_map(|i| Some((i["index"].as_u64()? as u32, names.get(&i["sink"].as_u64()?)?.clone())))
            .collect()
    }

    /// Flaq's own sound (the call; its chimes, played by a child) stays out
    /// of the stream, and any other Flaq's: another copy playing this call
    /// would come back round. A stream names its process, or (cpal's) ends
    /// its node's name with it.
    fn ours(props: &serde_json::Value) -> bool {
        let me = std::process::id();
        let prop = |key: &str| props[key].as_str().unwrap_or_default();
        let named = prop("node.name").rsplit('-').next().and_then(|p| p.parse().ok());
        let pid =
            prop("application.process.id").parse().ok().or_else(|| prop("pipewire.sec.pid").parse().ok()).or(named);
        pid.is_some_and(|p: u32| p == me || parent(p) == Some(me) || is_flaq(p))
    }

    fn is_flaq(pid: u32) -> bool {
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
        let exe = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned()));
        exe.is_some_and(|exe| exe.starts_with(name.trim()) && !name.trim().is_empty())
    }

    fn parent(pid: u32) -> Option<u32> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // After the name in parentheses: the state, then the parent's id.
        stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
    }

    /// Records each application apart, looking for new and gone ones twice a second.
    pub fn record(mix: Mix, stop: Arc<AtomicBool>) {
        std::thread::spawn(move || {
            let mut children: HashMap<u32, Child> = HashMap::new();
            while !stop.load(Ordering::Relaxed) {
                let now = playing();
                // A recorder whose application stopped would go on to record
                // the whole sink: it goes with its application.
                children.retain(|index, child| {
                    let going = now.iter().any(|(i, _)| i == index) && child.try_wait().ok().flatten().is_none();
                    if !going {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    going
                });
                for (index, sink) in now {
                    if !children.contains_key(&index)
                        && let Some(child) = listen(index, &sink, mix.clone())
                    {
                        children.insert(index, child);
                    }
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            for (_, mut child) in children {
                let _ = child.kill();
                let _ = child.wait();
            }
        });
    }

    fn listen(index: u32, sink: &str, mix: Mix) -> Option<Child> {
        let mut child = Command::new("parec")
            .arg(format!("--device={sink}.monitor"))
            .arg(format!("--monitor-stream={index}"))
            .args(["--raw", "--format=s16le", "--rate=48000", "--channels=2", "--latency-msec=20"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut out = child.stdout.take()?;
        std::thread::spawn(move || {
            let mut buffer = [0u8; super::FRAME * 2];
            while let Ok(n) = out.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                let samples: Vec<i16> =
                    buffer[..n & !1].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
                mix.push(index, &samples);
            }
            mix.remove(index);
        });
        Some(child)
    }
}
