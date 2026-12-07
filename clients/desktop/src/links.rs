//! Links that open the app, and one copy of it at a time.
//!
//! A link is `flaq://` and a server's address, such as
//! `flaq://chat.example.com/invite/abc` from an invite page's "Open in the
//! app": the app reads it as `https://chat.example.com/invite/abc` and starts
//! joining there, as if it had been pasted. The system hands the link over as
//! the app's argument (the scheme is registered by the Windows installer and
//! the Linux desktop file).
//!
//! A message's link, `https://chat.example.com/c/7/1234`, jumps to that
//! message when clicked in the app, or opened as `flaq://` from the server's
//! page for it.
//!
//! The first copy listens on a local port, written with a random token to the
//! config directory where only this user can read it. A later copy, started
//! by a link or from the menu, sends the token and its link (or nothing,
//! meaning "come forward") and quits, so the window already open takes it.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use gpui_kit::{App, Context, Global, WeakEntity, Window};
use rand_core::{OsRng, RngCore};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::app::FlaqApp;
use crate::sign_in::Purpose;

const SCHEME: &str = "flaq://";

/// The https address in a `flaq://` link, or None for anything else.
pub fn address(link: &str) -> Option<String> {
    let rest = link.strip_prefix(SCHEME)?.trim_end_matches('/');
    let host = rest.split('/').next().unwrap_or_default();
    let fits = !host.is_empty() && !rest.contains(|c: char| c.is_whitespace() || c == '\\' || c == '@');
    fits.then(|| format!("https://{rest}"))
}

/// The address of the link the app was started with, if any.
pub fn from_args() -> Option<String> {
    std::env::args().skip(1).find_map(|a| address(&a))
}

/// A message's link (Workspace::message_link): its server, conversation and
/// message.
pub fn message_of(link: &str) -> Option<(String, i64, i64)> {
    let (server, path) = link.split_once("/c/")?;
    let (conv, msg) = path.trim_end_matches('/').split_once('/')?;
    let fits = server.starts_with("https://") || server.starts_with("http://");
    fits.then_some(())?;
    Some((server.to_owned(), conv.parse().ok()?, msg.parse().ok()?))
}

/// The app, for links clicked anywhere in it.
struct Handler(WeakEntity<FlaqApp>);
impl Global for Handler {}

/// The app itself, for what changes it from inside a view (a call keeping
/// your mute in the preferences).
pub fn app(cx: &App) -> Option<gpui_kit::Entity<FlaqApp>> {
    cx.try_global::<Handler>().and_then(|h| h.0.upgrade())
}

/// Opens a link clicked in a message: a message's link in the app, anything
/// else in the browser.
pub fn open(url: &str, window: &mut Window, cx: &mut App) {
    if let Some((server, conv, msg)) = message_of(url)
        && let Some(app) = cx.try_global::<Handler>().and_then(|h| h.0.upgrade())
    {
        let jumped = app.update(cx, |app, cx| app.jump_link(&server, conv, msg, window, cx));
        if jumped {
            return;
        }
    }
    cx.open_url(url);
}

fn lock_file() -> Option<std::path::PathBuf> {
    flaq_core::vault::config_dir().map(|d| d.join("instance"))
}

/// Gives `link` (an address from `address`) to a copy that is running
/// already: true when one took it, and this copy should quit.
pub fn hand_over(link: Option<&str>) -> bool {
    let Some(lock) = lock_file().and_then(|p| std::fs::read_to_string(p).ok()) else { return false };
    let Some((port, token)) = lock.trim().split_once(' ') else { return false };
    let Ok(port) = port.parse::<u16>() else { return false };
    let to = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&to, Duration::from_millis(500)) else { return false };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    if writeln!(stream, "{token}\n{}", link.unwrap_or_default()).is_err() {
        return false;
    }
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).is_ok() && answer.trim() == "ok"
}

