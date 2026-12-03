//! Settings > Profile: your picture and banner, name, username, pronouns,
//! About Me and accent color, as others see them on your profile card
//! (profile.rs). They are the server's to show, like your name.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, ObjectFit, div, img};

use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{area_field, avatar, clickable, field, ghost, icon, label, primary_button};
use crate::zoom::px;

/// The accent colors offered, as Discord's profile color picker has a few.
const ACCENTS: [i64; 8] = [0x5F35F3, 0x2F7DD1, 0x10B981, 0xE6A700, 0xE8590C, 0xD83A3F, 0xC2255C, 0x495057];

impl Settings {
    fn picture_buttons(&self, p: &Palette, banner: bool, has: bool, cx: &mut Context<Self>) -> Div {
        let (change, remove) =
            if banner { ("banner-change", "banner-remove") } else { ("avatar-change", "avatar-remove") };
        div()
            .flex()
            .gap(px(8.))
            .child(
                ghost(p, change, if banner { tr!("Change banner") } else { tr!("Change picture") })
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_picture(banner, cx))),
            )
            .when(has, |d| {
                d.child(ghost(p, remove, tr!("Remove")).on_click(cx.listener(move |this, _, _, cx| {
                    let (title, text) = if banner {
                        (tr!("Remove your banner"), tr!("Your profile shows your accent color in its place."))
                    } else {
                        (tr!("Remove your picture"), tr!("You show as your initials in its place."))
                    };
                    this.confirm(title, text, tr!("Remove"), move |this, _, cx| this.put_picture(banner, None, cx), cx);
                })))
            })
    }

    fn banner_part(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let url = self
            .me
            .banner_url
            .clone()
            .map(|u| if u.starts_with('/') { format!("{}{u}", self.client.server()) } else { u });
        if let Some(url) = &url {
            crate::pictures::fetch(&self.client, url, cx);
        }
        let picture = url.as_deref().and_then(|u| crate::pictures::picture(u, cx));
        let fill = self.accent.map(|c| gpui_kit::rgb(c as u32).into()).unwrap_or(p.accent);
        let strip = div()
            .w(px(340.))
            .h(px(120.))
            .rounded(px(12.))
            .overflow_hidden()
            .bg(fill)
            .children(picture.map(|i| img(i).size_full().object_fit(ObjectFit::Cover)));
        div().flex().flex_col().gap(px(8.)).child(label(p, tr!("Banner"))).child(strip).child(self.picture_buttons(
            p,
            true,
            url.is_some(),
            cx,
        ))
    }

    fn accent_part(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let swatch = |color: Option<i64>, cx: &mut Context<Self>| {
            let chosen = self.accent == color;
            clickable(div().id(("accent", color.unwrap_or(-1) as u64)), p.hover)
                .size(px(32.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .border_2()
                .border_color(if chosen { p.ink } else { p.line })
                .bg(color.map(|c| gpui_kit::rgb(c as u32).into()).unwrap_or(p.field))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.accent = color;
                    cx.notify();
                }))
                .when(color.is_none(), |d| d.child(icon("block", 16., p.muted)))
        };
        let swatches: Vec<_> =
            std::iter::once(None).chain(ACCENTS.into_iter().map(Some)).map(|c| swatch(c, cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(p, tr!("Accent color")))
            .child(div().flex().gap(px(8.)).children(swatches))
            .child(hint(p, tr!("Fills your profile card's banner when you have no banner picture.")))
    }

    pub fn profile(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let saving = if self.busy { tr!("Saving…") } else { tr!("Save changes") };
        let mut me = self.me.clone();
        me.avatar_url =
            me.avatar_url.map(|u| if u.starts_with('/') { format!("{}{u}", self.client.server()) } else { u });
        let has_picture = me.avatar_url.is_some();
        let picture = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(avatar(Some(&me), me.id, 72., cx))
            .child(self.picture_buttons(p, false, has_picture, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .max_w(px(460.))
            .child(picture)
            .child(field(p, tr!("Full name"), &self.name))
            .child(field(p, tr!("Username"), &self.handle))
            .child(field(p, tr!("Pronouns"), &self.pronouns))
            .child(area_field(p, tr!("About Me"), &self.bio))
            .child(field(p, tr!("Title"), &self.title))
            .child(self.accent_part(p, cx))
            .child(self.banner_part(p, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(label(p, if self.me.home.is_some() { tr!("Account") } else { tr!("Email") }))
                    .child(div().text_size(px(15.)).child(self.sign_in_name()))
                    .child(hint(p, self.sign_in_hint())),
            )
            .child(
                div().flex().child(
                    primary_button(p, "profile-save", saving, self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.save_profile(cx))),
                ),
            )
    }
}
