//! Links that open the app, and one copy of it at a time.
//!
//! A link is `flaq://` and a server's address, such as
//! `flaq://chat.example.com/invite/abc` from an invite page's "Open in the
//! app": the app reads it as `https://chat.example.com/invite/abc` and starts
//! joining there, as if it had been pasted. The system hands the link over as
//! the app's argument (the scheme is registered by the Windows installer and
//! the Linux desktop file).
//!
//! The first copy listens on a local port, written with a random token to the
//! config directory where only this user can read it. A later copy, started
//! by a link or from the menu, sends the token and its link (or nothing,
//! meaning "come forward") and quits, so the window already open takes it.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

use gpui_kit::{Context, Window};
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
        let new = self.accounts.is_empty() && self.vault.home.is_none();
        self.begin(if new { Purpose::Invite } else { Purpose::Add }, Some(at), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::address;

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
