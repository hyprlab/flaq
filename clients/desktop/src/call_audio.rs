//! A call's sound: the microphone through WebRTC's audio processing (echo
//! cancellation, noise suppression, automatic gain), opened by voice
//! activity or push to talk, to the call; and everyone's voice, each at
//! their own volume, mixed to the speakers. cpal reaches the devices:
//! PulseAudio's (or PipeWire's) on Linux, WASAPI on Windows.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use flaq_core::vault::Voice;
use livekit::webrtc::native::apm::AudioProcessingModule;
use tokio::sync::mpsc::UnboundedSender;

/// Everything inside runs at this rate, in mono, ten milliseconds at a time.
pub const RATE: u32 = 48_000;
pub const FRAME: usize = (RATE / 100) as usize;
/// Hearing yourself, in App settings' microphone test.
pub const SELF_TEST: i64 = -1;
const MOST_QUEUED: usize = RATE as usize / 5;
const HANG: Duration = Duration::from_millis(300);
/// How much of a voice waits before it plays, so the gaps between packets
/// don't come out as clicks: 40 ms.
const PLAYOUT: usize = FRAME * 4;

fn f32_of(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

fn put_f32(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Ordering::Relaxed)
}

/// What the audio threads read as it changes, and what they report.
pub struct Controls {
    pub muted: AtomicBool,
    pub deafened: AtomicBool,
    pub push_to_talk: AtomicBool,
    /// Push to talk whatever the settings say: no Use Voice Activity here.
    pub forced_ptt: AtomicBool,
    /// The push-to-talk key is down.
    pub held: AtomicBool,
    release_ms: AtomicU32,
    auto: AtomicBool,
    /// The sensitivity, in tenths of a dB.
    threshold: AtomicI32,
    input_gain: AtomicU32,
    output_gain: AtomicU32,
    /// Hear yourself (the microphone test).
    pub loopback: AtomicBool,
    /// The microphone's level after processing, in tenths of a dB, and
    /// whether it is open (sending).
    pub level: AtomicI32,
    pub open: AtomicBool,
    /// Rebuild the audio processing with the settings now.
    rebuild: AtomicBool,
    processing: Mutex<(bool, bool, bool)>,
}

impl Controls {
    pub fn new(v: &Voice) -> Self {
        let c = Self {
            muted: AtomicBool::new(v.muted || v.deafened),
            deafened: AtomicBool::new(v.deafened),
            push_to_talk: AtomicBool::new(false),
            forced_ptt: AtomicBool::new(false),
            held: AtomicBool::new(false),
            release_ms: AtomicU32::new(0),
            auto: AtomicBool::new(true),
            threshold: AtomicI32::new(-500),
            input_gain: AtomicU32::new(1f32.to_bits()),
            output_gain: AtomicU32::new(1f32.to_bits()),
            loopback: AtomicBool::new(false),
            level: AtomicI32::new(-1000),
            open: AtomicBool::new(false),
            rebuild: AtomicBool::new(false),
            processing: Mutex::new((true, true, true)),
        };
        c.apply(v);
        c
    }

    /// The settings as App settings has them now.
    pub fn apply(&self, v: &Voice) {
        self.push_to_talk.store(v.push_to_talk, Ordering::Relaxed);
        self.release_ms.store(v.release_ms, Ordering::Relaxed);
        self.auto.store(v.auto_sensitivity, Ordering::Relaxed);
        self.threshold.store((v.sensitivity_db * 10.) as i32, Ordering::Relaxed);
        put_f32(&self.input_gain, v.input_volume.clamp(0., 2.));
        put_f32(&self.output_gain, v.output_volume.clamp(0., 2.));
        let wanted = (v.echo_cancellation, v.auto_gain, v.noise_suppression);
        let mut now = self.processing.lock().unwrap();
        if *now != wanted {
            *now = wanted;
            self.rebuild.store(true, Ordering::Relaxed);
        }
    }

    pub fn level_db(&self) -> f32 {
        self.level.load(Ordering::Relaxed) as f32 / 10.
    }
}

/// One person's voice on its way to the speakers.
#[derive(Default)]
struct Voice1 {
    queue: VecDeque<i16>,
    volume: f32,
    loud_at: Option<Instant>,
    /// Playing: it had PLAYOUT waiting, and hasn't run dry since.
    playing: bool,
}

