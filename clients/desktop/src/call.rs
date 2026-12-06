//! The call you're in, one at a time across every server as on Discord:
//! joining, the LiveKit room it connects to (media sealed end to end with
//! the call key, docs/ENCRYPTION.md#calls), your mute and deafen, and
//! leaving. Its sound is call_audio.rs's; how it looks, call_panel.rs,
//! voice_rows.rs and call_view.rs.

use std::sync::Arc;
use std::time::Duration;

use flaq_core::api::Client;
use flaq_core::call::{Call as Info, Joined};
use flaq_core::envelope::Envelope;
use flaq_core::keyring::Keyring;
use futures_util::StreamExt;
use gpui_kit::{App, AppContext, Context, Entity, Global, Task, WeakEntity};
use livekit::e2ee::key_provider::{KeyProvider, KeyProviderOptions};
use livekit::e2ee::{E2eeOptions, EncryptionType};
use livekit::options::{AudioEncoding, TrackPublishOptions};
use livekit::prelude::*;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit::webrtc::audio_stream::native::NativeAudioStream;
use livekit::webrtc::prelude::AudioFrame;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::call_audio::{Engine, FRAME, RATE};
use crate::io::{io, spawn};
use crate::sounds::{Sound, play};
use crate::workspace::Workspace;

/// The call going on, if any.
#[derive(Default)]
pub struct Calling(pub Option<Entity<Call>>);
impl Global for Calling {}

pub fn current(cx: &App) -> Option<Entity<Call>> {
    cx.try_global::<Calling>().and_then(|c| c.0.clone())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Connecting,
    Connected,
    Reconnecting,
    Failed(String),
}

/// What the room's own task tells the call.
enum Update {
    Connected(Arc<Room>),
    Status(Status),
    Quality(ConnectionQuality),
    Closed,
}

pub struct Call {
    /// The server it is on (its address), and the conversation.
    pub server: String,
    pub conv_id: i64,
    pub workspace: WeakEntity<Workspace>,
    pub status: Status,
    pub info: Info,
    pub quality: Option<ConnectionQuality>,
    /// Who is heard now, you included while your microphone is open.
    pub speaking: Vec<i64>,
    pub engine: Engine,
    /// Cameras (call_camera.rs): each person's newest picture on screen,
    /// what the room fills them from, your camera, and the tile in focus.
    pub pictures: std::collections::HashMap<i64, Arc<gpui_kit::RenderImage>>,
    pub(crate) feed: crate::call_video::Pictures,
    pub(crate) seen: std::collections::HashMap<i64, u64>,
    pub(crate) camera: Option<crate::call_video::Camera>,
    /// Go Live (call_stream.rs): your stream, and whose you watch.
    pub(crate) share: Option<crate::call_screen::Share>,
    pub(crate) stream_sound: Option<crate::stream_audio::StreamSound>,
    pub(crate) watching: crate::call_stream::Watching,
    pub focused: Option<i64>,
    pub(crate) me: i64,
    pub(crate) client: Client,
    keyring: Arc<Keyring>,
    pub(crate) room: Option<Arc<Room>>,
    keys: KeyProvider,
    pub(crate) generation: i64,
    /// Who the last key this app made was for.
    keyed_for: Vec<(i64, i64)>,
    _tasks: Vec<Task<()>>,
}

/// Whose voice a participant is: identities are "<user id>:<session>".
pub fn user_of(identity: &ParticipantIdentity) -> i64 {
    identity.as_str().split(':').next().and_then(|id| id.parse().ok()).unwrap_or_default()
}

fn index_of(generation: i64) -> i32 {
    (generation % 16) as i32
}

impl Call {
    pub fn is(&self, server: &str, conv_id: i64) -> bool {
        self.server == server && self.conv_id == conv_id
    }

