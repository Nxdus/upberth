use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{watch, Mutex, RwLock},
    task::JoinHandle,
};
use tracing::{debug, info, warn};
use upberth_protocol::{CaddyRouteSpec, RouteExposureMode, TailscaleProtocol};
use uuid::Uuid;

use crate::caddy::INTERNAL_ROUTE_HEADER;

pub const DEFAULT_CADDY_HTTP_ADDR: &str = "127.0.0.1:80";
const MAX_HTTP_HEADER_BYTES: usize = 64 * 1024;
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);
const BRIDGES_STATE_FILENAME: &str = "tailscale-bridges.json";

fn bridges_state_path() -> PathBuf {
    let data_dir = std::env::var("UPBERTH_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(".upberth-agent"));
    data_dir.join(BRIDGES_STATE_FILENAME)
}

fn load_saved_bridge_ports() -> HashMap<Uuid, u16> {
    let path = bridges_state_path();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_bridge_ports(ports: &HashMap<Uuid, u16>) {
    let path = bridges_state_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(ports) {
        let _ = std::fs::write(&path, json);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyTarget {
    DirectTcp(String),
    CaddyBridge { caddy_addr: String, route_id: Uuid },
}

struct ActiveListener {
    target: Arc<RwLock<ProxyTarget>>,
    shutdown_tx: watch::Sender<bool>,
    handle: JoinHandle<()>,
}

struct TailscaleBridge {
    port: u16,
    shutdown_tx: watch::Sender<bool>,
    handle: JoinHandle<()>,
}

static ACTIVE_LISTENERS: OnceLock<Mutex<HashMap<u16, ActiveListener>>> = OnceLock::new();
static TAILSCALE_BRIDGES: OnceLock<Mutex<HashMap<Uuid, TailscaleBridge>>> = OnceLock::new();

fn listeners_store() -> &'static Mutex<HashMap<u16, ActiveListener>> {
    ACTIVE_LISTENERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn tailscale_bridges_store() -> &'static Mutex<HashMap<Uuid, TailscaleBridge>> {
    TAILSCALE_BRIDGES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Normalizes a route upstream address for host-native TCP forwarding.
/// Replaces a leading `host.docker.internal:` with `127.0.0.1:` and strips any
/// accidental HTTP scheme prefix.
pub fn normalize_host_upstream(upstream: &str) -> String {
    let trimmed = upstream.trim();
    let without_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed)
        .trim_end_matches('/');

    if let Some(rest) = without_scheme.strip_prefix("host.docker.internal:") {
        format!("127.0.0.1:{rest}")
    } else {
        without_scheme.to_string()
    }
}

/// Rewrites an HTTP/1.1 request head (bytes before `\r\n\r\n`) to:
/// - strip any client-supplied `X-Upberth-Internal-Route` header and inject the real `route_id`
/// - unless an `Upgrade:` header is present, replace/add `Connection: close` so keep-alive
///   clients open a fresh connection per request while WebSocket upgrades stay open.
fn rewrite_http_head(head_bytes: &[u8], route_id: Uuid) -> Vec<u8> {
    let head = String::from_utf8_lossy(head_bytes);
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let header_lines: Vec<&str> = lines.collect();

    let is_upgrade = header_lines.iter().any(|line| {
        line.split_once(':')
            .is_some_and(|(name, val)| name.trim().eq_ignore_ascii_case("upgrade") && !val.trim().is_empty())
    });

    let mut out = String::with_capacity(head_bytes.len() + 96);
    out.push_str(request_line);
    out.push_str("\r\n");

    for line in header_lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, _)) = line.split_once(':') {
            let trimmed_name = name.trim();
            if trimmed_name.eq_ignore_ascii_case(INTERNAL_ROUTE_HEADER) {
                continue;
            }
            if !is_upgrade && trimmed_name.eq_ignore_ascii_case("connection") {
                continue;
            }
        }
        out.push_str(line);
        out.push_str("\r\n");
    }

    out.push_str(&format!("{INTERNAL_ROUTE_HEADER}: {route_id}\r\n"));
    if !is_upgrade {
        out.push_str("Connection: close\r\n");
    }
    out.push_str("\r\n");
    out.into_bytes()
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn forward_connection(mut inbound: TcpStream, peer: std::net::SocketAddr, target: ProxyTarget) {
    match target {
        ProxyTarget::DirectTcp(addr) => match TcpStream::connect(&addr).await {
            Ok(mut outbound) => {
                if let Err(err) = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await {
                    debug!(%peer, target = %addr, error = %err, "LAN proxy connection closed");
                }
            }
            Err(err) => {
                warn!(%peer, target = %addr, error = %err, "LAN proxy failed connecting to upstream");
            }
        },
        ProxyTarget::CaddyBridge {
            caddy_addr,
            route_id,
        } => {
            let mut buf = Vec::with_capacity(2048);
            let mut chunk = [0u8; 2048];
            let head_end = loop {
                if let Some(pos) = find_header_end(&buf) {
                    break pos;
                }
                if buf.len() >= MAX_HTTP_HEADER_BYTES {
                    warn!(%peer, %route_id, "HTTP request header exceeded limit in Caddy bridge");
                    return;
                }
                match tokio::time::timeout(HEADER_READ_TIMEOUT, inbound.read(&mut chunk)).await {
                    Ok(Ok(0)) => {
                        debug!(%peer, %route_id, "Client closed before completing HTTP request head");
                        return;
                    }
                    Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
                    Ok(Err(err)) => {
                        debug!(%peer, %route_id, error = %err, "Error reading HTTP head in Caddy bridge");
                        return;
                    }
                    Err(_) => {
                        debug!(%peer, %route_id, "Timed out reading HTTP head in Caddy bridge");
                        return;
                    }
                }
            };

            let rewritten = rewrite_http_head(&buf[..head_end], route_id);
            let trailing = &buf[head_end + 4..];

            let mut outbound = match TcpStream::connect(&caddy_addr).await {
                Ok(stream) => stream,
                Err(err) => {
                    warn!(%peer, %caddy_addr, %route_id, error = %err, "Caddy bridge failed connecting to Caddy");
                    return;
                }
            };

            if let Err(err) = outbound.write_all(&rewritten).await {
                debug!(%peer, %caddy_addr, %route_id, error = %err, "Caddy bridge failed writing rewritten head");
                return;
            }
            if !trailing.is_empty() {
                if let Err(err) = outbound.write_all(trailing).await {
                    debug!(%peer, %caddy_addr, %route_id, error = %err, "Caddy bridge failed writing buffered body");
                    return;
                }
            }

            if let Err(err) = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await {
                debug!(%peer, %caddy_addr, %route_id, error = %err, "Caddy bridge connection closed");
            }
        }
    }
}

fn spawn_listener(
    listener: TcpListener,
    target_lock: Arc<RwLock<ProxyTarget>>,
) -> (watch::Sender<bool>, JoinHandle<()>) {
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    let handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
                accepted = listener.accept() => {
                    match accepted {
                        Ok((inbound, peer)) => {
                            let target_lock = Arc::clone(&target_lock);
                            tokio::spawn(async move {
                                let target = target_lock.read().await.clone();
                                forward_connection(inbound, peer, target).await;
                            });
                        }
                        Err(err) => {
                            warn!(port, error = %err, "LAN proxy accept error");
                            tokio::time::sleep(Duration::from_millis(50)).await;
                        }
                    }
                }
            }
        }
    });

    (shutdown_tx, handle)
}

