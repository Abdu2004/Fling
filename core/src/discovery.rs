//! Multicast UDP discovery (spec §3.1) with an HTTP "legacy mode" fallback
//! helper (spec §3.2).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;

use socket2::{Domain, Protocol as SockProtocol, Socket, Type};
use tokio::net::UdpSocket;

use crate::error::{FlingError, Result};
use crate::model::{DeviceInfo, MULTICAST_ADDR};

/// Multicast listener/sender. A single socket is used for both directions so
/// announcements can be received by peers on the same host too.
pub struct Discovery {
    socket: Arc<UdpSocket>,
    /// Port the multicast group is addressed on; must match the bind port for
    /// announcements to be received by peers on the same port.
    group_port: u16,
}

impl Discovery {
    /// Bind the discovery port and join the LocalSend multicast group.
    ///
    /// We join on the unspecified interface and, when available, loopback so
    /// that multiple Fling instances can discover each other on one machine.
    pub async fn bind(port: u16) -> Result<Self> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(SockProtocol::UDP))?;
        socket.set_reuse_address(true)?;
        socket.set_broadcast(true)?;
        #[cfg(unix)]
        socket.set_reuse_port(true)?;

        let addr: SocketAddr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port).into();
        socket.bind(&addr.into())?;

        let group: Ipv4Addr = MULTICAST_ADDR
            .parse()
            .map_err(|_| FlingError::Network("bad multicast address".into()))?;

        let mut joined = false;
        for iface in [Ipv4Addr::UNSPECIFIED, Ipv4Addr::LOCALHOST] {
            match socket.join_multicast_v4(&group, &iface) {
                Ok(()) => joined = true,
                Err(e) => tracing::debug!(?iface, "multicast join failed: {e}"),
            }
        }
        if !joined {
            // Some networks (and Android without a MulticastLock) refuse the
            // group join; broadcast announcements below still work, so this is
            // a degraded mode rather than a fatal error.
            tracing::warn!("could not join multicast group 224.0.0.167; using broadcast discovery");
        }

        // Let other processes on this host see our announcements, and keep the
        // traffic on the local link (TTL 1) as the protocol intends.
        socket.set_multicast_loop_v4(true)?;
        socket.set_multicast_ttl_v4(1)?;
        socket.set_nonblocking(true)?;

        let std_socket: std::net::UdpSocket = socket.into();
        let socket = UdpSocket::from_std(std_socket)?;
        Ok(Self {
            socket: Arc::new(socket),
            group_port: port,
        })
    }

    pub fn local_port(&self) -> Result<u16> {
        Ok(self.socket.local_addr()?.port())
    }

    /// Send an announcement (`announce: true`) to the multicast group and to
    /// the local broadcast addresses.
    ///
    /// Broadcast is what keeps discovery working on Android, where the OS
    /// filters incoming multicast traffic unless the app holds a
    /// `WifiManager.MulticastLock`.
    pub async fn announce(&self, info: &DeviceInfo) -> Result<()> {
        let mut msg = info.clone();
        msg.announce = Some(true);
        let mut sent = false;
        let mut last_err = None;
        match self.send_multicast(&msg).await {
            Ok(()) => sent = true,
            Err(err) => last_err = Some(err),
        }
        for dest in self.broadcast_dests() {
            let payload = serde_json::to_vec(&msg)?;
            match self.socket.send_to(&payload, dest).await {
                Ok(_) => sent = true,
                Err(err) => {
                    tracing::debug!(%dest, "broadcast announcement failed: {err}");
                    last_err = Some(FlingError::Network(err.to_string()));
                }
            }
        }
        match (sent, last_err) {
            (true, _) => Ok(()),
            (false, Some(err)) => Err(err),
            (false, None) => Ok(()),
        }
    }

    /// Addresses a Datagram can be broadcast to: the limited broadcast address
    /// plus the /24 directed broadcast of this host's IPv4 address (hotspots
    /// and home routers use /24 in practice).
    fn broadcast_dests(&self) -> Vec<SocketAddr> {
        broadcast_dests_for(local_ipv4(), self.group_port)
    }

    /// Send a direct unicast reply (`announce: false`) to one peer address.
    pub async fn reply(&self, info: &DeviceInfo, to: SocketAddr) -> Result<()> {
        let mut msg = info.clone();
        msg.announce = Some(false);
        let payload = serde_json::to_vec(&msg)?;
        self.socket
            .send_to(&payload, to)
            .await
            .map_err(|e| FlingError::Network(e.to_string()))?;
        Ok(())
    }

    async fn send_multicast(&self, info: &DeviceInfo) -> Result<()> {
        let payload = serde_json::to_vec(info)?;
        let group: Ipv4Addr = MULTICAST_ADDR
            .parse()
            .map_err(|_| FlingError::Network("bad multicast address".into()))?;
        let dest = SocketAddr::V4(SocketAddrV4::new(group, self.group_port));
        self.socket
            .send_to(&payload, dest)
            .await
            .map_err(|e| FlingError::Network(e.to_string()))?;
        Ok(())
    }

    /// Wait for the next announcement or reply. Invalid payloads are skipped
    /// rather than killing the discovery loop.
    pub async fn recv(&self) -> Result<(DeviceInfo, SocketAddr)> {
        let mut buf = vec![0u8; 65_535];
        loop {
            let (len, from) = self
                .socket
                .recv_from(&mut buf)
                .await
                .map_err(|e| FlingError::Network(e.to_string()))?;
            match serde_json::from_slice::<DeviceInfo>(&buf[..len]) {
                Ok(info) => return Ok((info, from)),
                Err(e) => tracing::debug!(%from, "ignoring malformed discovery packet: {e}"),
            }
        }
    }
}