    fn new(ws: &Workspace, conv_id: i64, cx: &mut Context<Self>) -> Self {
        let voice = crate::prefs::prefs(cx).voice.clone();
        let (mic, frames) = unbounded_channel();
        let engine = Engine::start(&voice, mic);
        let server = ws.client.server().to_owned();
        let mine = format!("{server}|");
        for key in voice.volumes.keys().chain(voice.hushed.iter()) {
            if let Some(uid) = key.strip_prefix(&mine).and_then(|u| u.parse().ok()) {
                engine.voices.set_volume(uid, crate::voice_menu::heard_at(&server, uid, cx));
            }
        }
        let vad = ws.can(ws.convs.get(&conv_id), "use_vad");
        engine.controls.forced_ptt.store(!vad, std::sync::atomic::Ordering::Relaxed);
        let mut seed = [0u8; 32];
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
        let keys = KeyProvider::with_shared_key(KeyProviderOptions::default(), seed.to_vec());
        let client = ws.client.clone();
        let (mute, deaf) = (voice.muted || voice.deafened, voice.deafened);
        let join = cx.spawn(async move |this, cx| {
            let joined = io(async move { flaq_core::call::join(&client, conv_id, mute, deaf).await }).await;
            let _ = this.update(cx, |call, cx| match joined {
                Ok(joined) => call.connect(joined, frames, cx),
                Err(err) => call.status = Status::Failed(err.message),
            });
        });
        Self {
            server,
            conv_id,
            workspace: ws.weak.clone(),
            status: Status::Connecting,
            info: Info::default(),
            quality: None,
            speaking: Vec::new(),
            engine,
            pictures: Default::default(),
            feed: Default::default(),
            seen: Default::default(),
            camera: None,
            share: None,
            stream_sound: None,
            watching: Default::default(),
            focused: None,
            me: ws.me.id,
            client: ws.client.clone(),
            keyring: ws.keyring.clone(),
            room: None,
            keys,
            generation: 0,
            keyed_for: Vec::new(),
            _tasks: vec![
                join,
                cx.spawn(async move |this, cx| listen_for_speaking(this, cx).await),
                cx.spawn(async move |this, cx| crate::call_camera::show_pictures(this, cx).await),
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                        if this.update(cx, |call, cx| call.check_keys(cx)).is_err() {
                            break;
                        }
                    }
                }),
            ],
        }
    }

    /// Muted and deafened by the server, which your own choices can't undo.
    pub fn held(&self) -> (bool, bool) {
        self.info.state(self.me).map_or((false, false), |s| (s.mute, s.deaf))
    }

    /// Your own mute and deafen, in this call and as the others see them.
    pub fn set_self(&mut self, muted: bool, deafened: bool, cx: &mut Context<Self>) {
        let c = &self.engine.controls;
        let (server_muted, server_deafened) = self.held();
        c.muted.store(muted || server_muted || server_deafened, std::sync::atomic::Ordering::Relaxed);
        c.deafened.store(deafened || server_deafened, std::sync::atomic::Ordering::Relaxed);
        let (client, conv_id) = (self.client.clone(), self.conv_id);
        let state = serde_json::json!({"self_mute": muted, "self_deaf": deafened});
        spawn(async move {
            let _ = flaq_core::call::set_state(&client, conv_id, state).await;
        });
        cx.notify();
    }

    fn connect(&mut self, joined: Joined, frames: UnboundedReceiver<Vec<i16>>, cx: &mut Context<Self>) {
        self.info = joined.call;
        let conv = self.workspace.upgrade().and_then(|ws| ws.read(cx).convs.get(&self.conv_id).cloned());
        let (tx, mut rx) = unbounded_channel();
        let url = flaq_core::call::rtc_url(&self.client);
        let feeds = Feeds {
            voices: self.engine.voices.clone(),
            pictures: self.feed.clone(),
            watching: self.watching.clone(),
            full_video: conv.as_ref().is_some_and(|c| c.video_quality == "full"),
            kbps: conv.map_or(64, |c| c.bitrate).max(8) as u64,
        };
        spawn(run_room(url, joined.token, self.keys.clone(), feeds, frames, tx));
        self._tasks.push(cx.spawn(async move |this, cx| {
            while let Some(update) = rx.recv().await {
                if this.update(cx, |call, cx| call.apply(update, cx)).is_err() {
                    break;
                }
            }
        }));
        self.fetch_key(cx);
    }

    fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
        match update {
            Update::Connected(room) => {
                self.room = Some(room);
                self.status = Status::Connected;
                self.send_with_current_key();
                self.rekey_if_keeper(cx);
                sound(Sound::Join, cx);
            }
            Update::Status(status) => self.status = status,
            Update::Quality(q) => self.quality = Some(q),
            Update::Closed => {
                if self.status != Status::Connecting {
                    self.end(cx);
                    return;
                }
            }
        }
        cx.notify();
    }

    /// The call as the server now has it (call.updated). Gone from it (moved
    /// elsewhere, disconnected, or joined from another device): the call ends here.
    pub fn take_info(&mut self, info: Option<Info>, cx: &mut Context<Self>) {
        let Some(info) = info.filter(|i| i.has(self.me)) else {
            if self.status != Status::Connecting || self.room.is_some() {
                self.end(cx);
            }
            return;
        };
        let (before, after) = (self.info.voice_states.len(), info.voice_states.len());
        let held = info.state(self.me).map_or((false, false), |s| (s.mute, s.deaf));
        let v = crate::prefs::prefs(cx).voice.clone();
        let c = &self.engine.controls;
        c.muted.store(v.muted || v.deafened || held.0 || held.1, std::sync::atomic::Ordering::Relaxed);
        c.deafened.store(v.deafened || held.1, std::sync::atomic::Ordering::Relaxed);
        let joined_at = self.info.state(self.me).is_some();
        // A stream that ended is no longer watched: its next needs Watch again.
        let ended: Vec<i64> = self
            .info
            .voice_states
            .iter()
            .filter(|s| s.self_stream && !info.state(s.user_id).is_some_and(|now| now.self_stream))
            .map(|s| s.user_id)
            .collect();
        self.info = info;
        for user_id in ended {
            self.watch(user_id, false, cx);
        }
        if joined_at && after != before {
            sound(if after > before { Sound::Join } else { Sound::Leave }, cx);
        }
        self.rekey_if_keeper(cx);
        cx.notify();
    }

    /// Makes the next call key when the people changed and this app has
    /// been in the call longest (docs/ENCRYPTION.md#calls).
    fn rekey_if_keeper(&mut self, cx: &mut Context<Self>) {
        let people = self.info.people();
        if self.room.is_none() || people == self.keyed_for || self.info.keeper() != Some(self.me) {
            return;
        }
        self.keyed_for = people;
        let (keyring, client, info) = (self.keyring.clone(), self.client.clone(), self.info.clone());
        cx.spawn(async move |this, cx| {
            let made = io(async move { flaq_core::call::rekey(&keyring, &client, &info).await }).await;
            let _ = this.update(cx, |call, cx| match made {
                Ok((generation, key)) => call.set_key(generation, key, cx),
                // Refused or lost: the watch below tries again.
                Err(_) => call.keyed_for.clear(),
            });
        })
        .detach();
    }

    /// Every couple of seconds: the keeper has keyed for everyone, and this
    /// app holds the newest key, fetched if its event went astray.
    fn check_keys(&mut self, cx: &mut Context<Self>) {
        if self.room.is_none() {
            return;
        }
        self.rekey_if_keeper(cx);
        if self.info.key_gen > self.generation {
            self.fetch_key(cx);
        }
    }

    /// A key sent to this app (call.key).
    pub fn take_key(&mut self, generation: i64, envelope: Envelope, cx: &mut Context<Self>) {
        if generation <= self.generation {
            return;
        }
        let (keyring, info) = (self.keyring.clone(), self.info.clone());
        cx.spawn(async move |this, cx| {
            let opened =
                io(async move { flaq_core::call::open_key(&keyring, &info, generation, &envelope).await }).await;
            if let Ok(key) = opened {
                let _ = this.update(cx, |call, cx| call.set_key(generation, key, cx));
            }
        })
        .detach();
    }

    fn fetch_key(&mut self, cx: &mut Context<Self>) {
        let (client, conv_id) = (self.client.clone(), self.conv_id);
        cx.spawn(async move |this, cx| {
            let got = io(async move { flaq_core::call::fetch_key(&client, conv_id).await }).await;
            if let Ok((generation, envelope)) = got {
                let _ = this.update(cx, |call, cx| call.take_key(generation, envelope, cx));
            }
        })
        .detach();
    }

    /// Hears with the key at once; sends with it a second later, by when
    /// everyone else has it too.
    fn set_key(&mut self, generation: i64, key: [u8; 32], cx: &mut Context<Self>) {
        if generation <= self.generation {
            return;
        }
        let first = self.generation == 0;
        self.generation = generation;
        self.keys.set_shared_key(key.to_vec(), index_of(generation));
        if first {
            self.send_with_current_key();
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = this.update(cx, |call, _| call.send_with_current_key());
        })
        .detach();
    }

    pub(crate) fn send_with_current_key(&self) {
        let Some(room) = &self.room else { return };
        if self.generation == 0 {
            return;
        }
        let me = room.local_participant().identity();
        for ((identity, _), cryptor) in room.e2ee_manager().frame_cryptors() {
            if identity == me {
                cryptor.set_key_index(index_of(self.generation));
            }
        }
    }

    /// Leaves the call, telling the server, as Disconnect does.
    pub fn hang_up(&mut self, cx: &mut Context<Self>) {
        let (client, conv_id) = (self.client.clone(), self.conv_id);
        spawn(async move {
            let _ = flaq_core::call::leave(&client, conv_id).await;
        });
        self.end(cx);
    }

    /// The call is over here: the room closed, the devices let go.
    fn end(&mut self, cx: &mut Context<Self>) {
        self.camera = None;
        self.share = None;
        self.stream_sound = None;
        if let Some(room) = self.room.take() {
            spawn(async move {
                let _ = room.close().await;
            });
        }
        sound(Sound::Leave, cx);
        let me = cx.entity();
        if current(cx).is_some_and(|c| c == me) {
            cx.set_global(Calling(None));
        }
        cx.refresh_windows();
    }
}

