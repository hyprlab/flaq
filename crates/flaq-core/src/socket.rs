//! The live events (docs/API.md#events): one WebSocket, reopened with a
//! backoff when it drops. Each event is passed on as JSON, with word of
//! each (re)connection so the app can catch up over HTTP. What the app says
//! back (typing, idle) goes out on the same socket while it is open, and is
//! dropped while it isn't: none of it is worth sending late.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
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
    let base = client.base().replacen("https://", "wss://", 1).replacen("http://", "ws://", 1);
    format!("{base}/api/v1/ws?client=desktop&token={}", client.token().unwrap_or_default())
}

/// Runs until the receiver is gone or the person is signed out. `out`
/// carries the app's own events to the server.
pub async fn run(client: Client, tx: UnboundedSender<Live>, mut out: UnboundedReceiver<Value>) {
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
                loop {
                    let frame = tokio::select! {
                        frame = source.next() => frame,
                        said = out.recv() => {
                            let Some(said) = said else { return };
                            let _ = sink.send(Frame::text(said.to_string())).await;
                            continue;
                        }
                    };
                    let Some(frame) = frame else { break };
                    match take(frame, &tx) {
                        Next::Read => {}
                        Next::Pong => {
                            let _ = sink.send(Frame::text(r#"{"type":"pong"}"#)).await;
                        }
                        Next::Reconnect => break,
                        Next::Stop => return,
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
        while out.try_recv().is_ok() {}
    }
}

/// What to do after a frame.
enum Next {
    Read,
    Pong,
    Reconnect,
    Stop,
}

/// Passes a frame's event on, or says what it calls for.
fn take(frame: Result<Frame, tokio_tungstenite::tungstenite::Error>, tx: &UnboundedSender<Live>) -> Next {
    match frame {
        Ok(Frame::Text(text)) => {
            let Ok(event) = serde_json::from_str::<Value>(&text) else { return Next::Read };
            match event["type"].as_str() {
                Some("ping") => return Next::Pong,
                Some("session.ended") => {
                    let _ = tx.send(Live::SignedOut);
                    return Next::Stop;
                }
                _ => {}
            }
            if tx.send(Live::Event(event)).is_err() { Next::Stop } else { Next::Read }
        }
        Ok(Frame::Close(Some(close))) if u16::from(close.code) == 4401 => {
            let _ = tx.send(Live::SignedOut);
            Next::Stop
        }
        Ok(Frame::Close(_)) | Err(_) => Next::Reconnect,
        Ok(_) => Next::Read,
    }
}
