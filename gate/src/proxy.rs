//! The apps' connections (docs/CONNECT.md#the-connection): QUIC with the
//! server's own key, where each bidirectional stream is one HTTP/1.1
//! request, or a WebSocket for as long as it lasts, forwarded to the server
//! on loopback. The request's head is rewritten on the way: whatever an app
//! sent that could pass for the gate or for another address is dropped, and
//! the gate's mark and the app's real address are added (gate_api.GateFor).

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::server::Gate;

/// The longest request head the gate reads before giving up on it.
const MOST_HEAD: usize = 64 * 1024;
const BAD_REQUEST: &[u8] = b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

pub async fn serve(gate: Arc<Gate>) {
    while let Some(incoming) = gate.endpoint.accept().await {
        let gate = gate.clone();
        tokio::spawn(async move {
            let Ok(conn) = incoming.await else { return };
            let from = conn.remote_address();
            while let Ok((send, recv)) = conn.accept_bi().await {
                tokio::spawn(forward(gate.clone(), from, send, recv));
            }
        });
    }
}

/// Headers an app may not send: they are the gate's, or say who is asking.
fn dropped(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase().replace('_', "-");
    name.starts_with("x-flaq-") || name.starts_with("x-forwarded-") || name == "forwarded" || name == "x-real-ip"
}

fn persistence(name: &str) -> bool {
    matches!(name.trim().to_ascii_lowercase().as_str(), "connection" | "keep-alive" | "proxy-connection")
}

/// The head as the server gets it, or none when it isn't a plain one. One
/// request per stream: anything but a WebSocket's upgrade is closed after
/// its answer, so nothing can follow it on the stream with a head the gate
/// never read.
pub fn rewrite(head: &[u8], token: &str, from: IpAddr) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.strip_suffix("\r\n\r\n")?.split("\r\n");
    let mut out = format!("{}\r\n", lines.next()?);
    let mut headers = Vec::new();
    for line in lines {
        if line.starts_with([' ', '\t']) {
            return None; // folded headers: refused rather than guessed at
        }
        let (name, _) = line.split_once(':')?;
        headers.push((name, line));
    }
    let upgrade = headers.iter().any(|(name, _)| name.trim().eq_ignore_ascii_case("upgrade"));
    for (name, line) in headers {
        if !dropped(name) && (upgrade || !persistence(name)) {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    if !upgrade {
        out.push_str("Connection: close\r\n");
    }
    out.push_str(&format!("X-Flaq-Gate-Proxy: {token}\r\nX-Flaq-Gate-For: {from}\r\n\r\n"));
    Some(out.into_bytes())
}

/// (the head, through its blank line; what came after it).
async fn read_head(recv: &mut quinn::RecvStream) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(end + 4);
            return Some((buf, rest));
        }
        if buf.len() > MOST_HEAD {
            return None;
        }
        let n = recv.read(&mut chunk).await.ok()??;
        buf.extend_from_slice(&chunk[..n]);
    }
}

async fn forward(gate: Arc<Gate>, from: SocketAddr, mut send: quinn::SendStream, mut recv: quinn::RecvStream) {
    let head = read_head(&mut recv).await;
    let rewritten = head.as_ref().and_then(|(h, _)| rewrite(h, gate.proxy_token(), from.ip().to_canonical()));
    let (Some((_, rest)), Some(head)) = (head, rewritten) else {
        let _ = send.write_all(BAD_REQUEST).await;
        let _ = send.finish();
        return;
    };
    let Ok(tcp) = TcpStream::connect(&gate.config.upstream).await else {
        let _ = send.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n").await;
        let _ = send.finish();
        return;
    };
    let (mut down, mut up) = tcp.into_split();
    if up.write_all(&head).await.is_err() || up.write_all(&rest).await.is_err() {
        return;
    }
    let to_server = async {
        let _ = tokio::io::copy(&mut recv, &mut up).await;
        let _ = up.shutdown().await;
    };
    let to_app = async {
        let mut chunk = vec![0u8; 16 * 1024];
        while let Ok(n) = down.read(&mut chunk).await {
            if n == 0 || send.write_all(&chunk[..n]).await.is_err() {
                break;
            }
        }
        let _ = send.finish();
    };
    tokio::join!(to_server, to_app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_apps_head_loses_what_could_pass_for_the_gate() {
        let head = b"GET /api/v1/server HTTP/1.1\r\nHost: x\r\nX-Flaq-Gate: stolen\r\nX_Flaq_Gate_For: 1.2.3.4\r\n\
X-Forwarded-For: 5.6.7.8\r\nConnection: keep-alive\r\nAccept: */*\r\n\r\n";
        let out = rewrite(head, "tok", "203.0.113.9".parse().unwrap()).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(
            out,
            "GET /api/v1/server HTTP/1.1\r\nHost: x\r\nAccept: */*\r\nConnection: close\r\n\
X-Flaq-Gate-Proxy: tok\r\nX-Flaq-Gate-For: 203.0.113.9\r\n\r\n"
        );
        let ws = b"GET /api/v1/ws HTTP/1.1\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n";
        let out = String::from_utf8(rewrite(ws, "tok", "::1".parse().unwrap()).unwrap()).unwrap();
        assert!(out.contains("Connection: Upgrade\r\n") && !out.contains("close"));
        assert!(rewrite(b"GET / HTTP/1.1\r\nA: b\r\n c\r\n\r\n", "tok", "::1".parse().unwrap()).is_none());
    }
}