/// Declaratively reconciles host-native LAN TCP forwarders for all `LocalPort` routes.
/// - Compose routes (`compose_target.is_some()`) bridge via Caddy (`127.0.0.1:80`) using
///   `X-Upberth-Internal-Route` so Docker internal bridges work on Windows/macOS/Linux.
/// - Non-Compose routes forward directly over TCP to their host-normalized upstream.
/// - Existing listeners on desired ports update their target in-place without dropping.
/// - Previously active ports no longer present in `routes` are stopped cleanly.
pub async fn reconcile_local_port_routes(routes: &[CaddyRouteSpec]) -> Result<usize, String> {
    let mut desired: HashMap<u16, ProxyTarget> = HashMap::new();
    for route in routes {
        if route.exposure_mode != RouteExposureMode::LocalPort {
            continue;
        }
        let Some(port) = route.listen_port else {
            warn!(
                route_id = %route.route_id,
                "Skipping LocalPort route without listen_port"
            );
            continue;
        };
        let target = if route.compose_target.is_some() {
            ProxyTarget::CaddyBridge {
                caddy_addr: DEFAULT_CADDY_HTTP_ADDR.to_string(),
                route_id: route.route_id,
            }
        } else {
            ProxyTarget::DirectTcp(normalize_host_upstream(&route.upstream))
        };
        desired.insert(port, target);
    }

    let mut listeners = listeners_store().lock().await;

    // Stop listeners that are no longer desired before binding new ones.
    let stale_ports: Vec<u16> = listeners
        .keys()
        .copied()
        .filter(|port| !desired.contains_key(port))
        .collect();

    for port in stale_ports {
        if let Some(active) = listeners.remove(&port) {
            let _ = active.shutdown_tx.send(true);
            if tokio::time::timeout(Duration::from_secs(2), active.handle)
                .await
                .is_err()
            {
                warn!(port, "Timed out waiting for LAN proxy listener to stop");
            } else {
                info!(port, "Stopped LAN proxy listener");
            }
        }
    }

    let mut applied = 0usize;
    let mut errors = Vec::new();

    for (port, target) in desired {
        if let Some(active) = listeners.get(&port) {
            let mut guard = active.target.write().await;
            if *guard != target {
                info!(port, old = ?*guard, new = ?target, "Updated LAN proxy target");
                *guard = target;
            }
            applied += 1;
            continue;
        }

        match TcpListener::bind(("0.0.0.0", port)).await {
            Ok(listener) => {
                let target_lock = Arc::new(RwLock::new(target.clone()));
                let (shutdown_tx, handle) = spawn_listener(listener, Arc::clone(&target_lock));

                info!(port, ?target, "Started host-native LAN proxy listener");
                listeners.insert(
                    port,
                    ActiveListener {
                        target: target_lock,
                        shutdown_tx,
                        handle,
                    },
                );
                applied += 1;
            }
            Err(err) => {
                let msg = format!("Failed binding LAN port {port}: {err}");
                warn!(%msg, "Could not start LAN proxy listener");
                errors.push(msg);
            }
        }
    }

    if errors.is_empty() {
        Ok(applied)
    } else {
        Err(errors.join("; "))
    }
}

