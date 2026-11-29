//! Email from a Connect that keeps accounts (docs/IDENTITY.md#email): the
//! SMTP server its operator sets on the console, and the three kinds of mail
//! it sends, each in the language of the person who asked for it.

use std::time::Duration;

use flaq_i18n::tr;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::store::Store;

pub struct Smtp {
    pub host: String,
    pub port: u16,
    /// "starttls", "tls" or "none".
    pub security: String,
    pub username: String,
    pub password: String,
    pub from: String,
}

/// The mail server, once its address and sender are set.
pub fn smtp(store: &Store) -> Option<Smtp> {
    let get = |key: &str| store.setting(key).unwrap_or_default();
    let (host, from) = (get("smtp_host"), get("smtp_from"));
    if host.is_empty() || from.is_empty() {
        return None;
    }
    Some(Smtp {
        host,
        port: get("smtp_port").parse().unwrap_or(587),
        security: Some(get("smtp_security")).filter(|s| !s.is_empty()).unwrap_or_else(|| "starttls".into()),
        username: get("smtp_username"),
        password: get("smtp_password"),
        from,
    })
}

/// Sends `body` to `to`; the mail server's own answer when it fails.
pub async fn send(smtp: &Smtp, to: &str, subject: &str, body: String) -> Result<(), String> {
    let builder = match smtp.security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp.host).map_err(|e| e.to_string())?,
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.host),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp.host).map_err(|e| e.to_string())?,
    };
    let mut builder = builder.port(smtp.port).timeout(Some(Duration::from_secs(20)));
    if !smtp.username.is_empty() {
        builder = builder.credentials(Credentials::new(smtp.username.clone(), smtp.password.clone()));
    }
    let message = Message::builder()
        .from(smtp.from.parse().map_err(|_| tr!("The sender is not an email address."))?)
        .to(to.parse().map_err(|_| tr!("That is not an email address."))?)
        .subject(subject)
        .header(ContentType::TEXT_PLAIN)
        .body(body)
        .map_err(|e| e.to_string())?;
    builder.build().send(message).await.map(|_| ()).map_err(|e| e.to_string())
}

/// What a person is sent, and why.
pub enum Mail<'a> {
    Confirm { handle: &'a str, link: &'a str },
    Reset { handle: &'a str, link: &'a str },
    NewDevice { handle: &'a str, device: &'a str, link: &'a str },
    Test,
}

impl Mail<'_> {
    /// (subject, body), in the language being spoken.
    pub fn words(&self) -> (String, String) {
        match self {
            Mail::Confirm { handle, link } => (
                tr!("Confirm your email address for Flaq"),
                tr!(
                    "Someone, probably you, made the Flaq account {handle} with this email address.\n\n\
                     Confirm it here: {link}\n\n\
                     The link works once, within an hour. If it was not you, ignore this message.",
                    handle = handle,
                    link = link
                ),
            ),
            Mail::Reset { handle, link } => (
                tr!("Set a new password for Flaq"),
                tr!(
                    "Someone, probably you, asked to set a new password for {handle}.\n\n\
                     Set it here: {link}\n\n\
                     Your old password is the only key to your keys, so a new one starts a new identity: \
                     the people you talk with share their conversations with it again, and see that your \
                     security code changed. The link works once, within an hour. If it was not you, \
                     ignore this message.",
                    handle = handle,
                    link = link
                ),
            ),
            Mail::NewDevice { handle, device, link } => (
                tr!("A new device signed in to your Flaq account"),
                tr!(
                    "{device} signed in to {handle}.\n\n\
                     If it was not you, sign every device out here, then change your password: {link}\n\n\
                     The link works once, within an hour.",
                    device = device,
                    handle = handle,
                    link = link
                ),
            ),
            Mail::Test => (
                tr!("A test message from Flaq Connect"),
                tr!("This Connect can send email. People who make an account here get their messages."),
            ),
        }
    }
}

/// Sends `mail` to `to` in the background, if a mail server is set: a
/// message that can't go out doesn't stop what asked for it.
pub fn later(store: &Store, to: &str, mail: Mail) {
    let Some(smtp) = smtp(store) else { return };
    let (subject, body) = mail.words();
    let to = to.to_owned();
    tokio::spawn(async move {
        if let Err(err) = send(&smtp, &to, &subject, body).await {
            eprintln!("flaq-connect: could not send mail: {err}");
        }
    });
}