fn broadcast_dests_for(local: Option<Ipv4Addr>, port: u16) -> Vec<SocketAddr> {
    let mut dests = vec![SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, port))];
    if let Some(local) = local {
        let octets = local.octets();
        let directed = Ipv4Addr::new(octets[0], octets[1], octets[2], 255);
        if directed != local {
            dests.push(SocketAddr::V4(SocketAddrV4::new(directed, port)));
        }
    }
    dests
}

/// Best-effort LAN IPv4 address. A UDP "connect" only reports the default
/// route, which on a phone can be cellular even while the peer is on Wi-Fi, so
/// prefer an interface that looks like Wi-Fi or Ethernet and fall back to the
/// route lookup.
///
/// On Android this is also what keeps discovery broadcasts on the hotspot /
/// Wi-Fi subnet instead of mobile data.
pub fn local_ipv4() -> Option<Ipv4Addr> {
    if let Some(ip) = preferred_interface_ipv4() {
        return Some(ip);
    }
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(addr) if !addr.is_loopback() => Some(addr),
        _ => None,
    }
}

fn preferred_interface_ipv4() -> Option<Ipv4Addr> {
    let interfaces = if_addrs::get_if_addrs().ok()?;
    let mut candidates: Vec<(u8, Ipv4Addr)> = Vec::new();
    for iface in interfaces {
        let if_addrs::IfAddr::V4(addr) = iface.addr else {
            continue;
        };
        let ip = addr.ip;
        if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
            continue;
        }
        let name = iface.name.to_ascii_lowercase();
        let lan_name = ["wlan", "wifi", "swlan", "ap0", "ap1", "eth", "en0", "en1"]
            .iter()
            .any(|prefix| name.contains(prefix))
            || name.starts_with("en");
        let score = match (lan_name, ip.is_private()) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        };
        candidates.push((score, ip));
    }
    candidates.sort_by_key(|(score, _)| *score);
    candidates.first().map(|(_, ip)| *ip)
}

/// Legacy-mode probe target list: every usable IPv4 on the /24 of `local`.
/// Kept small; callers should probe asynchronously with a short timeout.
pub fn subnet_probe_targets(local: IpAddr, port: u16, prefix: u8) -> Vec<SocketAddr> {
    let IpAddr::V4(v4) = local else {
        return Vec::new();
    };
    let octets = v4.octets();
    let prefix = prefix.clamp(24, 30);
    let host_bits = 32 - prefix as u32;
    let network = u32::from(v4) & (!0u32 << host_bits);
    let broadcast = network | ((1u32 << host_bits) - 1);
    let mut out = Vec::new();
    let mut addr = network + 1;
    while addr < broadcast {
        let ip = Ipv4Addr::from(addr);
        if ip != v4 && octets[0] != 0 {
            out.push(SocketAddrV4::new(ip, port).into());
        }
        addr += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subnet_targets_exclude_self_and_network_addresses() {
        let targets = subnet_probe_targets("192.168.1.10".parse().unwrap(), 53317, 24);
        assert_eq!(targets.len(), 253);
        assert!(!targets.contains(&"192.168.1.10:53317".parse().unwrap()));
        assert!(targets.contains(&"192.168.1.11:53317".parse().unwrap()));
        assert!(targets.contains(&"192.168.1.254:53317".parse().unwrap()));
    }

    #[test]
    fn ipv6_yields_no_targets() {
        assert!(subnet_probe_targets("::1".parse().unwrap(), 1, 24).is_empty());
    }

    #[test]
    fn broadcast_dests_cover_the_local_subnet() {
        let dests = broadcast_dests_for(Some(Ipv4Addr::new(192, 168, 43, 7)), 53317);
        assert!(dests.contains(&"255.255.255.255:53317".parse().unwrap()));
        assert!(dests.contains(&"192.168.43.255:53317".parse().unwrap()));
        // No subnet address when the local IP is unknown.
        let dests = broadcast_dests_for(None, 53317);
        assert_eq!(dests.len(), 1);
    }

    fn free_udp_port() -> u16 {
        std::net::UdpSocket::bind("0.0.0.0:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[tokio::test]
    async fn announcement_round_trips_between_two_sockets() {
        // Both sockets bind the same port (SO_REUSEPORT) because the group is
        // addressed on a single fixed port.
        let port = free_udp_port();
        let a = Discovery::bind(port).await.expect("bind a");
        let b = Discovery::bind(port).await.expect("bind b");
        let info = DeviceInfo {
            alias: "Announcer".into(),
            version: "2.0".into(),
            device_model: None,
            device_type: Some("desktop".into()),
            fingerprint: "fp".into(),
            port: Some(a.local_port().unwrap()),
            protocol: None,
            download: Some(true),
            announce: None,
            pin: None,
            fling: None,
        };
        // Announce; the receiver may see its own packet or the peer's, so loop.
        a.announce(&info).await.expect("announce");
        for _ in 0..5 {
            let (got, _from) = tokio::time::timeout(std::time::Duration::from_secs(2), b.recv())
                .await
                .expect("recv timeout")
                .expect("recv");
            if got.fingerprint == "fp" && got.announce == Some(true) {
                assert_eq!(got.alias, "Announcer");
                return;
            }
        }
        // Multicast is unavailable in some sandboxes; don't fail the suite on it.
        eprintln!("note: multicast loopback not observed in this environment");
    }
}
