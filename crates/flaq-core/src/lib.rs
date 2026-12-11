//! Flaq without a user interface, for every app: the end-to-end encryption
//! in docs/ENCRYPTION.md, byte for byte as `tools/flaqcrypto.py` does it, and
//! the client for the API in docs/API.md.

#[macro_use]
extern crate flaq_i18n;

/// The catalog this crate's messages are in, the desktop app's (docs/TRANSLATING.md).
const I18N_DOMAIN: &str = "desktop";

pub mod admin;
pub mod api;
pub mod automod;
pub mod bots;
pub mod call;
pub mod call_key;
pub mod conversation;
pub mod embeds;
pub mod emoji;
pub mod envelope;
pub mod file;
pub mod forward;
pub mod gifs;
pub mod home;
pub mod identity;
pub mod kem;
pub mod keyring;
pub mod layout;
pub mod lists;
pub mod markdown;
pub mod markup;
pub mod members;
pub mod message;
pub mod models;
pub mod moderation;
pub mod notify;
pub mod outgoing;
pub mod people;
pub mod reach;
pub mod roles;
pub mod safety;
pub mod search;
pub mod session;
pub mod socket;
pub mod stickers;
pub mod system_line;
pub mod threads;
pub mod trust;
pub mod uploads;
pub mod vault;
pub mod webhook;

/// The building blocks, shared with Connect's protocol.
pub use flaq_proto::codec;
pub use flaq_proto::{Refused, Result};
