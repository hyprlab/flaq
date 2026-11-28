//! Ways in from the internet: the address a Connect sees the gate at (a
//! server with a public address, or a router that keeps the port), a port
//! the router opens when asked over UPnP, and the computer's global IPv6
//! addresses. Each is only a candidate until a Connect has reached the gate
//! there; only checked ones are given to apps. On the server's own network
//! the gate is announced by mDNS instead, never in a record or an answer.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use igd_next::PortMappingProtocol;
use igd_next::aio::tokio::search_gateway;

use crate::server::Gate;

/// How often the router's mapping and the addresses are looked at again.
const AGAIN: Duration = Duration::from_secs(20 * 60);
const LEASE: u32 = 3600;

/// Addresses Connects saw the gate at, and the ones found here.
static OBSERVED: LazyLock<Mutex<BTreeSet<SocketAddr>>> = LazyLock::new(Mutex::default);
static LOCAL: LazyLock<Mutex<Vec<SocketAddr>>> = LazyLock::new(Mutex::default);

fn publish(gate: &Gate) {
    let mut all: BTreeSet<SocketAddr> = OBSERVED.lock().unwrap().clone();
    all.extend(LOCAL.lock().unwrap().iter().copied());
    let all: Vec<SocketAddr> = all.into_iter().collect();
    gate.candidates.send_if_modified(|now| {
        let changed = *now != all;
        *now = all;
        changed
    });
}

/// A Connect saw the gate at `addr`.
pub fn observed(gate: &Gate, addr: SocketAddr) {
    let addr = SocketAddr::new(addr.ip().to_canonical(), addr.port());
    OBSERVED.lock().unwrap().insert(addr);
    publish(gate);
}

/// What Connect `host` found when it tried `addr`.
pub fn checked(gate: &Gate, host: &str, addr: &str, ok: bool) {
    let Ok(addr) = addr.parse::<SocketAddr>() else { return };
    let mut verified = gate.verified.lock().unwrap();
    if ok {
        verified.insert(addr, host.to_owned());
    } else if verified.get(&addr).is_some_and(|by| by == host) {
        verified.remove(&addr);
    }
}

/// A global IPv6 address: not loopback, link-local, unique-local or multicast.
fn global(ip: &Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    !ip.is_loopback() && !ip.is_multicast() && first & 0xffc0 != 0xfe80 && first & 0xfe00 != 0xfc00
}

fn ipv6(port: u16) -> Vec<SocketAddr> {
    let Ok(found) = if_addrs::get_if_addrs() else { return Vec::new() };
    found
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V6(ip) if global(&ip) => Some(SocketAddr::new(IpAddr::V6(ip), port)),
            _ => None,
        })
        .collect()
}

/// The address this computer reaches `peer` from, on its own network.
async fn local_towards(peer: SocketAddr) -> Option<IpAddr> {
    let socket = tokio::net::UdpSocket::bind(("0.0.0.0", 0)).await.ok()?;
    socket.connect(peer).await.ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// Asks the router to forward the gate's port, and where that leads.
async fn upnp(port: u16) -> Option<SocketAddr> {
    let mut options = igd_next::SearchOptions::default();
    options.timeout = Some(Duration::from_secs(3));
    let router = search_gateway(options).await.ok()?;
    let inside = local_towards(router.addr).await?;
    let outside = router.get_external_ip().await.ok()?;
    let to = SocketAddr::new(inside, port);
    router.add_port(PortMappingProtocol::UDP, port, to, LEASE, "Flaq").await.ok()?;
    Some(SocketAddr::new(outside, port))
}

fn announce(gate: &Gate) -> Option<mdns_sd::ServiceDaemon> {
    let daemon = mdns_sd::ServiceDaemon::new().ok()?;
    let host = format!("flaq-{}.local.", &gate.id[..8]);
    let txt = [("id", gate.id.as_str())];
    // The addresses it has now, so it answers at once; later changes follow by themselves.
    let own: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.ip())
        .filter(|ip| ip.is_ipv4() && !ip.is_loopback())
        .collect();
    let info = mdns_sd::ServiceInfo::new("_flaq._udp.local.", &gate.id, &host, &own[..], gate.config.port, &txt[..])
        .ok()?
        .enable_addr_auto();
    daemon.register(info).ok()?;
    Some(daemon)
}

/// The way out changed: nothing found or seen before holds.
pub fn forget(gate: &Gate) {
    OBSERVED.lock().unwrap().clear();
    LOCAL.lock().unwrap().clear();
    publish(gate);
}

pub async fn discover(gate: Arc<Gate>) {
    let _mdns = gate.config.mdns.then(|| announce(&gate)).flatten();
    let mut restarts = gate.restart.subscribe();
    loop {
        // Behind a relay, no router port and no IPv6 address may give the home away.
        let mut found = if gate.hidden() { Vec::new() } else { ipv6(gate.config.port) };
        if gate.config.upnp && !gate.hidden() && gate.current().is_some_and(|l| l.on) {
            found.extend(upnp(gate.config.port).await);
        }
        *LOCAL.lock().unwrap() = found;
        publish(&gate);
        tokio::select! {
            _ = tokio::time::sleep(AGAIN) => {}
            _ = restarts.changed() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::global;

    #[test]
    fn only_global_ipv6_addresses_are_candidates() {
        for (ip, want) in [("2001:db8::5", true), ("fe80::1", false), ("fd00::1", false), ("::1", false)] {
            assert_eq!(global(&ip.parse().unwrap()), want, "{ip}");
        }
    }
}