/// Everyone's voices, by user id, which the call's streams fill.
#[derive(Clone, Default)]
pub struct Voices(Arc<Mutex<HashMap<i64, Voice1>>>);

impl Voices {
    /// Ten milliseconds (or more) of someone's voice, as it arrives.
    pub fn push(&self, user_id: i64, samples: &[i16]) {
        let mut all = self.0.lock().unwrap();
        let v = all.entry(user_id).or_insert_with(|| Voice1 { volume: 1., ..Default::default() });
        v.queue.extend(samples);
        let extra = v.queue.len().saturating_sub(MOST_QUEUED);
        v.queue.drain(..extra);
        if rms_db(samples) > -45. {
            v.loud_at = Some(Instant::now());
        }
    }

    pub fn set_volume(&self, user_id: i64, volume: f32) {
        let mut all = self.0.lock().unwrap();
        all.entry(user_id).or_default().volume = volume.clamp(0., 2.);
    }

    pub fn remove(&self, user_id: i64) {
        self.0.lock().unwrap().remove(&user_id);
    }

    /// Who was heard in the last quarter second.
    pub fn speaking(&self) -> Vec<i64> {
        let all = self.0.lock().unwrap();
        let recent = |v: &Voice1| v.loud_at.is_some_and(|t| t.elapsed() < Duration::from_millis(250));
        all.iter().filter(|(_, v)| recent(v)).map(|(id, _)| *id).collect()
    }

    /// `out.len()` samples of everyone together.
    fn mix(&self, out: &mut [f32]) {
        out.fill(0.);
        let mut all = self.0.lock().unwrap();
        for v in all.values_mut() {
            v.playing = v.playing || v.queue.len() >= PLAYOUT;
            if !v.playing {
                continue;
            }
            let n = out.len().min(v.queue.len());
            for (o, s) in out.iter_mut().zip(v.queue.drain(..n)) {
                *o += s as f32 / 32_768. * v.volume;
            }
            v.playing = !v.queue.is_empty();
        }
    }
}

pub fn rms_db(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return -100.;
    }
    let sum: f64 = samples.iter().map(|s| (*s as f64 / 32_768.).powi(2)).sum();
    (10. * (sum / samples.len() as f64).log10()).max(-100.) as f32
}

/// Samples waiting for the processing thread: from the microphone, and
/// what was played (the echo canceller's reference).
#[derive(Clone, Default)]
struct Queue(Arc<Mutex<VecDeque<i16>>>);

impl Queue {
    fn push(&self, samples: impl IntoIterator<Item = i16>) {
        let mut q = self.0.lock().unwrap();
        q.extend(samples);
        let extra = q.len().saturating_sub(RATE as usize);
        q.drain(..extra);
    }

    fn frame(&self) -> Option<Vec<i16>> {
        let mut q = self.0.lock().unwrap();
        (q.len() >= FRAME).then(|| q.drain(..FRAME).collect())
    }
}

/// From one rate to another, a sample at a time, by straight lines.
struct Resampler {
    step: f64,
    pos: f64,
    last: f32,
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        Self { step: from as f64 / to as f64, pos: 0., last: 0. }
    }

    fn run(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if (self.step - 1.).abs() < f64::EPSILON {
            out.extend_from_slice(input);
            return;
        }
        for &s in input {
            while self.pos < 1. {
                out.push(self.last + (s - self.last) * self.pos as f32);
                self.pos += self.step;
            }
            self.pos -= 1.;
            self.last = s;
        }
    }
}

