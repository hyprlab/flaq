//! Control messages (crate::control) over a QUIC stream, framed by their
//! length: the same on the gate, Connect, the relay and the apps.

use crate::control::{Message, frame, frame_len, parse};
use crate::{Refused, Result};

pub async fn send(stream: &mut quinn::SendStream, message: &Message) -> Result<()> {
    stream.write_all(&frame(message)).await.map_err(|_| Refused::Malformed("closed stream"))
}

pub async fn receive(stream: &mut quinn::RecvStream) -> Result<Message> {
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await.map_err(|_| Refused::Malformed("closed stream"))?;
    let mut body = vec![0u8; frame_len(head)?];
    stream.read_exact(&mut body).await.map_err(|_| Refused::Malformed("closed stream"))?;
    parse(&body)
}