/// Who is heard, a few times a second, redrawn only when it changes.
async fn listen_for_speaking(this: WeakEntity<Call>, cx: &mut gpui_kit::AsyncApp) {
    loop {
        cx.background_executor().timer(Duration::from_millis(100)).await;
        let changed = this.update(cx, |call, cx| {
            let mut now = call.engine.voices.speaking();
            if call.engine.controls.open.load(std::sync::atomic::Ordering::Relaxed) {
                now.push(call.me);
            }
            now.sort_unstable();
            if now != call.speaking {
                call.speaking = now;
                cx.notify();
            }
        });
        if changed.is_err() {
            break;
        }
    }
}

/// Plays a call's sound unless App settings turned them off.
pub fn sound(which: Sound, cx: &App) {
    if !crate::prefs::prefs(cx).voice.call_sounds_off {
        play(which);
    }
}

/// The room, on the I/O runtime: connects, sends the microphone, and plays
/// whoever is heard, until it closes.
/// What the room fills as it hears and sees: voices, camera pictures; and
/// how it sends and asks: the channel's bitrate, and 720p always or not.
struct Feeds {
    voices: crate::call_audio::Voices,
    pictures: crate::call_video::Pictures,
    watching: crate::call_stream::Watching,
    full_video: bool,
    kbps: u64,
}

