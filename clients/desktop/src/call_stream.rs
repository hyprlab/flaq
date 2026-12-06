//! Go Live in the call you're in, as Discord has it: sharing a screen or a
//! window at the resolution and frame rate chosen (up to the admin's
//! highest), sealed like the rest; and others' streams, which arrive only
//! once you choose Watch Stream, each shown apart from their camera.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use gpui_kit::Context;
use livekit::options::{TrackPublishOptions, VideoEncoding};
use livekit::prelude::*;
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};

use crate::call::{Call, user_of};
use crate::call_screen::{Pick, Share};
use crate::io::spawn;
use crate::workspace::Workspace;

/// A stream's resolution, as its lines (720, 1080, 1440, or 2160 for
/// Source), and frame rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    pub lines: u32,
    pub fps: u32,
}

impl Quality {
    pub fn size(self) -> (u32, u32) {
        (self.lines * 16 / 9, self.lines)
    }

    /// Enough for the picture to stay sharp: more for more lines and frames.
    fn bitrate(self) -> u64 {
        let base = match self.lines {
            0..=720 => 2_500_000,
            721..=1080 => 4_500_000,
            1081..=1440 => 8_000_000,
            _ => 15_000_000,
        };
        if self.fps > 30 { base * 3 / 2 } else { base }
    }
}

/// Streams are kept apart from cameras by the person's id, negated.
pub fn stream_key(user_id: i64) -> i64 {
    -user_id
}

/// The people whose streams are being watched, shared with the room's task.
#[derive(Clone, Default)]
pub struct Watching(pub Arc<Mutex<HashSet<i64>>>);

impl Watching {
    pub fn has(&self, user_id: i64) -> bool {
        self.0.lock().unwrap().contains(&user_id)
    }
}

/// What the room receives without asking: voices and cameras; a stream and
/// its sound only while watched.
pub fn wanted(source: TrackSource, user_id: i64, watching: &Watching) -> bool {
    match source {
        TrackSource::Screenshare | TrackSource::ScreenshareAudio => watching.has(user_id),
        _ => true,
    }
}

/// Subscribes to what is wanted from everyone in the room now.
pub fn subscribe_all(room: &Room, watching: &Watching) {
    for participant in room.remote_participants().values() {
        let user_id = user_of(&participant.identity());
        for publication in participant.track_publications().values() {
            publication.set_subscribed(wanted(publication.source(), user_id, watching));
        }
    }
}

impl Call {
    pub fn streaming(&self) -> bool {
        self.share.is_some()
    }

    /// Goes live with `pick` at `quality`, or stops (None).
    pub fn go_live(&mut self, pick: Option<(Pick, Quality)>, cx: &mut Context<Self>) {
        self.share = None;
        if let Some(room) = self.room.clone() {
            spawn(unpublish(room, TrackSource::Screenshare));
        }
        let live = pick.is_some();
        if let Some((pick, quality)) = pick {
            let (w, h) = quality.size();
            let source = crate::io::within(|| NativeVideoSource::new(VideoResolution { width: w, height: h }, true));
            let shown = stream_key(self.me);
            self.share = Some(Share::start(pick, (w, h), quality.fps, source.clone(), self.feed.clone(), shown));
            if let Some(room) = self.room.clone() {
                spawn(publish(room, source, quality, self.generation));
            }
        }
        let (client, conv_id) = (self.client.clone(), self.conv_id);
        spawn(async move {
            let _ = flaq_core::call::set_state(&client, conv_id, serde_json::json!({"self_stream": live})).await;
        });
        cx.notify();
    }

    /// Watches someone's stream, or stops watching it.
    pub fn watch(&mut self, user_id: i64, on: bool, cx: &mut Context<Self>) {
        let changed = {
            let mut watching = self.watching.0.lock().unwrap();
            if on { watching.insert(user_id) } else { watching.remove(&user_id) }
        };
        if !changed {
            return;
        }
        if !on {
            self.feed.remove(stream_key(user_id));
        }
        if let Some(room) = self.room.clone() {
            let watching = self.watching.clone();
            spawn(async move { subscribe_all(&room, &watching) });
        }
        cx.notify();
    }

    pub fn is_watching(&self, user_id: i64) -> bool {
        self.watching.has(user_id)
    }
}

async fn publish(room: Arc<Room>, source: NativeVideoSource, quality: Quality, generation: i64) {
    let track = LocalVideoTrack::create_video_track("screen", RtcVideoSource::Native(source));
    let options = TrackPublishOptions {
        source: TrackSource::Screenshare,
        video_encoding: Some(VideoEncoding { max_bitrate: quality.bitrate(), max_framerate: quality.fps as f64 }),
        ..Default::default()
    };
    if room.local_participant().publish_track(LocalTrack::Video(track), options).await.is_ok() && generation > 0 {
        let me = room.local_participant().identity();
        for ((identity, _), cryptor) in room.e2ee_manager().frame_cryptors() {
            if identity == me {
                cryptor.set_key_index((generation % 16) as i32);
            }
        }
    }
}

pub async fn unpublish(room: Arc<Room>, source: TrackSource) {
    let me = room.local_participant();
    let found: Vec<_> =
        me.track_publications().into_iter().filter(|(_, p)| p.source() == source).map(|(sid, _)| sid).collect();
    for sid in found {
        let _ = me.unpublish_track(&sid).await;
    }
}

impl Workspace {
    /// "X is live in #channel": someone in a call here just went live.
    pub fn tell_who_went_live(
        &mut self,
        before: Option<&flaq_core::call::Call>,
        after: Option<&flaq_core::call::Call>,
        cx: &mut Context<Self>,
    ) {
        let (Some(after), true) = (after, !crate::prefs::prefs(cx).notifications_off) else { return };
        let was_live = |id: i64| before.and_then(|b| b.state(id)).is_some_and(|s| s.self_stream);
        let Some(conv) = self.convs.get(&after.conversation_id) else { return };
        if conv.membership.as_ref().is_some_and(|m| m.muted) {
            return;
        }
        let place = if conv.is_channel() { format!("#{}", conv.name) } else { self.title(conv) };
        for s in after.voice_states.iter().filter(|s| s.self_stream && !was_live(s.user_id) && s.user_id != self.me.id)
        {
            let name = self.user(s.user_id).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
            let tag = format!("{}#{}#0", self.client.server(), after.conversation_id);
            self.show_notification(tr!("{name} is live", name = name), place.clone(), tag, cx);
        }
    }
}
