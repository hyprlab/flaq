//! Server settings > Integrations, for Manage Server: the server's bots
//! (making one shows its token once, to give its program; a new token ends
//! the old; removing one signs it out), and each channel's webhooks, with
//! the address a service posts to (docs/BOTS.md).

use flaq_core::bots::{self, Webhook};
use flaq_core::models::User;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, ClipboardItem, Context, Div, Entity, FontWeight, Window, div};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{chip, ghost, label, primary_button, text_box};
use crate::zoom::px;

#[derive(Default)]
pub struct State {
    pub bots: Option<Vec<User>>,
    pub bot_name: Option<Entity<InputState>>,
    /// A token just made, shown until the section is left: whose, and it.
    pub token: Option<(String, String)>,
    pub channel: Option<i64>,
    pub channels: Vec<(i64, String)>,
    pub webhooks: Option<Vec<Webhook>>,
    pub hook_name: Option<Entity<InputState>>,
}

impl Settings {
    pub fn load_integrations(&mut self, channels: Vec<(i64, String)>, window: &mut Window, cx: &mut Context<Self>) {
        let s = &mut self.integrations;
        if s.bot_name.is_none() {
            s.bot_name = Some(cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Bot name"))));
            s.hook_name = Some(cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Webhook name"))));
        }
        if !channels.is_empty() {
            s.channel = s.channel.or(channels.first().map(|(id, _)| *id));
            s.channels = channels;
        }
        self.refresh_integrations(cx);
    }

    fn refresh_integrations(&mut self, cx: &mut Context<Self>) {
        let (client, channel) = (self.client.clone(), self.integrations.channel);
        cx.spawn(async move |this, cx| {
            let got = io(async move {
                let bots = bots::bots(&client).await?;
                let hooks = match channel {
                    Some(id) => bots::webhooks(&client, id).await.unwrap_or_default(),
                    None => Vec::new(),
                };
                Ok::<_, flaq_core::api::ApiError>((bots, hooks))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok((list, hooks)) => {
                        (this.integrations.bots, this.integrations.webhooks) = (Some(list), Some(hooks))
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn integration_call<T: Send + 'static>(
        &mut self,
        call: impl std::future::Future<Output = flaq_core::api::ApiResult<T>> + Send + 'static,
        then: impl FnOnce(&mut Self, T) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let done = io(call).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(value) => then(this, value),
                    Err(err) => this.error = Some(err.message),
                }
                this.refresh_integrations(cx);
            });
        })
        .detach();
    }

    fn bot_row(&self, p: &Palette, bot: &User, cx: &mut Context<Self>) -> Div {
        let (id, name) = (bot.id, bot.display_name.clone());
        let renew =
            ghost(p, ("bot-token", id as u64), tr!("New token")).on_click(cx.listener(move |this, _, _, cx| {
                let (client, name) = (this.client.clone(), name.clone());
                this.integration_call(
                    async move { bots::new_token(&client, id).await },
                    move |this, t| this.integrations.token = Some((name, t)),
                    cx,
                );
            }));
        let remove = ghost(p, ("bot-remove", id as u64), tr!("Remove")).on_click(cx.listener(move |this, _, _, cx| {
            this.confirm(
                tr!("Remove this bot"),
                tr!("It leaves the server and its token stops working. This can't be undone."),
                tr!("Remove"),
                move |this, _, cx| {
                    let client = this.client.clone();
                    this.integration_call(async move { bots::remove_bot(&client, id).await }, |_, _| {}, cx);
                },
                cx,
            );
        }));
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(9.))
            .border_b_1()
            .border_color(p.line)
            .child(div().flex_1().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(bot.display_name.clone()))
            .child(div().text_size(px(13.)).text_color(p.muted).child(format!("@{}", bot.handle)))
            .child(renew)
            .child(remove)
    }

    pub fn integrations_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let s = &self.integrations;
        let bots: Vec<_> = s.bots.clone().unwrap_or_default().iter().map(|b| self.bot_row(p, b, cx)).collect();
        let token = s.token.clone().map(|(name, token)| {
            let shown = if crate::prefs::streamer() { tr!("Hidden in streamer mode") } else { token.clone() };
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(12.))
                .rounded(px(10.))
                .bg(p.field)
                .child(
                    div()
                        .text_size(px(13.5))
                        .child(tr!("{name}'s token. It's shown only now: give it to the bot's program.", name = name)),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .items_center()
                        .child(div().flex_1().truncate().text_size(px(13.)).child(shown))
                        .child(
                            ghost(p, "token-copy", tr!("Copy")).on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(token.clone()))
                            }),
                        ),
                )
        });
        let make = primary_button(p, "bot-make", tr!("Make a bot"), false).on_click(cx.listener(|this, _, _, cx| {
            let name =
                this.integrations.bot_name.as_ref().map(|i| i.read(cx).value().trim().to_string()).unwrap_or_default();
            let client = this.client.clone();
            this.integration_call(
                async move { bots::make_bot(&client, &name).await },
                |this, (bot, t)| this.integrations.token = Some((bot.display_name, t)),
                cx,
            );
        }));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .max_w(px(600.))
            .child(label(p, tr!("Bots")))
            .child(hint(p, tr!("A bot is a member with its own keys: it reads only the channels its roles let it see. bots/flaqbot.py runs one.")))
            .child(div().flex().flex_col().children(bots))
            .children(token)
            .child(div().flex().gap(px(8.)).children(s.bot_name.as_ref().map(|i| div().flex_1().child(text_box(p, i)))).child(make))
            .child(div().h(px(10.)))
            .child(self.webhooks_part(p, cx))
    }

    fn webhooks_part(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let s = &self.integrations;
        let channels = s.channels.iter().map(|(id, name)| {
            let id = *id;
            chip(p, ("hook-channel", id as u64), s.channel == Some(id), format!("#{name}")).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.integrations.channel = Some(id);
                    this.refresh_integrations(cx);
                },
            ))
        });
        let rows = s.webhooks.clone().unwrap_or_default().into_iter().map(|w| {
            let (id, url) = (w.id, w.url.clone());
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .py(px(9.))
                .border_b_1()
                .border_color(p.line)
                .child(div().flex_1().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(w.name.clone()))
                .child(
                    ghost(p, ("hook-copy", id as u64), tr!("Copy address"))
                        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))),
                )
                .child(ghost(p, ("hook-remove", id as u64), tr!("Delete")).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.confirm(
                            tr!("Delete this webhook"),
                            tr!("Services posting to its address stop reaching the channel. This can't be undone."),
                            tr!("Delete"),
                            move |this, _, cx| {
                                let client = this.client.clone();
                                this.integration_call(
                                    async move { bots::remove_webhook(&client, id).await },
                                    |_, _| {},
                                    cx,
                                );
                            },
                            cx,
                        );
                    },
                )))
        });
        let make =
            primary_button(p, "hook-make", tr!("Make a webhook"), false).on_click(cx.listener(|this, _, _, cx| {
                let Some(conv) = this.integrations.channel else { return };
                let name = this
                    .integrations
                    .hook_name
                    .as_ref()
                    .map(|i| i.read(cx).value().trim().to_string())
                    .unwrap_or_default();
                let client = this.client.clone();
                this.integration_call(async move { bots::make_webhook(&client, conv, &name).await }, |_, _| {}, cx);
            }));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(label(p, tr!("Webhooks")))
            .child(hint(p, tr!("A service posts to a webhook's address, Discord's or Slack's way. Its messages aren't end-to-end encrypted, and say so.")))
            .child(div().flex().flex_wrap().gap(px(6.)).children(channels.collect::<Vec<_>>()))
            .child(div().flex().flex_col().children(rows.collect::<Vec<_>>()))
            .child(div().flex().gap(px(8.)).children(s.hook_name.as_ref().map(|i| div().flex_1().child(text_box(p, i)))).child(make))
    }
}
