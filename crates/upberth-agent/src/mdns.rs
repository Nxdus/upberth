use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, OnceLock},
};

use socket2::{Domain, Protocol, Socket, Type};
use tokio::{
    net::UdpSocket,
    sync::{Mutex, RwLock},
};
use tracing::{debug, info, warn};
use upberth_protocol::{CaddyRouteSpec, RouteExposureMode};

const MDNS_MULTICAST_V4: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
const DNS_TYPE_A: u16 = 1;
const DNS_TYPE_ANY: u16 = 255;
const DNS_CLASS_IN: u16 = 1;
const DNS_CLASS_ANY: u16 = 255;
const MDNS_CLASS_IN_FLUSH: u16 = 0x8001;
const MDNS_QU_BIT: u16 = 0x8000;
const MDNS_DEFAULT_TTL: u32 = 120;

#[derive(Debug, Default)]
struct MdnsState {
    hosts: HashSet<String>,
    ipv4: Option<Ipv4Addr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsQuestion {
    pub name: String,
    pub qtype: u16,
    pub qclass: u16,
    pub unicast_requested: bool,
}

static MDNS_STATE: OnceLock<RwLock<MdnsState>> = OnceLock::new();
static MDNS_SOCKET: OnceLock<Mutex<Option<Arc<UdpSocket>>>> = OnceLock::new();

fn mdns_state() -> &'static RwLock<MdnsState> {
    MDNS_STATE.get_or_init(|| RwLock::new(MdnsState::default()))
}

fn mdns_socket_cell() -> &'static Mutex<Option<Arc<UdpSocket>>> {
    MDNS_SOCKET.get_or_init(|| Mutex::new(None))
}

fn is_usable_lan_ipv4(ip: Ipv4Addr) -> bool {
    !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_unspecified()
        && !ip.is_broadcast()
        && !ip.is_multicast()
}

fn resolve_primary_lan_ipv4() -> Option<Ipv4Addr> {
    // Prefer the OS default-route interface IPv4 so multi-homed Windows hosts
    // (WSL2 / Docker / Tailscale) advertise the real LAN IP instead of 172.x or 100.x.
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("1.1.1.1:80").is_ok() {
            if let Ok(local_addr) = sock.local_addr() {
                if let IpAddr::V4(v4) = local_addr.ip() {
                    if is_usable_lan_ipv4(v4) {
                        return Some(v4);
                    }
                }
            }
        }
    }

    let candidates: Vec<Ipv4Addr> = crate::telemetry::collect_lan_ips()
        .into_iter()
        .filter_map(|s| s.parse::<Ipv4Addr>().ok())
        .filter(|ip| is_usable_lan_ipv4(*ip))
        .collect();

    candidates
        .iter()
        .copied()
        .find(|ip| {
            let [a, b, _, _] = ip.octets();
            (a == 192 && b == 168) || a == 10
        })
        .or_else(|| candidates.into_iter().next())
}

fn create_mdns_socket(primary_ip: Option<Ipv4Addr>) -> Result<UdpSocket, String> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| format!("Failed creating mDNS socket: {e}"))?;
    sock.set_reuse_address(true)
        .map_err(|e| format!("Failed setting SO_REUSEADDR on mDNS socket: {e}"))?;
    #[cfg(unix)]
    {
        let _ = sock.set_reuse_port(true);
    }
    sock.set_nonblocking(true)
        .map_err(|e| format!("Failed setting nonblocking on mDNS socket: {e}"))?;

    let bind_addr: SocketAddr = (Ipv4Addr::UNSPECIFIED, MDNS_PORT).into();
    sock.bind(&bind_addr.into())
        .map_err(|e| format!("Failed binding mDNS UDP 0.0.0.0:{MDNS_PORT}: {e}"))?;

    let _ = sock.set_multicast_loop_v4(true);
    let _ = sock.set_multicast_ttl_v4(255);

    // Join multicast group on unspecified and every local IPv4 so multi-homed Windows hosts receive queries.
    let _ = sock.join_multicast_v4(&MDNS_MULTICAST_V4, &Ipv4Addr::UNSPECIFIED);
    for ip_str in crate::telemetry::collect_lan_ips() {
        if let Ok(ip) = ip_str.parse::<Ipv4Addr>() {
            if is_usable_lan_ipv4(ip) {
                let _ = sock.join_multicast_v4(&MDNS_MULTICAST_V4, &ip);
            }
        }
    }
    if let Some(ip) = primary_ip {
        let _ = sock.join_multicast_v4(&MDNS_MULTICAST_V4, &ip);
        let _ = sock.set_multicast_if_v4(&ip);
    }

    let std_sock: std::net::UdpSocket = sock.into();
    UdpSocket::from_std(std_sock).map_err(|e| format!("Failed wrapping mDNS UDP socket: {e}"))
}