/// The devices' streams and the processing thread; dropped, all stop.
pub struct Engine {
    pub controls: Arc<Controls>,
    pub voices: Voices,
    stop: Arc<AtomicBool>,
    _input: Option<cpal::Stream>,
    _output: Option<cpal::Stream>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Engine {
    /// Starts the devices chosen in `v`, sending each processed ten
    /// milliseconds of microphone to `send` (silence while closed).
    pub fn start(v: &Voice, send: UnboundedSender<Vec<i16>>) -> Self {
        let controls = Arc::new(Controls::new(v));
        let (voices, stop) = (Voices::default(), Arc::new(AtomicBool::new(false)));
        let (captured, played) = (Queue::default(), Queue::default());
        let host = cpal::default_host();
        let input = pick(&host, &v.input_device, true).and_then(|d| open_input(&d, captured.clone()));
        let output = pick(&host, &v.output_device, false)
            .and_then(|d| open_output(&d, voices.clone(), played.clone(), controls.clone()));
        if input.is_none() || output.is_none() {
            eprintln!("flaq: call audio: microphone {}, speakers {}", input.is_some(), output.is_some());
        }
        let (c, vs, s) = (controls.clone(), voices.clone(), stop.clone());
        std::thread::Builder::new()
            .name("flaq-call-audio".into())
            .spawn(move || process(c, vs, captured, played, send, s))
            .expect("the call's audio thread starts");
        Self { controls, voices, stop, _input: input, _output: output }
    }
}

/// The input or output devices' names, for App settings.
pub fn device_names(input: bool) -> Vec<String> {
    let host = cpal::default_host();
    let found = if input { host.input_devices() } else { host.output_devices() };
    found.map(|all| all.filter_map(|d| d.description().ok().map(|n| n.name().to_owned())).collect()).unwrap_or_default()
}

fn pick(host: &cpal::Host, name: &str, input: bool) -> Option<cpal::Device> {
    let named = |d: &cpal::Device| d.description().is_ok_and(|n| n.name() == name);
    let chosen = if name.is_empty() {
        None
    } else if input {
        host.input_devices().ok().and_then(|mut all| all.find(named))
    } else {
        host.output_devices().ok().and_then(|mut all| all.find(named))
    };
    chosen.or_else(|| if input { host.default_input_device() } else { host.default_output_device() })
}

/// The device's own format, at 48 kHz when it offers it.
fn config_of(device: &cpal::Device, input: bool) -> Option<cpal::SupportedStreamConfig> {
    let ranges: Vec<_> = if input {
        device.supported_input_configs().ok()?.collect()
    } else {
        device.supported_output_configs().ok()?.collect()
    };
    let f32_at_48k = ranges.iter().find(|r| {
        r.sample_format() == cpal::SampleFormat::F32 && r.min_sample_rate() <= RATE && r.max_sample_rate() >= RATE
    });
    if let Some(range) = f32_at_48k {
        return Some(range.with_sample_rate(RATE));
    }
    if input { device.default_input_config().ok() } else { device.default_output_config().ok() }
}

/// A config for `config`'s device with a 20 ms buffer where the device
/// takes one: left to its default, PulseAudio buffers two seconds.
fn low_latency(config: &cpal::SupportedStreamConfig) -> cpal::StreamConfig {
    let mut chosen = config.config();
    if let cpal::SupportedBufferSize::Range { min, max } = *config.buffer_size() {
        chosen.buffer_size = cpal::BufferSize::Fixed((config.sample_rate() / 50).clamp(min, max));
    }
    chosen
}

fn open_input(device: &cpal::Device, captured: Queue) -> Option<cpal::Stream> {
    let config = config_of(device, true)?;
    let channels = config.channels() as usize;
    let mut resample = Resampler::new(config.sample_rate(), RATE);
    let mut mono = Vec::new();
    let mut take = move |data: &[f32]| {
        let down: Vec<f32> = data.chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32).collect();
        mono.clear();
        resample.run(&down, &mut mono);
        captured.push(mono.iter().map(|s| (s.clamp(-1., 1.) * 32_767.) as i16));
    };
    let fail = |err| eprintln!("flaq: microphone: {err}");
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => {
            device.build_input_stream(low_latency(&config), move |d: &[f32], _| take(d), fail, None)
        }
        cpal::SampleFormat::I16 => device.build_input_stream(
            low_latency(&config),
            move |d: &[i16], _| take(&d.iter().map(|s| *s as f32 / 32_768.).collect::<Vec<_>>()),
            fail,
            None,
        ),
        _ => return None,
    }
    .ok()?;
    stream.play().ok()?;
    Some(stream)
}

