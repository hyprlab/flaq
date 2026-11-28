//! The relay's tunnel (docs/CONNECT.md#the-relay): a gate keeps one QUIC
//! connection to its relay, and every UDP packet between the apps and the
//! gate crosses it as a QUIC datagram, with the far end's address in front.
//! The relay sends what the gate gives it from the gate's public port, and
//! hands the gate what arrives there; it can't read either, since the QUIC
//! inside runs from the app to the gate with the gate's own key.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

/// The address in front of each packet: an IPv6 address (IPv4 mapped) and a port.
pub const HEAD: usize = 18;
/// The largest packet the tunnel carries: QUIC's least datagram size, which
/// the gate's own endpoint is held to.
pub const MOST_PACKET: usize = 1200;

/// `packet`, for or from `peer`, as one datagram.
pub fn wrap(peer: SocketAddr, packet: &[u8]) -> Vec<u8> {
    let ip = match peer.ip() {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    };
    let mut out = Vec::with_capacity(HEAD + packet.len());
    out.extend_from_slice(&ip.octets());
    out.extend_from_slice(&peer.port().to_be_bytes());
    out.extend_from_slice(packet);
    out
}

/// (the far end, the packet) from a datagram, if it is long enough.
pub fn unwrap(datagram: &[u8]) -> Option<(SocketAddr, &[u8])> {
    if datagram.len() < HEAD {
        return None;
    }
    let ip: [u8; 16] = datagram[..16].try_into().ok()?;
    let port = u16::from_be_bytes([datagram[16], datagram[17]]);
    let ip = Ipv6Addr::from(ip).to_canonical();
    Some((SocketAddr::new(ip, port), &datagram[HEAD..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packet_crosses_with_its_address() {
        for peer in ["203.0.113.5:4433", "[2001:db8::5]:9"] {
            let peer: SocketAddr = peer.parse().unwrap();
            let wrapped = wrap(peer, b"quic");
            assert_eq!(unwrap(&wrapped), Some((peer, b"quic".as_slice())));
        }
        assert!(unwrap(b"short").is_none());
    }
}