async fn run_room(
    url: String,
    token: String,
    keys: KeyProvider,
    feeds: Feeds,
    frames: UnboundedReceiver<Vec<i16>>,
    tx: UnboundedSender<Update>,
) {
    let mut options = RoomOptions::default();
    // Streams arrive only when watched (call_stream.rs); the rest is asked for below.
    options.auto_subscribe = false;
    options.encryption = Some(E2eeOptions { encryption_type: EncryptionType::Gcm, key_provider: keys });
    let (room, mut events) = match Room::connect(&url, &token, options).await {
        Ok(found) => found,
        Err(err) => {
            let _ = tx.send(Update::Status(Status::Failed(err.to_string())));
            return;
        }
    };
    let room = Arc::new(room);
    let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 100);
    let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
    let publish = TrackPublishOptions {
        source: TrackSource::Microphone,
        dtx: true,
        red: true,
        audio_encoding: Some(AudioEncoding { max_bitrate: feeds.kbps * 1000 }),
        ..Default::default()
    };
    let mic = LocalTrack::Audio(track);
    if let Err(err) = room.local_participant().publish_track(mic.clone(), publish.clone()).await {
        let _ = tx.send(Update::Status(Status::Failed(err.to_string())));
    }
    spawn(send_microphone(source, frames));
    crate::call_stream::subscribe_all(&room, &feeds.watching);
    let _ = tx.send(Update::Connected(room.clone()));
    while let Some(event) = events.recv().await {
        // A server mute lifted: LiveKit took the microphone away, so it goes back.
        if let RoomEvent::ParticipantPermissionChanged { participant: Participant::Local(me), .. } = &event {
            let sending = me.track_publications().values().any(|p| p.source() == TrackSource::Microphone);
            if !sending {
                let (me, mic, publish) = (me.clone(), mic.clone(), publish.clone());
                spawn(async move {
                    let _ = me.publish_track(mic, publish).await;
                });
            }
        }
        on_room_event(event, &feeds, &tx);
    }
    let _ = tx.send(Update::Closed);
}

async fn send_microphone(source: NativeAudioSource, mut frames: UnboundedReceiver<Vec<i16>>) {
    while let Some(samples) = frames.recv().await {
        let frame =
            AudioFrame { data: samples.into(), sample_rate: RATE, num_channels: 1, samples_per_channel: FRAME as u32 };
        if source.capture_frame(&frame).await.is_err() {
            break;
        }
    }
}