fn open_output(device: &cpal::Device, voices: Voices, played: Queue, c: Arc<Controls>) -> Option<cpal::Stream> {
    let config = config_of(device, false)?;
    let (channels, rate) = (config.channels() as usize, config.sample_rate());
    let mut resample = Resampler::new(RATE, rate);
    let (mut mixed, mut out) = (Vec::new(), Vec::new());
    let mut fill = move |frames: usize| -> Vec<f32> {
        let wanted = (frames as u64 * RATE as u64).div_ceil(rate as u64) as usize;
        mixed.resize(wanted, 0.);
        voices.mix(&mut mixed);
        let gain = if c.deafened.load(Ordering::Relaxed) { 0. } else { f32_of(&c.output_gain) };
        mixed.iter_mut().for_each(|s| *s = (*s * gain).clamp(-1., 1.));
        played.push(mixed.iter().map(|s| (s * 32_767.) as i16));
        out.clear();
        resample.run(&mixed, &mut out);
        out.resize(frames, 0.);
        out.clone()
    };
    let fail = |err| eprintln!("flaq: speakers: {err}");
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            low_latency(&config),
            move |d: &mut [f32], _| {
                let mono = fill(d.len() / channels);
                d.chunks_mut(channels).zip(mono).for_each(|(f, s)| f.fill(s));
            },
            fail,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            low_latency(&config),
            move |d: &mut [i16], _| {
                let mono = fill(d.len() / channels);
                d.chunks_mut(channels).zip(mono).for_each(|(f, s)| f.fill((s * 32_767.) as i16));
            },
            fail,
            None,
        ),
        _ => return None,
    }
    .map_err(|err| eprintln!("flaq: speakers: {err}"))
    .ok()?;
    stream.play().map_err(|err| eprintln!("flaq: speakers: {err}")).ok()?;
    Some(stream)
}

fn processor(c: &Controls) -> AudioProcessingModule {
    let (echo, gain, noise) = *c.processing.lock().unwrap();
    let mut apm = AudioProcessingModule::new(echo, gain, true, noise);
    let _ = apm.set_stream_delay_ms(40);
    apm
}

/// Whether the microphone is open now: push to talk held (or just let
/// go), or a voice above the sensitivity (or was, a moment ago).
struct Gate {
    floor: f32,
    loud_at: Option<Instant>,
    held_at: Option<Instant>,
}

impl Gate {
    fn open(&mut self, c: &Controls, level: f32) -> bool {
        if c.push_to_talk.load(Ordering::Relaxed) || c.forced_ptt.load(Ordering::Relaxed) {
            if c.held.load(Ordering::Relaxed) || crate::ptt_global::held() {
                self.held_at = Some(Instant::now());
            }
            let release = Duration::from_millis(c.release_ms.load(Ordering::Relaxed) as u64);
            return self.held_at.is_some_and(|t| t.elapsed() <= release);
        }
        // The noise floor falls at once and rises slowly.
        self.floor = if level < self.floor { level } else { self.floor + 0.02 };
        let threshold = if c.auto.load(Ordering::Relaxed) {
            (self.floor + 12.).clamp(-60., -25.)
        } else {
            c.threshold.load(Ordering::Relaxed) as f32 / 10.
        };
        if level > threshold {
            self.loud_at = Some(Instant::now());
        }
        self.loud_at.is_some_and(|t| t.elapsed() < HANG)
    }
}

fn process(
    c: Arc<Controls>,
    voices: Voices,
    captured: Queue,
    played: Queue,
    send: UnboundedSender<Vec<i16>>,
    stop: Arc<AtomicBool>,
) {
    let mut apm = processor(&c);
    let mut gate = Gate { floor: -60., loud_at: None, held_at: None };
    while !stop.load(Ordering::Relaxed) {
        if c.rebuild.swap(false, Ordering::Relaxed) {
            apm = processor(&c);
        }
        while let Some(mut frame) = played.frame() {
            let _ = apm.process_reverse_stream(&mut frame, RATE as i32, 1);
        }
        let mut worked = false;
        while let Some(mut frame) = captured.frame() {
            worked = true;
            let gain = f32_of(&c.input_gain);
            frame.iter_mut().for_each(|s| *s = (*s as f32 * gain).clamp(-32_768., 32_767.) as i16);
            let _ = apm.process_stream(&mut frame, RATE as i32, 1);
            let level = rms_db(&frame);
            c.level.store((level * 10.) as i32, Ordering::Relaxed);
            let open = gate.open(&c, level) && !c.muted.load(Ordering::Relaxed);
            c.open.store(open, Ordering::Relaxed);
            if c.loopback.load(Ordering::Relaxed) {
                voices.push(SELF_TEST, &frame);
            }
            // Nobody listening (the microphone test) is no reason to stop:
            // dropping the engine is.
            let _ = send.send(if open { frame } else { vec![0; FRAME] });
        }
        if !worked {
            std::thread::sleep(Duration::from_millis(4));
        }
    }
}
