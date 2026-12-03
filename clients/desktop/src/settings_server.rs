//! Account settings > Overview, for an admin: the server's name and icon,
//! as everyone sees them in the rail and the sidebar. The server tells every
//! app of the change (server.updated).

use flaq_core::models::ServerInfo;
use flaq_core::uploads::{rename_server, set_server_icon};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, PathPromptOptions, div};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::{Settings, SettingsEvent};
use crate::settings_frame::hint;
use crate::ui::{field, ghost, primary_button};
use crate::zoom::px;

impl Settings {
    /// The server's own name, which the rail's label may stand in for.
    pub fn server_name_is(&mut self, name: &str, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        self.server_name.update(cx, |input, cx| input.set_value(name.to_owned(), window, cx));
    }

    fn took_server(&mut self, got: flaq_core::api::ApiResult<ServerInfo>, cx: &mut Context<Self>) {
        self.busy = false;
        match got {
            Ok(server) => {
                self.notice = Some(tr!("Saved. Everyone on this server sees the change."));
                cx.emit(SettingsEvent::Server(Box::new(server)));
            }
            Err(err) => self.error = Some(err.message),
        }
        cx.notify();
    }

    fn save_server_name(&mut self, cx: &mut Context<Self>) {
        let name = self.server_name.read(cx).value().trim().to_owned();
        if self.busy || name.is_empty() {
            return;
        }
        (self.busy, self.error, self.notice) = (true, None, None);
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { rename_server(&client, &name).await }).await;
            let _ = this.update(cx, |this, cx| this.took_server(got, cx));
        })
        .detach();
        cx.notify();
    }

    /// A new icon from the files on this computer, or with `remove` none.
    fn change_server_icon(&mut self, remove: bool, cx: &mut Context<Self>) {
        let chosen = (!remove).then(|| {
            cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None })
        });
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let image = match chosen {
                Some(chosen) => {
                    let Ok(Ok(Some(paths))) = chosen.await else { return };
                    let Some(bytes) = paths.first().and_then(|p| std::fs::read(p).ok()) else { return };
                    Some(bytes)
                }
                None => None,
            };
            let got = io(async move { set_server_icon(&client, image).await }).await;
            let _ = this.update(cx, |this, cx| this.took_server(got, cx));
        })
        .detach();
    }

    pub fn server_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let saving = if self.busy { tr!("Saving…") } else { tr!("Save changes") };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .max_w(px(480.))
            .child(hint(p, tr!("How everyone sees this server, in the rail and at the top of the sidebar.")))
            .child(field(p, tr!("Server name"), &self.server_name))
            .child(
                div().flex().child(
                    primary_button(p, "server-save", saving, self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.save_server_name(cx))),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(8.))
                    .child(
                        ghost(p, "server-icon", tr!("Change icon"))
                            .on_click(cx.listener(|this, _, _, cx| this.change_server_icon(false, cx))),
                    )
                    .child(ghost(p, "server-icon-remove", tr!("Remove icon")).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.confirm(
                                tr!("Remove the server's icon"),
                                tr!("The server shows its initials in its place."),
                                tr!("Remove"),
                                |this, _, cx| this.change_server_icon(true, cx),
                                cx,
                            );
                        },
                    ))),
            )
            .children(self.notice.clone().map(|n| hint(p, n)))
            .children(self.server_facts(p, cx))
    }
}