fn on_room_event(event: RoomEvent, feeds: &Feeds, tx: &UnboundedSender<Update>) {
    let voices = &feeds.voices;
    match event {
        RoomEvent::TrackPublished { publication, participant } => {
            let user_id = user_of(&participant.identity());
            publication.set_subscribed(crate::call_stream::wanted(publication.source(), user_id, &feeds.watching));
        }
        RoomEvent::TrackSubscribed { track: RemoteTrack::Video(video), publication, participant } => {
            let user_id = user_of(&participant.identity());
            let stream = publication.source() == TrackSource::Screenshare;
            if feeds.full_video || stream {
                publication.set_video_quality(livekit::track::VideoQuality::High);
            }
            let key = if stream { crate::call_stream::stream_key(user_id) } else { user_id };
            crate::call_camera::watch(video, key, feeds.pictures.clone());
        }
        RoomEvent::TrackUnsubscribed { track: RemoteTrack::Video(_), publication, participant } => {
            let user_id = user_of(&participant.identity());
            let stream = publication.source() == TrackSource::Screenshare;
            feeds.pictures.remove(if stream { crate::call_stream::stream_key(user_id) } else { user_id });
        }
        RoomEvent::TrackSubscribed { track: RemoteTrack::Audio(audio), publication, participant } => {
            let uid = user_of(&participant.identity());
            // A stream's sound plays at a volume of its own.
            let uid = if publication.source() == TrackSource::ScreenshareAudio { -uid } else { uid };
            let voices = voices.clone();
            spawn(async move {
                let mut stream = NativeAudioStream::new(audio.rtc_track(), RATE as i32, 1);
                while let Some(frame) = stream.next().await {
                    voices.push(uid, &frame.data);
                }
            });
        }
        RoomEvent::ParticipantDisconnected(p) => {
            let uid = user_of(&p.identity());
            voices.remove(uid);
            voices.remove(-uid);
            feeds.pictures.remove(uid);
            feeds.pictures.remove(crate::call_stream::stream_key(uid));
        }
        RoomEvent::ConnectionQualityChanged { quality, participant: Participant::Local(_) } => {
            let _ = tx.send(Update::Quality(quality));
        }
        RoomEvent::Reconnecting => {
            let _ = tx.send(Update::Status(Status::Reconnecting));
        }
        RoomEvent::Reconnected => {
            let _ = tx.send(Update::Status(Status::Connected));
        }
        _ => {}
    }
}

impl Workspace {
    /// Joins the call in this conversation, leaving any other first.
    pub fn join_call(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let server = self.client.server().to_owned();
        if let Some(call) = current(cx) {
            if call.read(cx).is(&server, conv_id) {
                return;
            }
            call.update(cx, |call, cx| call.hang_up(cx));
        }
        let call = cx.new(|cx| Call::new(self, conv_id, cx));
        cx.set_global(Calling(Some(call)));
        cx.notify();
    }

    /// call.updated: who is in a call here now, and for the call you're in,
    /// what that changes.
    pub fn on_call_updated(&mut self, conv_id: i64, info: Option<Info>, cx: &mut Context<Self>) {
        let rang = self.ringing(cx).is_some();
        let before = self.calls.get(&conv_id).cloned();
        self.tell_who_went_live(before.as_ref(), info.as_ref(), cx);
        match &info {
            Some(found) => self.calls.insert(conv_id, found.clone()),
            None => self.calls.remove(&conv_id),
        };
        if let Some(call) = self.my_call(cx).filter(|c| c.read(cx).conv_id == conv_id) {
            call.update(cx, |call, cx| call.take_info(info, cx));
        }
        self.ring_if_called(rang, cx);
        cx.notify();
    }

    /// After catching up: the call you're in, as the server has it now.
    pub fn refresh_call(&mut self, cx: &mut Context<Self>) {
        if let Some(call) = self.my_call(cx) {
            let info = self.calls.get(&call.read(cx).conv_id).cloned();
            call.update(cx, |call, cx| call.take_info(info, cx));
        }
    }

    /// call.key: a new key for the call you're in.
    pub fn on_call_key(&mut self, e: &serde_json::Value, cx: &mut Context<Self>) {
        let conv_id = e["conversation_id"].as_i64().unwrap_or_default();
        let Ok(envelope) = serde_json::from_value::<Envelope>(e["envelope"].clone()) else { return };
        let generation = e["gen"].as_i64().unwrap_or_default();
        if let Some(call) = self.my_call(cx).filter(|c| c.read(cx).conv_id == conv_id) {
            call.update(cx, |call, cx| call.take_key(generation, envelope, cx));
        }
    }

    /// Redraws with the call, whichever server it is on: the panel above
    /// your name shows it everywhere.
    pub fn watch_call(&mut self, cx: &mut Context<Self>) {
        self.call_watch = current(cx).map(|call| cx.observe(&call, |_, _, cx| cx.notify()));
        cx.notify();
    }

    /// The call in this workspace's conversation, if it is the one you're in.
    pub fn my_call(&self, cx: &App) -> Option<Entity<Call>> {
        current(cx).filter(|c| c.read(cx).server == self.client.server())
    }
}
