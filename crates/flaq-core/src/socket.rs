//! The live events (docs/API.md#events): one WebSocket, reopened with a
//! backoff when it drops. Each event is passed on as JSON, with word of
//! each (re)connection so the app can catch up over HTTP.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use tokio_tungstenite::tungstenite::Message as Frame;

use crate::api::Client;

#[derive(Debug)]
pub enum Live {
    /// Open; `again` after a drop, when what is on screen may be stale.
    Connected {
        again: bool,
    },
    Event(Value),
    Disconnected,
    /// The token stopped working (close code 4401, or `session.ended`).
    SignedOut,
}

fn socket_url(client: &Client) -> String {
    let base = client.server().replacen("https://", "wss://", 1).replacen("http://", "ws://", 1);
    format!("{base}/api/v1/ws?client=desktop&token={}", client.token().unwrap_or_default())
}

/// Runs until the receiver is gone or the person is signed out.
pub async fn run(client: Client, tx: UnboundedSender<Live>) {
    let (mut again, mut wait) = (false, 1u64);
    loop {
        match tokio_tungstenite::connect_async(socket_url(&client)).await {
            Ok((stream, _)) => {
                wait = 1;
                if tx.send(Live::Connected { again }).is_err() {
                    return;
                }
                again = true;
                let (mut sink, mut source) = stream.split();
                while let Some(frame) = source.next().await {
                    match frame {
                        Ok(Frame::Text(text)) => {
                            let Ok(event) = serde_json::from_str::<Value>(&text) else { continue };
                            match event["type"].as_str() {
                                Some("ping") => {
                                    let _ = sink.send(Frame::text(r#"{"type":"pong"}"#)).await;
                                }
                                Some("session.ended") => {
                                    let _ = tx.send(Live::SignedOut);
                                    return;
                                }
                                _ => {
                                    if tx.send(Live::Event(event)).is_err() {
                                        return;
                                    }
                                }
                            }
                        }
                        Ok(Frame::Close(Some(close))) if u16::from(close.code) == 4401 => {
                            let _ = tx.send(Live::SignedOut);
                            return;
                        }
                        Ok(Frame::Close(_)) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                if tx.send(Live::Disconnected).is_err() {
                    return;
                }
            }
            Err(_) if tx.is_closed() => return,
            Err(_) => {}
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(30);
    }
}