/// Reconciles local `127.0.0.1:<ephemeral_port>` Caddy header bridges for Compose-backed
/// `Tailscale` routes so `tailscale serve/funnel` on the host can reach Docker-internal
/// containers across Windows, macOS, and Linux.
/// Reuses the same bound port across reconciles for a given `route_id` and shuts down
/// bridges for removed routes.
pub async fn reconcile_tailscale_bridges(
    routes: &[CaddyRouteSpec],
) -> Result<HashMap<Uuid, u16>, String> {
    let desired_ids: Vec<Uuid> = routes
        .iter()
        .filter(|r| {
            r.exposure_mode == RouteExposureMode::Tailscale
                && r.tailscale_protocol != TailscaleProtocol::Tcp
                && r.compose_target.is_some()
        })
        .map(|r| r.route_id)
        .collect();

    let mut bridges = tailscale_bridges_store().lock().await;
    let mut saved_ports = load_saved_bridge_ports();
    let mut state_dirty = false;

    let stale_ids: Vec<Uuid> = bridges
        .keys()
        .copied()
        .filter(|id| !desired_ids.contains(id))
        .collect();

    for route_id in stale_ids {
        if let Some(bridge) = bridges.remove(&route_id) {
            let _ = bridge.shutdown_tx.send(true);
            if tokio::time::timeout(Duration::from_secs(2), bridge.handle)
                .await
                .is_err()
            {
                warn!(%route_id, port = bridge.port, "Timed out stopping Tailscale Caddy bridge");
            } else {
                info!(%route_id, port = bridge.port, "Stopped Tailscale Caddy bridge");
            }
        }
        if saved_ports.remove(&route_id).is_some() {
            state_dirty = true;
        }
    }

    saved_ports.retain(|id, _| desired_ids.contains(id));

    let mut result = HashMap::new();
    let mut errors = Vec::new();

    for route_id in desired_ids {
        if let Some(existing) = bridges.get(&route_id) {
            result.insert(route_id, existing.port);
            continue;
        }

        // Prefer the previously persisted port so Tailscale Serve targets survive agent restarts.
        let bind_result = if let Some(&prev_port) = saved_ports.get(&route_id) {
            match TcpListener::bind(("127.0.0.1", prev_port)).await {
                Ok(l) => Ok(l),
                Err(_) => TcpListener::bind(("127.0.0.1", 0)).await,
            }
        } else {
            TcpListener::bind(("127.0.0.1", 0)).await
        };

        match bind_result {
            Ok(listener) => match listener.local_addr() {
                Ok(addr) => {
                    let port = addr.port();
                    let target = ProxyTarget::CaddyBridge {
                        caddy_addr: DEFAULT_CADDY_HTTP_ADDR.to_string(),
                        route_id,
                    };
                    let target_lock = Arc::new(RwLock::new(target));
                    let (shutdown_tx, handle) = spawn_listener(listener, target_lock);

                    info!(%route_id, port, "Started local Tailscale Caddy bridge");
                    bridges.insert(
                        route_id,
                        TailscaleBridge {
                            port,
                            shutdown_tx,
                            handle,
                        },
                    );
                    if saved_ports.insert(route_id, port) != Some(port) {
                        state_dirty = true;
                    }
                    result.insert(route_id, port);
                }
                Err(err) => {
                    errors.push(format!(
                        "Failed reading local address for Tailscale bridge {route_id}: {err}"
                    ));
                }
            },
            Err(err) => {
                errors.push(format!(
                    "Failed binding local Tailscale bridge for route {route_id}: {err}"
                ));
            }
        }
    }

    if state_dirty {
        save_bridge_ports(&saved_ports);
    }

    if errors.is_empty() {
        Ok(result)
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;
    use upberth_protocol::{ComposeProject, ComposeRouteTarget};

    use super::*;

    #[test]
    fn normalizes_docker_host_upstream() {
        assert_eq!(
            normalize_host_upstream("host.docker.internal:3000"),
            "127.0.0.1:3000"
        );
        assert_eq!(
            normalize_host_upstream("http://host.docker.internal:8080/"),
            "127.0.0.1:8080"
        );
        assert_eq!(
            normalize_host_upstream("127.0.0.1:41000"),
            "127.0.0.1:41000"
        );
        assert_eq!(
            normalize_host_upstream("172.18.0.5:8080"),
            "172.18.0.5:8080"
        );
    }

    #[tokio::test]
    async fn reconciles_forwards_updates_and_cleans_up_local_port() {
        // 1. Start a dummy local TCP echo server
        let echo_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind echo server");
        let echo_port = echo_listener.local_addr().unwrap().port();
        let echo_task = tokio::spawn(async move {
            while let Ok((mut socket, _)) = echo_listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    loop {
                        match socket.read(&mut buf).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                if socket.write_all(&buf[..n]).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                });
            }
        });

        // 2. Reserve an available port and release it for lan_proxy
        let probe = TcpListener::bind(("0.0.0.0", 0))
            .await
            .expect("bind probe port");
        let proxy_port = probe.local_addr().unwrap().port();
        drop(probe);

        let route = CaddyRouteSpec {
            route_id: Uuid::new_v4(),
            host: format!("local:{proxy_port}"),
            path_prefix: "/".into(),
            upstream: format!("host.docker.internal:{echo_port}"),
            compose_target: None,
            container_target: None,
            service_bucket: None,
            auto_https: false,
            exposure_mode: RouteExposureMode::LocalPort,
            listen_port: Some(proxy_port),
            tailscale_funnel: false,
            tailscale_protocol: TailscaleProtocol::Https,
        };

        // 3. Reconcile route and verify end-to-end TCP forwarding
        let applied = reconcile_local_port_routes(std::slice::from_ref(&route))
            .await
            .expect("reconcile local port route");
        assert_eq!(applied, 1);

        let mut client = TcpStream::connect(("127.0.0.1", proxy_port))
            .await
            .expect("connect to lan proxy");
        client.write_all(b"ping-upberth").await.unwrap();
        let mut resp = [0u8; 12];
        client.read_exact(&mut resp).await.unwrap();
        assert_eq!(&resp, b"ping-upberth");
        drop(client);

        // 4. Reconciling the same port again should update in-place without dropping the listener
        let applied_again = reconcile_local_port_routes(&[route])
            .await
            .expect("in-place reconcile");
        assert_eq!(applied_again, 1);

        // 5. Reconcile empty route list and confirm cleanup releases the port
        let cleared = reconcile_local_port_routes(&[])
            .await
            .expect("clear local port routes");
        assert_eq!(cleared, 0);

        let rebind = TcpListener::bind(("0.0.0.0", proxy_port)).await;
        assert!(
            rebind.is_ok(),
            "expected port {proxy_port} to be released after cleanup"
        );
        drop(rebind);
        echo_task.abort();
    }

    #[tokio::test]
    async fn caddy_bridge_injects_header_handles_keepalive_and_preserves_websocket() {
        let route_id = Uuid::new_v4();

        // Start mock Caddy server that records incoming requests and replies accordingly
        let mock_caddy = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock caddy");
        let mock_caddy_addr = mock_caddy.local_addr().unwrap().to_string();
        let (seen_tx, mut seen_rx) = mpsc::unbounded_channel::<String>();

        let caddy_task = tokio::spawn(async move {
            while let Ok((mut sock, _)) = mock_caddy.accept().await {
                let tx = seen_tx.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 2048];
                    let head_end = loop {
                        let n = sock.read(&mut tmp).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(pos) = find_header_end(&buf) {
                            break pos;
                        }
                    };
                    let raw_head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                    let is_ws = raw_head.to_ascii_lowercase().contains("upgrade: websocket");

                    if is_ws {
                        let _ = tx.send(raw_head);
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n",
                            )
                            .await;
                        // Echo one bidirectional frame to prove stream stays open
                        let mut frame = [0u8; 8];
                        if sock.read_exact(&mut frame).await.is_ok() {
                            let _ = sock.write_all(&frame).await;
                        }
                    } else {
                        // Also capture 5-byte POST body
                        while buf.len() < head_end + 4 + 5 {
                            let n = sock.read(&mut tmp).await.unwrap_or(0);
                            if n == 0 {
                                break;
                            }
                            buf.extend_from_slice(&tmp[..n]);
                        }
                        let full = String::from_utf8_lossy(&buf).to_string();
                        let _ = tx.send(full);
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok",
                            )
                            .await;
                    }
                });
            }
        });

        // Start a CaddyBridge listener pointing at our mock Caddy
        let bridge_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind bridge listener");
        let bridge_addr = bridge_listener.local_addr().unwrap();
        let target_lock = Arc::new(RwLock::new(ProxyTarget::CaddyBridge {
            caddy_addr: mock_caddy_addr,
            route_id,
        }));
        let (shutdown_tx, bridge_handle) = spawn_listener(bridge_listener, target_lock);

        // 1. Standard HTTP/1.1 keep-alive POST with spoofed internal header + body
        let mut http_client = TcpStream::connect(bridge_addr).await.unwrap();
        http_client
            .write_all(
                b"POST /hello HTTP/1.1\r\nHost: 192.168.1.36:9000\r\nConnection: keep-alive\r\nX-Upberth-Internal-Route: spoofed-id\r\nContent-Length: 5\r\n\r\nworld",
            )
            .await
            .unwrap();
        let mut resp_bytes = Vec::new();
        http_client.read_to_end(&mut resp_bytes).await.unwrap();
        let resp_str = String::from_utf8_lossy(&resp_bytes);
        assert!(resp_str.starts_with("HTTP/1.1 200 OK"));
        assert!(resp_str.ends_with("\r\n\r\nok"));

        let seen_http = seen_rx.recv().await.unwrap();
        assert!(
            seen_http.contains(&format!("{INTERNAL_ROUTE_HEADER}: {route_id}\r\n")),
            "expected injected route header, got: {seen_http}"
        );
        assert!(
            !seen_http.contains("spoofed-id"),
            "spoofed internal route header must be stripped: {seen_http}"
        );
        assert!(
            seen_http.contains("Connection: close\r\n"),
            "expected Connection: close, got: {seen_http}"
        );
        assert!(
            !seen_http.to_ascii_lowercase().contains("connection: keep-alive"),
            "keep-alive should be replaced with close: {seen_http}"
        );
        assert!(seen_http.ends_with("\r\n\r\nworld"));

        // 2. WebSocket upgrade must keep Connection: Upgrade and stream bidirectionally
        let mut ws_client = TcpStream::connect(bridge_addr).await.unwrap();
        ws_client
            .write_all(
                b"GET /ws HTTP/1.1\r\nHost: 192.168.1.36:9000\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: abc==\r\n\r\n",
            )
            .await
            .unwrap();

        let mut ws_resp = [0u8; 85];
        let mut read_total = 0;
        while read_total < ws_resp.len() {
            let n = ws_client.read(&mut ws_resp[read_total..]).await.unwrap();
            assert!(n > 0);
            read_total += n;
            if find_header_end(&ws_resp[..read_total]).is_some() {
                break;
            }
        }
        let ws_head = String::from_utf8_lossy(&ws_resp[..read_total]);
        assert!(ws_head.starts_with("HTTP/1.1 101 Switching Protocols"));

        ws_client.write_all(b"ws-frame").await.unwrap();
        let mut echoed = [0u8; 8];
        ws_client.read_exact(&mut echoed).await.unwrap();
        assert_eq!(&echoed, b"ws-frame");

        let seen_ws = seen_rx.recv().await.unwrap();
        assert!(seen_ws.contains(&format!("{INTERNAL_ROUTE_HEADER}: {route_id}")));
        assert!(seen_ws.contains("Upgrade: websocket"));
        assert!(seen_ws.contains("Connection: Upgrade"));
        assert!(
            !seen_ws.to_ascii_lowercase().contains("connection: close"),
            "WebSocket upgrade must NOT force Connection: close: {seen_ws}"
        );

        let _ = shutdown_tx.send(true);
        let _ = bridge_handle.await;
        caddy_task.abort();
    }

    #[tokio::test]
    async fn tailscale_bridges_reuse_port_and_clean_up() {
        let route_id = Uuid::new_v4();
        let compose_ts_route = CaddyRouteSpec {
            container_target: None,
            route_id,
            host: "homelab.tail123.ts.net".into(),
            path_prefix: "/".into(),
            upstream: "172.18.0.2:3000".into(),
            service_bucket: None,
            compose_target: Some(ComposeRouteTarget {
                application_id: Uuid::new_v4(),
                project: ComposeProject {
                    name: "demo".into(),
                    legacy_deployments: None,
                },
                service: "front".into(),
                port: 3000,
            }),
            auto_https: true,
            exposure_mode: RouteExposureMode::Tailscale,
            listen_port: Some(443),
            tailscale_funnel: false,
            tailscale_protocol: TailscaleProtocol::Https,
        };

        let first = reconcile_tailscale_bridges(std::slice::from_ref(&compose_ts_route))
            .await
            .expect("create bridge");
        let port1 = *first.get(&route_id).expect("bridge port assigned");
        assert!(port1 > 0);

        let second = reconcile_tailscale_bridges(&[compose_ts_route])
            .await
            .expect("reuse bridge");
        assert_eq!(second.get(&route_id), Some(&port1));

        let cleared = reconcile_tailscale_bridges(&[])
            .await
            .expect("clear bridges");
        assert!(cleared.is_empty());

        let rebind = TcpListener::bind(("127.0.0.1", port1)).await;
        assert!(
            rebind.is_ok(),
            "expected Tailscale bridge port {port1} to be released after cleanup"
        );
    }
}
