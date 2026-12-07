//! Server settings > Soundboard: the server's sounds, which anyone there can
//! add (an MP3, OGG or WAV of five seconds at most) and anyone in a call
//! play; whoever added one, or an admin, can remove it.

use flaq_core::call::Sound;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, PathPromptOptions, div};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{field, ghost, primary_button};
use crate::zoom::px;

/// The longest a sound may run, as Discord allows.
const LONGEST: f32 = 5.2;

impl Settings {
    pub fn load_sounds(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { flaq_core::call::sounds(&client).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(list) => this.sounds = Some(list),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The name typed, then a sound chosen from this computer, checked and uploaded.
    fn add_sound(&mut self, cx: &mut Context<Self>) {
        let name = self.sound_name.read(cx).value().trim().to_owned();
        let emoji = self.sound_emoji.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.error = Some(tr!("Give the sound a name first."));
            return cx.notify();
        }
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let added = io(async move {
                let fail = |text: String| flaq_core::api::ApiError::new(text);
                let bytes = std::fs::read(&path).map_err(|e| fail(e.to_string()))?;
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
                let mime = match ext.as_str() {
                    "mp3" => "audio/mpeg",
                    "ogg" | "oga" | "opus" => "audio/ogg",
                    "wav" => "audio/wav",
                    _ => return Err(fail(tr!("Choose an MP3, OGG or WAV file."))),
                };
                let pcm = crate::audio::decode(bytes.clone(), &ext)
                    .ok_or_else(|| fail(tr!("That sound could not be read.")))?;
                if pcm.seconds() > LONGEST {
                    return Err(fail(tr!("Sounds can be five seconds long at most.")));
                }
                flaq_core::call::add_sound(&client, &name, &emoji, bytes, mime).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match added {
                    Ok(()) => {
                        this.error = None;
                        this.load_sounds(cx);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_sound(&mut self, id: i64, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let done = io(async move { flaq_core::call::remove_sound(&client, id).await }).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => this.load_sounds(cx),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sound_row(&self, p: &Palette, s: &Sound, cx: &mut Context<Self>) -> Div {
        let removable = s.user_id == Some(self.me.id) || self.me.is_admin;
        let (id, name) = (s.id, s.name.clone());
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(10.))
            .border_b_1()
            .border_color(p.line)
            .child(div().w(px(32.)).text_size(px(22.)).child(s.emoji.clone()))
            .child(div().flex_1().min_w_0().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(s.name.clone()))
            .when(removable, |row| {
                row.child(ghost(p, ("sound-remove", id as u64), tr!("Remove")).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let name = name.clone();
                        this.confirm(
                            tr!("Delete {name}", name = name),
                            tr!("It goes from everyone's soundboard. This can't be undone."),
                            tr!("Delete"),
                            move |this, _, cx| this.remove_sound(id, cx),
                            cx,
                        );
                    },
                )))
            })
    }

    pub fn soundboard_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let list = match &self.sounds {
            None => div().child(hint(p, tr!("Loading…"))),
            Some(list) if list.is_empty() => div().child(hint(p, tr!("No one has added a sound here yet."))),
            Some(list) => div().flex().flex_col().children(list.iter().map(|s| self.sound_row(p, s, cx))),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .max_w(px(560.))
            .child(hint(p, tr!("Anyone on this server can add a sound for everyone in a call to play from the soundboard. An MP3, OGG or WAV, five seconds at most and 512 KB.")))
            .child(div().flex().gap(px(10.)).child(div().flex_1().child(field(p, tr!("Name"), &self.sound_name))).child(div().w(px(90.)).child(field(p, tr!("Emoji"), &self.sound_emoji))))
            .child(div().flex().child(primary_button(p, "sound-add", tr!("Choose a sound and add it"), false).on_click(cx.listener(|this, _, _, cx| this.add_sound(cx)))))
            .child(list)
    }
}