async fn ensure_responder_started(primary_ip: Option<Ipv4Addr>) -> Option<Arc<UdpSocket>> {
    let mut guard = mdns_socket_cell().lock().await;
    if let Some(sock) = guard.as_ref() {
        return Some(Arc::clone(sock));
    }

    match create_mdns_socket(primary_ip) {
        Ok(sock) => {
            let shared = Arc::new(sock);
            let recv_sock = Arc::clone(&shared);
            tokio::spawn(async move {
                run_responder_loop(recv_sock).await;
            });
            info!(port = MDNS_PORT, ?primary_ip, "Started built-in mDNS responder");
            *guard = Some(Arc::clone(&shared));
            Some(shared)
        }
        Err(err) => {
            warn!(%err, "Could not start built-in mDNS responder");
            None
        }
    }
}

async fn run_responder_loop(sock: Arc<UdpSocket>) {
    let mut buf = [0u8; 4096];
    let mcast_dest: SocketAddr = (MDNS_MULTICAST_V4, MDNS_PORT).into();

    loop {
        let (len, src) = match sock.recv_from(&mut buf).await {
            Ok(pair) => pair,
            Err(err) => {
                debug!(error = %err, "mDNS recv_from error");
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                continue;
            }
        };

        let Some(questions) = parse_dns_questions(&buf[..len]) else {
            continue;
        };
        if questions.is_empty() {
            continue;
        }

        let (ipv4, unicast_matches, multicast_matches) = {
            let state = mdns_state().read().await;
            let Some(ip) = state.ipv4 else {
                continue;
            };
            if state.hosts.is_empty() {
                continue;
            }

            let mut unicast = Vec::new();
            let mut multicast = Vec::new();

            for q in &questions {
                if q.qtype != DNS_TYPE_A && q.qtype != DNS_TYPE_ANY {
                    continue;
                }
                if q.qclass != DNS_CLASS_IN && q.qclass != DNS_CLASS_ANY {
                    continue;
                }
                if state.hosts.contains(&q.name) {
                    if q.unicast_requested {
                        if !unicast.contains(&q.name) {
                            unicast.push(q.name.clone());
                        }
                    } else if !multicast.contains(&q.name) {
                        multicast.push(q.name.clone());
                    }
                }
            }

            (ip, unicast, multicast)
        };

        if !unicast_matches.is_empty() {
            let pairs: Vec<(&str, Ipv4Addr)> =
                unicast_matches.iter().map(|h| (h.as_str(), ipv4)).collect();
            let packet = build_mdns_a_response(&pairs, MDNS_DEFAULT_TTL);
            if let Err(err) = sock.send_to(&packet, src).await {
                debug!(%src, error = %err, "Failed sending unicast mDNS reply");
            }
        }

        if !multicast_matches.is_empty() {
            let pairs: Vec<(&str, Ipv4Addr)> = multicast_matches
                .iter()
                .map(|h| (h.as_str(), ipv4))
                .collect();
            let packet = build_mdns_a_response(&pairs, MDNS_DEFAULT_TTL);
            if let Err(err) = sock.send_to(&packet, mcast_dest).await {
                debug!(error = %err, "Failed sending multicast mDNS reply");
            }
        }
    }
}

