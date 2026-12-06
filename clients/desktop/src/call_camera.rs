//! Your camera in the call you're in, and everyone's on screen: turning it
//! on publishes a 720p track (with smaller layers for small tiles), sealed
//! like the voice; each camera's newest picture becomes a GPUI image about
//! thirty times a second, the one before it let go.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use gpui_kit::{AsyncApp, Context, RenderImage, WeakEntity};
use livekit::options::{TrackPublishOptions, VideoEncoding};
use livekit::prelude::*;
use livekit::webrtc::video_source::native::NativeVideoSource;
use livekit::webrtc::video_source::{RtcVideoSource, VideoResolution};
use livekit::webrtc::video_stream::native::NativeVideoStream;

use crate::call::Call;
use crate::call_video::{Camera, HEIGHT, Pictures, SHOWN, WIDTH, picture_of};
use crate::io::spawn;

/// A camera someone in the call sends, shown as `user_id`.
pub fn watch(video: RemoteVideoTrack, user_id: i64, pictures: Pictures) {
    spawn(async move {
        let mut stream = NativeVideoStream::new(video.rtc_track());
        while let Some(frame) = stream.next().await {
            pictures.put(user_id, picture_of(frame.buffer.as_ref(), SHOWN));
        }
        pictures.remove(user_id);
    });
}

impl Call {
    pub fn camera_on(&self) -> bool {
        self.camera.is_some()
    }

    /// Your camera on or off, here and as the others see it.
    pub fn set_camera(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.camera_on() {
            return;
        }
        let state = serde_json::json!({"self_video": on});
        let (client, conv_id) = (self.client.clone(), self.conv_id);
        if !on {
            self.camera = None;
            if let Some(room) = self.room.clone() {
                spawn(unpublish_camera(room));
            }
        } else {
            let device = crate::prefs::prefs(cx).voice.camera_device.clone();
            let source =
                crate::io::within(|| NativeVideoSource::new(VideoResolution { width: WIDTH, height: HEIGHT }, false));
            self.camera = Some(Camera::start(&device, Some(source.clone()), self.feed.clone(), self.me));
            if let Some(room) = self.room.clone() {
                spawn(publish_camera(room, source, self.generation));
            }
        }
        cx.spawn(async move |this, cx| {
            let told = crate::io::io(async move { flaq_core::call::set_state(&client, conv_id, state).await }).await;
            if told.is_err() {
                let _ = this.update(cx, |call, cx| call.set_camera(false, cx));
            }
        })
        .detach();
        cx.notify();
    }

    /// The tile in focus, or none: a click on it again goes back to the grid.
    pub fn focus(&mut self, user_id: i64, cx: &mut Context<Self>) {
        self.focused = if self.focused == Some(user_id) { None } else { Some(user_id) };
        cx.notify();
    }

    /// The newest pictures onto the screen; true when any changed.
    fn take_pictures(&mut self, cx: &mut Context<Self>) -> bool {
        let fresh = self.feed.take_new(&mut self.seen);
        let changed = !fresh.is_empty();
        for (id, p) in fresh {
            let Some(buffer) = image::RgbaImage::from_raw(p.width, p.height, p.bgra) else { continue };
            let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
            if let Some(old) = self.pictures.insert(id, image) {
                cx.drop_image(old, None);
            }
        }
        let live = self.feed.ids();
        let gone: Vec<i64> = self.pictures.keys().filter(|id| !live.contains(id)).copied().collect();
        for id in &gone {
            if let Some(old) = self.pictures.remove(id) {
                cx.drop_image(old, None);
            }
        }
        changed || !gone.is_empty()
    }
}

async fn publish_camera(room: Arc<Room>, source: NativeVideoSource, generation: i64) {
    let track = LocalVideoTrack::create_video_track("camera", RtcVideoSource::Native(source));
    let options = TrackPublishOptions {
        source: TrackSource::Camera,
        simulcast: true,
        video_encoding: Some(VideoEncoding { max_bitrate: 1_700_000, max_framerate: 30. }),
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

async fn unpublish_camera(room: Arc<Room>) {
    let me = room.local_participant();
    let cameras: Vec<_> = me
        .track_publications()
        .into_iter()
        .filter(|(_, p)| p.source() == TrackSource::Camera)
        .map(|(sid, _)| sid)
        .collect();
    for sid in cameras {
        let _ = me.unpublish_track(&sid).await;
    }
}

/// About thirty times a second, the cameras' newest pictures, redrawn only
/// when one changed.
pub async fn show_pictures(this: WeakEntity<Call>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(Duration::from_millis(33)).await;
        let shown = this.update(cx, |call, cx| {
            if call.take_pictures(cx) {
                cx.notify();
            }
        });
        if shown.is_err() {
            break;
        }
    }
}
