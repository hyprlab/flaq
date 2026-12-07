//! The menu on someone in voice, as Discord's: their volume for you (0 to
//! 200%) and muting them for you alone, kept on this computer; and for those
//! allowed, server mute, server deafen, disconnecting them and moving them to
//! another voice channel.

use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Entity, Pixels, Point, Window, div};

use crate::palette::Palette;
use crate::popover::Popover;
use crate::ui::{label, menu_item, menu_panel, menu_separator};
use crate::voice_settings::change_voice;
use crate::workspace::Workspace;
use crate::zoom::px;

/// Where a person's volume and mute are kept: per server, per person.
pub fn key(server: &str, user_id: i64) -> String {
    format!("{server}|{user_id}")
}

/// A person's volume as the call should play them now.
pub fn heard_at(server: &str, user_id: i64, cx: &App) -> f32 {
    let v = &crate::prefs::prefs(cx).voice;
    let k = key(server, user_id);
    if v.hushed.contains(&k) { 0. } else { v.volumes.get(&k).copied().unwrap_or(1.) }
}

fn apply(server: String, user_id: i64, cx: &mut App) {
    cx.defer(move |cx| {
        let volume = heard_at(&server, user_id, cx);
        if let Some(call) = crate::call::current(cx).filter(|c| c.read(cx).server == server) {
            call.read(cx).engine.voices.set_volume(user_id, volume);
        }
    });
}

impl Workspace {
    pub fn open_voice_menu(&mut self, user_id: i64, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let server = self.client.server().to_owned();
        let now = crate::prefs::prefs(cx).voice.volumes.get(&key(&server, user_id)).copied().unwrap_or(1.);
        let volume = cx.new(|_| SliderState::new().min(0.).max(200.).step(1.).default_value(now * 100.));
        cx.subscribe(&volume, move |_, _, ev: &SliderEvent, cx| {
            let SliderEvent::Release(value) = ev else { return };
            let (k, share, server) = (key(&server, user_id), value.start() / 100., server.clone());
            change_voice(move |v| _ = v.volumes.insert(k, share), cx);
            apply(server, user_id, cx);
        })
        .detach();
        self.show_popover(Popover::Voice { user_id, at, volume }, window, cx);
    }

    pub fn voice_menu(&self, user_id: i64, volume: &Entity<SliderState>, p: &Palette, cx: &mut Context<Self>) -> Div {
        let me = user_id == self.me.id;
        let server = self.client.server().to_owned();
        let k = key(&server, user_id);
        let hushed = crate::prefs::prefs(cx).voice.hushed.contains(&k);
        let state = self.calls.values().find_map(|c| c.state(user_id).map(|s| (c.conversation_id, s.clone())));
        let here = state.as_ref().and_then(|(conv, _)| self.convs.get(conv));
        let may = |name: &str| !me && here.is_some_and(|c| self.can(Some(c), name));
        let mut panel = menu_panel(p, 250.).flex().flex_col().gap(px(2.));
        if !me {
            let percent = (volume.read(cx).value().start()).round();
            panel = panel
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .px(px(10.))
                        .pt(px(4.))
                        .child(label(p, tr!("User Volume")))
                        .child(div().text_size(px(12.)).text_color(p.muted).child(format!("{percent}%"))),
                )
                .child(div().px(px(10.)).py(px(8.)).child(Slider::new(volume)))
                .child(
                    menu_item(
                        p,
                        "vm-hush",
                        if hushed { "volume" } else { "mic-off" },
                        if hushed { tr!("Unmute") } else { tr!("Mute") },
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let k = k.clone();
                        change_voice(
                            move |v| {
                                if !v.hushed.remove(&k) {
                                    _ = v.hushed.insert(k)
                                }
                            },
                            cx,
                        );
                        apply(this.client.server().to_owned(), user_id, cx);
                        this.close_popover(cx);
                    })),
                );
        }
        let (muted, deafened) = state.as_ref().map_or((false, false), |(_, s)| (s.mute, s.deaf));
        let act = |id: gpui_kit::ElementId,
                   glyph: &'static str,
                   text: String,
                   change: serde_json::Value,
                   cx: &mut Context<Self>| {
            menu_item(p, id, glyph, text, false).on_click(cx.listener(move |this, _, _, cx| {
                this.moderate_voice(user_id, change.clone(), cx);
                this.close_popover(cx);
            }))
        };
        let mut moderation: Vec<gpui_kit::Stateful<Div>> = Vec::new();
        if may("mute_members") {
            let text = if muted { tr!("Server Unmute") } else { tr!("Server Mute") };
            moderation.push(act("vm-smute".into(), "mic-off", text, serde_json::json!({"mute": !muted}), cx));
        }
        if may("deafen_members") {
            let text = if deafened { tr!("Server Undeafen") } else { tr!("Server Deafen") };
            moderation.push(act("vm-sdeaf".into(), "headphones-off", text, serde_json::json!({"deaf": !deafened}), cx));
        }
        if may("move_members") {
            moderation.push(act(
                "vm-kick".into(),
                "phone-off",
                tr!("Disconnect"),
                serde_json::json!({"channel_id": null}),
                cx,
            ));
            let elsewhere: Vec<_> = self
                .convs
                .values()
                .filter(|c| c.is_call_channel() && Some(c.id) != state.as_ref().map(|(id, _)| *id))
                .map(|c| (c.id, c.name.clone()))
                .collect();
            for (id, name) in elsewhere {
                let text = tr!("Move to {channel}", channel = name);
                moderation.push(act(
                    ("vm-move", id as u64).into(),
                    "volume",
                    text,
                    serde_json::json!({"channel_id": id}),
                    cx,
                ));
            }
        }
        let stage = here.filter(|c| c.channel_type() == "stage");
        let moderates = stage
            .is_some_and(|c| ["manage_channels", "mute_members", "move_members"].iter().all(|n| self.can(Some(c), n)));
        if let (Some(c), true) = (stage, moderates) {
            let up = state.as_ref().is_some_and(|(_, s)| s.suppress);
            let (conv_id, text) = (c.id, if up { tr!("Invite to Speak") } else { tr!("Move to Audience") });
            moderation.insert(
                0,
                menu_item(p, "vm-stage", if up { "stage" } else { "volume" }, text, false).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let client = this.client.clone();
                        crate::io::spawn(async move {
                            let _ = flaq_core::call::set_speaker(&client, conv_id, user_id, up).await;
                        });
                        this.close_popover(cx);
                    },
                )),
            );
        }
        if !moderation.is_empty() {
            panel = panel.when(!me, |d| d.child(menu_separator(p))).children(moderation);
        }
        panel
    }

    fn moderate_voice(&mut self, user_id: i64, change: serde_json::Value, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let done = crate::io::io(async move { flaq_core::call::moderate(&client, user_id, change).await }).await;
            if let Err(err) = done {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.message);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