/// Decodes a DNS domain name starting at `offset`, supporting standard labels and
/// RFC 1035 pointer compression (`0xC0`). Returns `(lowercase_name, next_offset)`.
fn decode_dns_name(packet: &[u8], start_offset: usize) -> Option<(String, usize)> {
    let mut labels: Vec<String> = Vec::new();
    let mut pos = start_offset;
    let mut next_offset: Option<usize> = None;
    let mut jumps = 0usize;

    loop {
        if pos >= packet.len() {
            return None;
        }
        let len = packet[pos];
        if len == 0 {
            let after = next_offset.unwrap_or(pos + 1);
            return Some((labels.join("."), after));
        }

        match len & 0xC0 {
            0xC0 => {
                if pos + 1 >= packet.len() {
                    return None;
                }
                jumps += 1;
                if jumps > 16 {
                    return None;
                }
                let ptr = (((len & 0x3F) as usize) << 8) | (packet[pos + 1] as usize);
                if ptr >= packet.len() {
                    return None;
                }
                if next_offset.is_none() {
                    next_offset = Some(pos + 2);
                }
                pos = ptr;
            }
            0x00 => {
                let label_len = len as usize;
                let end = pos + 1 + label_len;
                if end > packet.len() {
                    return None;
                }
                let label = std::str::from_utf8(&packet[pos + 1..end])
                    .ok()?
                    .to_ascii_lowercase();
                labels.push(label);
                pos = end;
            }
            _ => return None,
        }
    }
}

/// Parses incoming DNS query packets (QR == 0) and extracts all questions.
/// Returns `None` if the packet is malformed or is a response (QR == 1).
pub fn parse_dns_questions(packet: &[u8]) -> Option<Vec<DnsQuestion>> {
    if packet.len() < 12 {
        return None;
    }

    let flags = u16::from_be_bytes([packet[2], packet[3]]);
    // QR bit == 1 means response; ignore responses.
    if (flags & 0x8000) != 0 {
        return None;
    }

    let qdcount = u16::from_be_bytes([packet[4], packet[5]]) as usize;
    let mut offset = 12usize;
    let mut questions = Vec::with_capacity(qdcount);

    for _ in 0..qdcount {
        let (name, next_offset) = decode_dns_name(packet, offset)?;
        if next_offset + 4 > packet.len() {
            return None;
        }
        let qtype = u16::from_be_bytes([packet[next_offset], packet[next_offset + 1]]);
        let raw_qclass = u16::from_be_bytes([packet[next_offset + 2], packet[next_offset + 3]]);
        let unicast_requested = (raw_qclass & MDNS_QU_BIT) != 0;
        let qclass = raw_qclass & 0x7FFF;

        questions.push(DnsQuestion {
            name,
            qtype,
            qclass,
            unicast_requested,
        });
        offset = next_offset + 4;
    }

    Some(questions)
}

fn encode_dns_name(out: &mut Vec<u8>, host: &str) {
    for label in host.trim_end_matches('.').split('.') {
        if label.is_empty() {
            continue;
        }
        let bytes = label.as_bytes();
        let len = bytes.len().min(63);
        out.push(len as u8);
        out.extend_from_slice(&bytes[..len]);
    }
    out.push(0);
}

/// Builds an RFC 6762 mDNS A-record response packet (`ID=0`, `Flags=0x8400` QR+AA,
/// `QDCOUNT=0`, `ANCOUNT=N`, `TYPE=A`, `CLASS=0x8001` IN+cache-flush, `TTL`, `RDATA=IPv4`).
pub fn build_mdns_a_response(records: &[(&str, Ipv4Addr)], ttl: u32) -> Vec<u8> {
    let mut packet = Vec::with_capacity(12 + records.len() * 48);
    // Header: ID=0, Flags=0x8400 (QR=1, AA=1), QD=0, AN=N, NS=0, AR=0
    packet.extend_from_slice(&0u16.to_be_bytes());
    packet.extend_from_slice(&0x8400u16.to_be_bytes());
    packet.extend_from_slice(&0u16.to_be_bytes());
    packet.extend_from_slice(&(records.len() as u16).to_be_bytes());
    packet.extend_from_slice(&0u16.to_be_bytes());
    packet.extend_from_slice(&0u16.to_be_bytes());

    for (host, ip) in records {
        encode_dns_name(&mut packet, host);
        packet.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
        packet.extend_from_slice(&MDNS_CLASS_IN_FLUSH.to_be_bytes());
        packet.extend_from_slice(&ttl.to_be_bytes());
        packet.extend_from_slice(&4u16.to_be_bytes());
        packet.extend_from_slice(&ip.octets());
    }

    packet
}