/// Listens for later copies. Each one's link arrives as Some(address), and
/// a copy started with none as None: either way the window comes forward.
pub fn listen() -> Option<UnboundedReceiver<Option<String>>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    let mut secret = [0u8; 16];
    OsRng.fill_bytes(&mut secret);
    let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    let lock = lock_file()?;
    std::fs::create_dir_all(lock.parent()?).ok()?;
    flaq_core::vault::write_private(&lock, format!("{port} {token}").as_bytes()).ok()?;
    let (tx, rx) = unbounded_channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if let Some(link) = answer(stream, &token)
                && tx.send(link).is_err()
            {
                break;
            }
        }
    });
    Some(rx)
}

/// One later copy's message: Some(its link, if any) when it knew the token.
fn answer(mut stream: TcpStream, token: &str) -> Option<Option<String>> {
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut lines = BufReader::new(stream.try_clone().ok()?).lines();
    (lines.next()?.ok()? == token).then_some(())?;
    let link = lines.next().and_then(Result::ok).map(|l| l.trim().to_owned()).filter(|l| l.starts_with("https://"));
    stream.write_all(b"ok\n").ok()?;
    Some(link)
}

impl FlaqApp {
    /// Follows the link the app started with, then each one a later copy
    /// hands over, bringing the window forward for every copy started.
    pub fn follow_links(
        &mut self,
        first: Option<String>,
        later: Option<UnboundedReceiver<Option<String>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let me = cx.entity().downgrade();
        cx.set_global(Handler(me));
        if let Some(at) = first {
            self.follow(&at, window, cx);
        }
        let Some(mut later) = later else { return };
        cx.spawn_in(window, async move |this, cx| {
            while let Some(link) = later.recv().await {
                let followed = this.update_in(cx, |this, window, cx| {
                    window.activate_window();
                    if let Some(at) = link {
                        this.follow(&at, window, cx);
                    }
                });
                if followed.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Starts joining at an invite link or a server's address, as if it had
    /// been pasted: from the welcome's invite choice, or the rail's plus.
    fn follow(&mut self, at: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((server, conv, msg)) = message_of(at)
            && self.jump_link(&server, conv, msg, window, cx)
        {
            return;
        }
        let new = self.accounts.is_empty() && self.vault.home.is_none();
        self.begin(if new { Purpose::Invite } else { Purpose::Add }, Some(at), window, cx);
    }
}

impl FlaqApp {
    /// Shows a message on a server this app is signed in to: false when it
    /// isn't, so the link opens elsewhere.
    pub fn jump_link(
        &mut self,
        server: &str,
        conv: i64,
        msg: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ix) = self.accounts.iter().position(|a| a.server.trim_end_matches('/') == server) else {
            return false;
        };
        self.select(ix, cx);
        if let crate::app::State::Ready(ws) = &self.accounts[ix].state {
            ws.update(cx, |ws, cx| ws.jump_to(conv, msg, window, cx));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{address, message_of};

    #[test]
    fn message_links_name_their_message() {
        assert_eq!(message_of("https://chat.example.com/c/7/1234"), Some(("https://chat.example.com".into(), 7, 1234)));
        assert_eq!(message_of("http://127.0.0.1:8000/c/7/12/"), Some(("http://127.0.0.1:8000".into(), 7, 12)));
        assert_eq!(message_of("https://chat.example.com/c/7"), None);
        assert_eq!(message_of("https://chat.example.com/c/x/1"), None);
        assert_eq!(message_of("ftp://chat.example.com/c/7/1"), None);
    }

    #[test]
    fn links_become_addresses() {
        assert_eq!(
            address("flaq://chat.example.com/invite/abc").as_deref(),
            Some("https://chat.example.com/invite/abc")
        );
        assert_eq!(address("flaq://chat.example.com:8443/").as_deref(), Some("https://chat.example.com:8443"));
        assert_eq!(address("https://chat.example.com"), None);
        assert_eq!(address("flaq://"), None);
        assert_eq!(address("flaq://evil.example@chat.example.com"), None);
        assert_eq!(address("flaq://a b"), None);
    }
}
