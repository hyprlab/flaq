//! The account's home in the app (docs/IDENTITY.md): kept after signing in
//! at it, the account's other servers joined from its list, a server joined
//! with a passport added to that list for the account's other devices, and
//! sessions made with a passport renewed before their day runs out.

use std::time::Duration;

use flaq_core::api::ApiError;
use flaq_core::home::{self, Home, Listed};
use flaq_core::session::Saved;
use gpui_kit::{Context, Window};

use crate::app::FlaqApp;
use crate::io::io;
use crate::sign_in::device_name;

/// How often sessions made with a passport are looked at.
const RENEW_EVERY: Duration = Duration::from_secs(3600);

impl FlaqApp {
    /// Signed in at a home: kept, and the servers on its list joined.
    pub(crate) fn keep_home(&mut self, home: Home, window: &mut Window, cx: &mut Context<Self>) {
        self.vault.home = Some(home.clone());
        self.save();
        let known: Vec<(Option<String>, String)> =
            self.vault.sessions.iter().map(|s| (s.server_id.clone(), s.server.clone())).collect();
        let is_known = move |l: &Listed| known.iter().any(|(id, at)| id.as_deref() == Some(&l.id) || *at == l.address);
        cx.spawn_in(window, async move |this, cx| {
            let joined = io(async move {
                let mut joined = Vec::new();
                for listed in home.servers().await?.into_iter().filter(|l| !is_known(l)) {
                    // One that can't be reached now is joined from its list another time.
                    if let Ok(done) = home::join(&home, &listed.address, &device_name()).await {
                        joined.push(done);
                    }
                }
                Ok::<_, ApiError>(joined)
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                for (session, saved) in joined.unwrap_or_default() {
                    this.add_session(session, saved, false, window, cx);
                }
            });
        })
        .detach();
    }

    /// Joined with a passport: the server goes on the home's list.
    pub(crate) fn list_server(&self, saved: &Saved, cx: &mut Context<Self>) {
        let (Some(home), Some(id)) = (self.vault.home.clone(), saved.server_id.clone()) else { return };
        let listed = Listed { id, address: saved.server.clone() };
        cx.spawn(async move |_, _| {
            // Not on the list, this device still keeps the server; the next join adds it.
            let _ = io(async move { home.remember(listed).await }).await;
        })
        .detach();
    }

    /// Signs out of a home that is not on the rail, a Connect: servers
    /// joined with it stay until their day runs out.
    pub(crate) fn sign_out_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = self.vault.home.take() else { return };
        self.save();
        let client = flaq_core::api::Client::new(&home.server, Some(home.token.clone()));
        cx.spawn(async move |_, _| {
            let _ = io(async move { flaq_core::session::sign_out(&client).await }).await;
        })
        .detach();
        if self.accounts.is_empty() {
            self.app_settings = None;
            self.start_adding(window, cx);
        }
        cx.notify();
    }

    /// Looks at sessions made with a passport now and every hour after.
    pub(crate) fn keep_renewing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.renew_due(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(RENEW_EVERY).await;
                if this.update_in(cx, |this, window, cx| this.renew_due(window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Sessions with less than half their day left, renewed; one that has
    /// ended is joined again, and reopened with its new token.
    fn renew_due(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = self.vault.home.clone() else { return };
        let now = chrono::Utc::now();
        for saved in self.vault.sessions.iter().filter(|s| home::due(s, now)).cloned() {
            let home = home.clone();
            cx.spawn_in(window, async move |this, cx| {
                let token = saved.token.clone();
                let result = io(async move { home::renew(&home, &saved, &device_name()).await }).await;
                // A failure is tried again within the hour; a session that ends meanwhile asks to sign in.
                let Ok((session, saved)) = result else { return };
                let _ = this.update_in(cx, |this, window, cx| {
                    let fresh = saved.token != token;
                    this.vault.keep(saved);
                    this.save();
                    if fresh {
                        this.open(session, window, cx);
                    }
                });
            })
            .detach();
        }
    }
}