/// Reconciles all `LocalDomain` `.local` routes into the built-in mDNS responder,
/// lazily starting the UDP `:5353` responder on first registration and sending
/// unsolicited mDNS announcements for newly added `.local` hostnames.
pub async fn reconcile_mdns_hosts(routes: &[CaddyRouteSpec]) -> usize {
    let desired: HashSet<String> = routes
        .iter()
        .filter(|r| r.exposure_mode == RouteExposureMode::LocalDomain)
        .map(|r| r.host.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|h| h.ends_with(".local") && h.len() > ".local".len())
        .collect();

    let primary_ip = resolve_primary_lan_ipv4();
    let count = desired.len();

    let newly_announced: Vec<String> = {
        let mut state = mdns_state().write().await;
        let ip_changed = state.ipv4 != primary_ip;
        let announce: Vec<String> = if ip_changed {
            desired.iter().cloned().collect()
        } else {
            desired
                .iter()
                .filter(|h| !state.hosts.contains(*h))
                .cloned()
                .collect()
        };
        state.hosts = desired;
        state.ipv4 = primary_ip;
        announce
    };

    if count == 0 {
        return 0;
    }

    if let Some(sock) = ensure_responder_started(primary_ip).await {
        if let Some(ip) = primary_ip {
            if !newly_announced.is_empty() {
                let pairs: Vec<(&str, Ipv4Addr)> =
                    newly_announced.iter().map(|h| (h.as_str(), ip)).collect();
                let packet = build_mdns_a_response(&pairs, MDNS_DEFAULT_TTL);
                let mcast_dest: SocketAddr = (MDNS_MULTICAST_V4, MDNS_PORT).into();
                if let Err(err) = sock.send_to(&packet, mcast_dest).await {
                    debug!(error = %err, "Failed sending unsolicited mDNS announcement");
                } else {
                    info!(hosts = ?newly_announced, %ip, "Announced .local hosts via mDNS");
                }
            }
        }
    }

    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_query_packet(questions: &[(&str, u16, u16)]) -> Vec<u8> {
        let mut pkt = Vec::new();
        pkt.extend_from_slice(&0x1234u16.to_be_bytes()); // ID
        pkt.extend_from_slice(&0x0000u16.to_be_bytes()); // Standard query (QR=0)
        pkt.extend_from_slice(&(questions.len() as u16).to_be_bytes());
        pkt.extend_from_slice(&0u16.to_be_bytes());
        pkt.extend_from_slice(&0u16.to_be_bytes());
        pkt.extend_from_slice(&0u16.to_be_bytes());
        for (name, qtype, qclass) in questions {
            encode_dns_name(&mut pkt, name);
            pkt.extend_from_slice(&qtype.to_be_bytes());
            pkt.extend_from_slice(&qclass.to_be_bytes());
        }
        pkt
    }

    #[test]
    fn parses_standard_and_qu_mdns_questions() {
        let pkt = build_query_packet(&[
            ("Tiwder-App.LOCAL", DNS_TYPE_A, DNS_CLASS_IN),
            ("api.local", DNS_TYPE_ANY, DNS_CLASS_IN | MDNS_QU_BIT),
        ]);

        let qs = parse_dns_questions(&pkt).expect("valid query");
        assert_eq!(qs.len(), 2);
        assert_eq!(
            qs[0],
            DnsQuestion {
                name: "tiwder-app.local".into(),
                qtype: DNS_TYPE_A,
                qclass: DNS_CLASS_IN,
                unicast_requested: false,
            }
        );
        assert_eq!(
            qs[1],
            DnsQuestion {
                name: "api.local".into(),
                qtype: DNS_TYPE_ANY,
                qclass: DNS_CLASS_IN,
                unicast_requested: true,
            }
        );
    }

    #[test]
    fn parses_dns_pointer_compressed_questions() {
        // Question 1 at offset 12: "app.local" -> [3,'a','p','p', 5,'l','o','c','a','l', 0]
        // "local" starts at offset 12 + 4 = 16 (0x0010)
        let mut pkt = vec![
            0x00, 0x00, // ID
            0x00, 0x00, // Flags (QR=0)
            0x00, 0x02, // QDCOUNT=2
            0x00, 0x00, // ANCOUNT=0
            0x00, 0x00, // NSCOUNT=0
            0x00, 0x00, // ARCOUNT=0
        ];
        // Q1: app.local
        pkt.extend_from_slice(&[3, b'a', b'p', b'p', 5, b'l', b'o', b'c', b'a', b'l', 0]);
        pkt.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
        pkt.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());

        // Q2: web.<ptr to offset 16 ("local")>
        pkt.extend_from_slice(&[3, b'w', b'e', b'b', 0xC0, 16]);
        pkt.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
        pkt.extend_from_slice(&(DNS_CLASS_IN | MDNS_QU_BIT).to_be_bytes());

        let qs = parse_dns_questions(&pkt).expect("compressed query");
        assert_eq!(qs.len(), 2);
        assert_eq!(qs[0].name, "app.local");
        assert_eq!(qs[1].name, "web.local");
        assert!(qs[1].unicast_requested);
    }

    #[test]
    fn ignores_response_packets_and_rejects_pointer_loops() {
        let resp = build_mdns_a_response(&[("tiwder-app.local", Ipv4Addr::new(192, 168, 1, 36))], 120);
        assert!(parse_dns_questions(&resp).is_none());

        // Pointer loop at offset 12 pointing to offset 12
        let loop_pkt = vec![
            0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0xC0, 12, 0x00, 0x01, 0x00, 0x01,
        ];
        assert!(parse_dns_questions(&loop_pkt).is_none());
    }

    #[test]
    fn encodes_rfc6762_mdns_a_response_and_roundtrips_answer_records() {
        let ip = Ipv4Addr::new(192, 168, 1, 36);
        let pkt = build_mdns_a_response(&[("tiwder-app.local", ip), ("api.local", ip)], 120);

        // Header checks
        assert_eq!(u16::from_be_bytes([pkt[0], pkt[1]]), 0);
        assert_eq!(u16::from_be_bytes([pkt[2], pkt[3]]), 0x8400);
        assert_eq!(u16::from_be_bytes([pkt[4], pkt[5]]), 0);
        assert_eq!(u16::from_be_bytes([pkt[6], pkt[7]]), 2);

        // Decode answer 1
        let (name1, pos1) = decode_dns_name(&pkt, 12).expect("decode answer 1 name");
        assert_eq!(name1, "tiwder-app.local");
        assert_eq!(u16::from_be_bytes([pkt[pos1], pkt[pos1 + 1]]), DNS_TYPE_A);
        assert_eq!(
            u16::from_be_bytes([pkt[pos1 + 2], pkt[pos1 + 3]]),
            MDNS_CLASS_IN_FLUSH
        );
        assert_eq!(
            u32::from_be_bytes([pkt[pos1 + 4], pkt[pos1 + 5], pkt[pos1 + 6], pkt[pos1 + 7]]),
            120
        );
        assert_eq!(u16::from_be_bytes([pkt[pos1 + 8], pkt[pos1 + 9]]), 4);
        assert_eq!(&pkt[pos1 + 10..pos1 + 14], &[192, 168, 1, 36]);

        // Decode answer 2
        let (name2, pos2) = decode_dns_name(&pkt, pos1 + 14).expect("decode answer 2 name");
        assert_eq!(name2, "api.local");
        assert_eq!(&pkt[pos2 + 10..pos2 + 14], &[192, 168, 1, 36]);
        assert_eq!(pos2 + 14, pkt.len());
    }
}
