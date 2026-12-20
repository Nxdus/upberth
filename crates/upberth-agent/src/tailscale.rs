use std::{
    collections::{HashMap, HashSet},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::{process::Command, sync::Mutex};
use tracing::{info, warn};
use upberth_protocol::{CaddyRouteSpec, RouteExposureMode, TailscaleStatus};

const STATUS_TIMEOUT: Duration = Duration::from_secs(3);
const SERVE_TIMEOUT: Duration = Duration::from_secs(10);
const MANAGED_STATE_FILENAME: &str = "tailscale-managed.json";

/// HTTPS ports permitted by Tailscale Funnel.
pub const FUNNEL_ALLOWED_PORTS: [u16; 3] = [443, 8443, 10000];

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ManagedEndpoint {
    pub port: u16,
    pub path: String,
    pub funnel: bool,
}

#[derive(Debug, Default)]
struct ManagedStore {
    loaded: bool,
    endpoints: HashSet<ManagedEndpoint>,
}

static MANAGED_ENDPOINTS: OnceLock<Mutex<ManagedStore>> = OnceLock::new();

fn managed_store() -> &'static Mutex<ManagedStore> {
    MANAGED_ENDPOINTS.get_or_init(|| Mutex::new(ManagedStore::default()))
}

fn state_file_path() -> PathBuf {
    let data_dir = std::env::var("UPBERTH_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(".upberth-agent"));
    data_dir.join(MANAGED_STATE_FILENAME)
}

pub fn serialize_managed_endpoints(endpoints: &HashSet<ManagedEndpoint>) -> Result<String, String> {
    let mut list: Vec<&ManagedEndpoint> = endpoints.iter().collect();
    list.sort_by(|a, b| {
        a.port
            .cmp(&b.port)
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.funnel.cmp(&b.funnel))
    });
    serde_json::to_string_pretty(&list).map_err(|e| e.to_string())
}

pub fn deserialize_managed_endpoints(raw: &str) -> Result<HashSet<ManagedEndpoint>, String> {
    let list: Vec<ManagedEndpoint> = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    Ok(list.into_iter().collect())
}

fn load_managed_endpoints_from(path: &Path) -> HashSet<ManagedEndpoint> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return HashSet::new();
    };
    match deserialize_managed_endpoints(&raw) {
        Ok(set) => set,
        Err(err) => {
            warn!(path = %path.display(), %err, "Ignoring corrupt tailscale managed state file");
            HashSet::new()
        }
    }
}

fn save_managed_endpoints_to(path: &Path, endpoints: &HashSet<ManagedEndpoint>) {
    if let Some(parent) = path.parent() {
        if let Err(err) = std::fs::create_dir_all(parent) {
            warn!(path = %parent.display(), error = %err, "Failed creating tailscale state directory");
            return;
        }
    }
    match serialize_managed_endpoints(endpoints) {
        Ok(json) => {
            if let Err(err) = std::fs::write(path, json) {
                warn!(path = %path.display(), error = %err, "Failed saving tailscale managed state");
            }
        }
        Err(err) => {
            warn!(%err, "Failed serializing tailscale managed state");
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawTailscaleStatus {
    #[serde(rename = "BackendState")]
    backend_state: Option<String>,
    #[serde(rename = "Self")]
    self_node: Option<RawTailscaleSelf>,
    #[serde(rename = "CurrentTailnet")]
    current_tailnet: Option<RawTailnet>,
}

#[derive(Debug, Deserialize)]
struct RawTailscaleSelf {
    #[serde(rename = "TailscaleIPs")]
    tailscale_ips: Option<Vec<String>>,
    #[serde(rename = "DNSName")]
    dns_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawTailnet {
    #[serde(rename = "Name")]
    name: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct RawServeStatus {
    #[serde(rename = "Web", default)]
    web: Option<HashMap<String, RawServeWebConfig>>,
    #[serde(rename = "AllowFunnel", default)]
    allow_funnel: Option<HashMap<String, bool>>,
}

#[derive(Debug, Deserialize, Default)]
struct RawServeWebConfig {
    #[serde(rename = "Handlers", default)]
    handlers: Option<HashMap<String, RawServeHandler>>,
}

#[derive(Debug, Deserialize, Default)]
struct RawServeHandler {
    #[serde(rename = "Proxy", default)]
    proxy: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedServeHandler {
    pub port: u16,
    pub path: String,
    pub proxy: String,
    pub funnel_enabled: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ObservedServeStatus {
    pub handlers: Vec<ObservedServeHandler>,
    pub funnel_ports: HashSet<u16>,
}

/// Parses the JSON output of `tailscale serve status --json`.
pub fn parse_serve_status_json(raw: &str) -> Result<ObservedServeStatus, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(ObservedServeStatus::default());
    }
    let parsed: RawServeStatus = serde_json::from_str(trimmed)
        .map_err(|err| format!("Invalid tailscale serve status JSON: {err}"))?;

    let mut funnel_ports = HashSet::new();
    if let Some(allow_funnel) = &parsed.allow_funnel {
        for (host_port, enabled) in allow_funnel {
            if *enabled {
                if let Some(port) = host_port
                    .rsplit_once(':')
                    .and_then(|(_, p)| p.parse::<u16>().ok())
                {
                    funnel_ports.insert(port);
                }
            }
        }
    }

    let mut handlers = Vec::new();
    if let Some(web) = parsed.web {
        for (host_port, web_cfg) in web {
            let Some(port) = host_port
                .rsplit_once(':')
                .and_then(|(_, p)| p.parse::<u16>().ok())
            else {
                continue;
            };
            let funnel_enabled = funnel_ports.contains(&port);
            if let Some(map) = web_cfg.handlers {
                for (raw_path, handler) in map {
                    let proxy = handler.proxy.unwrap_or_default().trim().to_string();
                    if proxy.is_empty() {
                        continue;
                    }
                    handlers.push(ObservedServeHandler {
                        port,
                        path: normalize_path_prefix(&raw_path),
                        proxy,
                        funnel_enabled,
                    });
                }
            }
        }
    }

    handlers.sort_by(|a, b| a.port.cmp(&b.port).then_with(|| a.path.cmp(&b.path)));
    Ok(ObservedServeStatus {
        handlers,
        funnel_ports,
    })
}

/// Returns true if a Tailscale Serve proxy target looks like a legacy or Upberth-managed
/// local upstream (`http://127.0.0.1:<port>` or Docker bridge `http://172.16-31.x.x:<port>`).
pub fn is_upberth_managed_upstream(proxy: &str) -> bool {
    let trimmed = proxy.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    let host_port = rest.split('/').next().unwrap_or(rest);
    if let Some(port_str) = host_port.strip_prefix("127.0.0.1:") {
        return port_str.parse::<u16>().is_ok();
    }
    if let Some((ip_str, _port)) = host_port.rsplit_once(':') {
        if let Ok(ip) = ip_str.parse::<Ipv4Addr>() {
            let [a, b, _, _] = ip.octets();
            if a == 172 && (16..=31).contains(&b) {
                return true;
            }
        }
    }
    false
}

/// Filters observed Tailscale handlers down to stale Upberth-managed handlers that are
/// not present in the desired endpoint set.
pub fn find_stale_observed_handlers(
    observed: &ObservedServeStatus,
    desired: &HashSet<ManagedEndpoint>,
) -> Vec<ObservedServeHandler> {
    observed
        .handlers
        .iter()
        .filter(|h| {
            is_upberth_managed_upstream(&h.proxy)
                && !desired
                    .iter()
                    .any(|d| d.port == h.port && d.path == h.path)
        })
        .cloned()
        .collect()
}

async fn inspect_serve_status() -> Option<ObservedServeStatus> {
    let future = Command::new("tailscale")
        .args(["serve", "status", "--json"])
        .output();

    let output = match tokio::time::timeout(STATUS_TIMEOUT, future).await {
        Ok(Ok(out)) if out.status.success() => out,
        _ => return None,
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_serve_status_json(&stdout).ok()
}

/// Parses the JSON output of `tailscale status --json` into a [`TailscaleStatus`].
pub fn parse_status_json(raw: &str) -> Result<TailscaleStatus, String> {
    let parsed: RawTailscaleStatus =
        serde_json::from_str(raw).map_err(|err| format!("Invalid tailscale status JSON: {err}"))?;

    let backend_state = parsed
        .backend_state
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let connected = backend_state.as_deref() == Some("Running");

    let tailscale_ip = parsed
        .self_node
        .as_ref()
        .and_then(|s| s.tailscale_ips.as_ref())
        .and_then(|ips| ips.iter().find(|ip| !ip.trim().is_empty()))
        .map(|ip| ip.trim().to_string());

    let dns_name = parsed
        .self_node
        .as_ref()
        .and_then(|s| s.dns_name.as_deref())
        .map(|d| d.trim().trim_end_matches('.').to_string())
        .filter(|d| !d.is_empty());

    let tailnet_name = parsed
        .current_tailnet
        .as_ref()
        .and_then(|t| t.name.as_deref())
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());

    Ok(TailscaleStatus {
        installed: true,
        connected,
        backend_state,
        tailscale_ip,
        dns_name,
        tailnet_name,
    })
}

/// Detects local Tailscale status by invoking `tailscale status --json`.
/// Returns `None` if the `tailscale` binary is not installed.
pub async fn detect_status() -> Option<TailscaleStatus> {
    let future = Command::new("tailscale")
        .args(["status", "--json"])
        .output();

    let output = match tokio::time::timeout(STATUS_TIMEOUT, future).await {
        Ok(Ok(out)) => out,
        Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Ok(Err(err)) => {
            warn!(error = %err, "Failed invoking tailscale status");
            return Some(TailscaleStatus {
                installed: true,
                connected: false,
                ..Default::default()
            });
        }
        Err(_) => {
            warn!("Timed out waiting for tailscale status --json");
            return Some(TailscaleStatus {
                installed: true,
                connected: false,
                ..Default::default()
            });
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    match parse_status_json(&stdout) {
        Ok(status) => Some(status),
        Err(err) => {
            if !output.status.success() {
                warn!(%err, "tailscale status --json exited non-zero");
            } else {
                warn!(%err, "Failed parsing tailscale status --json");
            }
            Some(TailscaleStatus {
                installed: true,
                connected: false,
                ..Default::default()
            })
        }
    }
}

/// Normalizes a route upstream for host execution of `tailscale serve/funnel`:
/// replaces `host.docker.internal:` with `127.0.0.1:` and prefixes `http://` if no scheme is present.
pub fn normalize_host_upstream(upstream: &str) -> String {
    let trimmed = upstream.trim();
    if let Some(rest) = trimmed.strip_prefix("http://") {
        let host_part = rest
            .strip_prefix("host.docker.internal:")
            .map(|r| format!("127.0.0.1:{r}"))
            .unwrap_or_else(|| rest.to_string());
        format!("http://{host_part}")
    } else if let Some(rest) = trimmed.strip_prefix("https://") {
        let host_part = rest
            .strip_prefix("host.docker.internal:")
            .map(|r| format!("127.0.0.1:{r}"))
            .unwrap_or_else(|| rest.to_string());
        format!("https://{host_part}")
    } else if let Some(rest) = trimmed.strip_prefix("host.docker.internal:") {
        format!("http://127.0.0.1:{rest}")
    } else {
        format!("http://{trimmed}")
    }
}

fn normalize_path_prefix(path_prefix: &str) -> String {
    let trimmed = path_prefix.trim();
    if trimmed.is_empty() || trimmed == "/" {
        String::new()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

/// Builds the exact `tailscale` CLI argument vector for applying a `Tailscale` route.
/// Validates Funnel port restrictions before invoking the CLI.
pub fn build_tailscale_args(route: &CaddyRouteSpec) -> Result<Vec<String>, String> {
    let port = route.listen_port.unwrap_or(443);
    if port == 0 {
        return Err("Tailscale listen_port must be between 1 and 65535".into());
    }
    if route.tailscale_funnel && !FUNNEL_ALLOWED_PORTS.contains(&port) {
        return Err(format!(
            "Tailscale Funnel only supports ports 443, 8443, or 10000 (got {port})"
        ));
    }

    let subcmd = if route.tailscale_funnel {
        "funnel"
    } else {
        "serve"
    };
    let mut args = vec![
        subcmd.to_string(),
        "--bg".to_string(),
        "--yes".to_string(),
        format!("--https={port}"),
    ];

    let path = normalize_path_prefix(&route.path_prefix);
    if !path.is_empty() {
        args.push(format!("--set-path={path}"));
    }

    args.push(normalize_host_upstream(&route.upstream));
    Ok(args)
}

fn build_tailscale_off_args(endpoint: &ManagedEndpoint) -> Vec<String> {
    let subcmd = if endpoint.funnel { "funnel" } else { "serve" };
    let mut args = vec![subcmd.to_string(), format!("--https={}", endpoint.port)];
    if !endpoint.path.is_empty() && endpoint.path != "/" {
        args.push(format!("--set-path={}", endpoint.path));
    }
    args.push("off".to_string());
    args
}

async fn run_tailscale_off(endpoint: &ManagedEndpoint) -> Result<(), (bool, String)> {
    let off_args = build_tailscale_off_args(endpoint);
    let future = Command::new("tailscale").args(&off_args).output();
    match tokio::time::timeout(SERVE_TIMEOUT, future).await {
        Ok(Ok(out)) if out.status.success() => Ok(()),
        Ok(Ok(out)) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let subcmd = if endpoint.funnel { "funnel" } else { "serve" };
            let msg = if stderr.is_empty() {
                format!("Failed disabling tailscale {subcmd} on port {}", endpoint.port)
            } else {
                format!(
                    "Failed disabling tailscale {subcmd} on port {}: {stderr}",
                    endpoint.port
                )
            };
            Err((false, msg))
        }
        Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => {
            Err((true, "tailscale binary is not installed".into()))
        }
        Ok(Err(err)) => Err((false, format!("Failed spawning tailscale off: {err}"))),
        Err(_) => Err((
            false,
            format!("Timed out disabling tailscale endpoint on port {}", endpoint.port),
        )),
    }
}

/// Reconciles routes with `exposure_mode == RouteExposureMode::Tailscale` using
/// `tailscale serve` (or `tailscale funnel` when `tailscale_funnel == true`),
/// persists managed endpoints across restarts, cleans up stale rules observed from
/// `tailscale serve status --json`, and ensures ports switched from Funnel to Serve
/// have Funnel disabled first.
pub async fn reconcile_tailscale_routes(routes: &[CaddyRouteSpec]) -> Result<usize, String> {
    let ts_routes: Vec<&CaddyRouteSpec> = routes
        .iter()
        .filter(|r| r.exposure_mode == RouteExposureMode::Tailscale)
        .collect();

    let state_path = state_file_path();
    let mut store = managed_store().lock().await;
    if !store.loaded {
        store.endpoints = load_managed_endpoints_from(&state_path);
        store.loaded = true;
    }

    let desired: HashSet<ManagedEndpoint> = ts_routes
        .iter()
        .map(|r| ManagedEndpoint {
            port: r.listen_port.unwrap_or(443),
            path: normalize_path_prefix(&r.path_prefix),
            funnel: r.tailscale_funnel,
        })
        .collect();

    let stale_managed: Vec<ManagedEndpoint> = store
        .endpoints
        .iter()
        .filter(|ep| !desired.contains(*ep))
        .cloned()
        .collect();

    // Best-effort inspect live Tailscale Serve/Funnel state so stale rules from
    // prior runs or before persistence are also cleaned up.
    let mut observed = inspect_serve_status().await.unwrap_or_default();
    let stale_observed = find_stale_observed_handlers(&observed, &desired);

    if ts_routes.is_empty() && stale_managed.is_empty() && stale_observed.is_empty() {
        return Ok(0);
    }

    let mut applied = 0usize;
    let mut errors = Vec::new();
    let mut state_dirty = false;

    // 1. Turn off previously persisted managed endpoints that are no longer desired.
    for ep in stale_managed {
        match run_tailscale_off(&ep).await {
            Ok(()) => {
                info!(
                    port = ep.port,
                    path = %ep.path,
                    funnel = ep.funnel,
                    "Disabled removed Tailscale route"
                );
                store.endpoints.remove(&ep);
                if ep.funnel {
                    observed.funnel_ports.remove(&ep.port);
                }
                state_dirty = true;
            }
            Err((true, msg)) => {
                store.endpoints.remove(&ep);
                save_managed_endpoints_to(&state_path, &store.endpoints);
                return Err(msg);
            }
            Err((false, msg)) => {
                warn!(%msg, "Failed disabling stale Tailscale route");
                errors.push(msg);
            }
        }
    }

    // 2. Turn off any stale/legacy Upberth handlers discovered via `tailscale serve status --json`.
    for obs in stale_observed {
        if obs.funnel_enabled || observed.funnel_ports.contains(&obs.port) {
            let funnel_ep = ManagedEndpoint {
                port: obs.port,
                path: obs.path.clone(),
                funnel: true,
            };
            if let Err((_, msg)) = run_tailscale_off(&funnel_ep).await {
                warn!(port = obs.port, %msg, "Best-effort funnel off for stale observed handler failed");
            } else {
                observed.funnel_ports.remove(&obs.port);
            }
        }
        let serve_ep = ManagedEndpoint {
            port: obs.port,
            path: obs.path.clone(),
            funnel: false,
        };
        match run_tailscale_off(&serve_ep).await {
            Ok(()) => {
                info!(
                    port = obs.port,
                    path = %obs.path,
                    proxy = %obs.proxy,
                    "Disabled stale observed Upberth Tailscale handler"
                );
            }
            Err((_, msg)) => {
                warn!(port = obs.port, %msg, "Best-effort serve off for stale observed handler failed");
            }
        }
    }

    // 3. Apply desired routes; ensure Funnel is turned off before applying non-Funnel serve on a funnel port.
    let desired_funnel_ports: HashSet<u16> = desired
        .iter()
        .filter(|ep| ep.funnel)
        .map(|ep| ep.port)
        .collect();

    for route in ts_routes {
        let args = match build_tailscale_args(route) {
            Ok(args) => args,
            Err(err) => {
                warn!(route_id = %route.route_id, %err, "Invalid Tailscale route");
                errors.push(err);
                continue;
            }
        };

        let subcmd = if route.tailscale_funnel {
            "funnel"
        } else {
            "serve"
        };
        let port = route.listen_port.unwrap_or(443);
        let path = normalize_path_prefix(&route.path_prefix);

        if !route.tailscale_funnel
            && FUNNEL_ALLOWED_PORTS.contains(&port)
            && !desired_funnel_ports.contains(&port)
            && observed.funnel_ports.contains(&port)
        {
            let funnel_off = ManagedEndpoint {
                port,
                path: String::new(),
                funnel: true,
            };
            match run_tailscale_off(&funnel_off).await {
                Ok(()) => {
                    info!(port, "Disabled stale Funnel before applying tailnet-only Serve");
                    observed.funnel_ports.remove(&port);
                }
                Err((_, msg)) => {
                    warn!(port, %msg, "Failed disabling Funnel before applying Serve");
                }
            }
        }

        let future = Command::new("tailscale").args(&args).output();

        match tokio::time::timeout(SERVE_TIMEOUT, future).await {
            Ok(Ok(out)) if out.status.success() => {
                info!(
                    route_id = %route.route_id,
                    subcmd,
                    port,
                    path = %path,
                    "Applied Tailscale route"
                );
                if store.endpoints.insert(ManagedEndpoint {
                    port,
                    path,
                    funnel: route.tailscale_funnel,
                }) {
                    state_dirty = true;
                }
                applied += 1;
            }
            Ok(Ok(out)) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let msg = if stderr.is_empty() {
                    format!("tailscale {subcmd} failed for route {}", route.route_id)
                } else {
                    format!("tailscale {subcmd} failed for {}: {stderr}", route.route_id)
                };
                warn!(%msg, "Failed applying Tailscale route");
                errors.push(msg);
            }
            Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                if state_dirty {
                    save_managed_endpoints_to(&state_path, &store.endpoints);
                }
                return Err("tailscale binary is not installed".into());
            }
            Ok(Err(err)) => {
                let msg = format!("Failed running tailscale {subcmd}: {err}");
                warn!(%msg, "Failed spawning tailscale");
                errors.push(msg);
            }
            Err(_) => {
                let msg = format!("Timed out running tailscale {subcmd} for {}", route.route_id);
                warn!(%msg, "Timed out applying Tailscale route");
                errors.push(msg);
            }
        }
    }

    if state_dirty {
        save_managed_endpoints_to(&state_path, &store.endpoints);
    }

    if errors.is_empty() {
        Ok(applied)
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn ts_route(
        path_prefix: &str,
        upstream: &str,
        listen_port: Option<u16>,
        tailscale_funnel: bool,
    ) -> CaddyRouteSpec {
        CaddyRouteSpec {
            route_id: Uuid::new_v4(),
            host: "homelab.tail12345.ts.net".into(),
            path_prefix: path_prefix.into(),
            upstream: upstream.into(),
            compose_target: None,
            auto_https: true,
            exposure_mode: RouteExposureMode::Tailscale,
            listen_port,
            tailscale_funnel,
        }
    }

    #[test]
    fn parses_connected_tailscale_status_json() {
        let json = r#"{
            "BackendState": "Running",
            "Self": {
                "TailscaleIPs": ["100.64.0.12", "fd7a:115c:a1e0::12"],
                "DNSName": "homelab.tail12345.ts.net."
            },
            "CurrentTailnet": {
                "Name": "tail12345.ts.net"
            }
        }"#;

        let status = parse_status_json(json).expect("valid status JSON");
        assert!(status.installed);
        assert!(status.connected);
        assert_eq!(status.backend_state.as_deref(), Some("Running"));
        assert_eq!(status.tailscale_ip.as_deref(), Some("100.64.0.12"));
        assert_eq!(status.dns_name.as_deref(), Some("homelab.tail12345.ts.net"));
        assert_eq!(status.tailnet_name.as_deref(), Some("tail12345.ts.net"));
    }

    #[test]
    fn parses_stopped_tailscale_status_json() {
        let json = r#"{
            "BackendState": "NeedsLogin",
            "Self": {
                "TailscaleIPs": [],
                "DNSName": ""
            },
            "CurrentTailnet": null
        }"#;

        let status = parse_status_json(json).expect("valid status JSON");
        assert!(status.installed);
        assert!(!status.connected);
        assert_eq!(status.backend_state.as_deref(), Some("NeedsLogin"));
        assert_eq!(status.tailscale_ip, None);
        assert_eq!(status.dns_name, None);
        assert_eq!(status.tailnet_name, None);
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(parse_status_json("not json").is_err());
    }

    #[test]
    fn normalizes_host_upstreams_for_tailscale() {
        assert_eq!(
            normalize_host_upstream("host.docker.internal:3000"),
            "http://127.0.0.1:3000"
        );
        assert_eq!(
            normalize_host_upstream("http://host.docker.internal:8080"),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            normalize_host_upstream("https://host.docker.internal:8443"),
            "https://127.0.0.1:8443"
        );
        assert_eq!(
            normalize_host_upstream("127.0.0.1:41000"),
            "http://127.0.0.1:41000"
        );
        assert_eq!(
            normalize_host_upstream("https://127.0.0.1:9443"),
            "https://127.0.0.1:9443"
        );
    }

    #[test]
    fn builds_tailscale_serve_args_with_and_without_path() {
        let root_route = ts_route("/", "host.docker.internal:3000", Some(443), false);
        assert_eq!(
            build_tailscale_args(&root_route).unwrap(),
            vec!["serve", "--bg", "--yes", "--https=443", "http://127.0.0.1:3000"]
        );

        let empty_path_route = ts_route("", "127.0.0.1:8080", None, false);
        assert_eq!(
            build_tailscale_args(&empty_path_route).unwrap(),
            vec!["serve", "--bg", "--yes", "--https=443", "http://127.0.0.1:8080"]
        );

        let sub_path_route = ts_route("/api", "host.docker.internal:4000", Some(8443), false);
        assert_eq!(
            build_tailscale_args(&sub_path_route).unwrap(),
            vec![
                "serve",
                "--bg",
                "--yes",
                "--https=8443",
                "--set-path=/api",
                "http://127.0.0.1:4000",
            ]
        );
    }

    #[test]
    fn builds_tailscale_funnel_args_and_rejects_invalid_ports() {
        for allowed in FUNNEL_ALLOWED_PORTS {
            let route = ts_route("/app", "host.docker.internal:3000", Some(allowed), true);
            let args = build_tailscale_args(&route).expect("allowed funnel port");
            assert_eq!(
                args,
                vec![
                    "funnel".to_string(),
                    "--bg".to_string(),
                    "--yes".to_string(),
                    format!("--https={allowed}"),
                    "--set-path=/app".to_string(),
                    "http://127.0.0.1:3000".to_string(),
                ]
            );
        }

        let invalid = ts_route("/", "host.docker.internal:3000", Some(3000), true);
        let err = build_tailscale_args(&invalid).expect_err("funnel port 3000 should be rejected");
        assert!(err.contains("443, 8443, or 10000"));
    }

    #[test]
    fn builds_tailscale_off_args() {
        assert_eq!(
            build_tailscale_off_args(&ManagedEndpoint {
                port: 443,
                path: String::new(),
                funnel: false,
            }),
            vec!["serve", "--https=443", "off"]
        );

        assert_eq!(
            build_tailscale_off_args(&ManagedEndpoint {
                port: 8443,
                path: "/api".into(),
                funnel: true,
            }),
            vec!["funnel", "--https=8443", "--set-path=/api", "off"]
        );
    }

    #[test]
    fn parses_serve_status_json_and_identifies_stale_upberth_handlers() {
        let json = r#"{
            "TCP": {
                "443": { "HTTPS": true },
                "8443": { "HTTPS": true },
                "9000": { "HTTPS": true }
            },
            "Web": {
                "paitong-window.tailfbbed4.ts.net:443": {
                    "Handlers": {
                        "/": { "Proxy": "http://172.23.0.2:3000" }
                    }
                },
                "paitong-window.tailfbbed4.ts.net:8443": {
                    "Handlers": {
                        "/": { "Proxy": "http://127.0.0.1:53607" }
                    }
                },
                "paitong-window.tailfbbed4.ts.net:9000": {
                    "Handlers": {
                        "/": { "Proxy": "http://192.168.1.99:8080" }
                    }
                }
            },
            "AllowFunnel": {
                "paitong-window.tailfbbed4.ts.net:443": true
            }
        }"#;

        let observed = parse_serve_status_json(json).expect("valid serve status json");
        assert!(observed.funnel_ports.contains(&443));
        assert!(!observed.funnel_ports.contains(&8443));
        assert_eq!(observed.handlers.len(), 3);

        // Only port 8443 is currently desired; port 443 (legacy 172.23.0.2) is stale,
        // while port 9000 (192.168.1.99 external LAN host) is NOT Upberth-managed and untouched.
        let mut desired = HashSet::new();
        desired.insert(ManagedEndpoint {
            port: 8443,
            path: String::new(),
            funnel: false,
        });

        let stale = find_stale_observed_handlers(&observed, &desired);
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].port, 443);
        assert_eq!(stale[0].path, "");
        assert_eq!(stale[0].proxy, "http://172.23.0.2:3000");
        assert!(stale[0].funnel_enabled);
    }

    #[test]
    fn roundtrips_managed_endpoints_serialization() {
        let mut set = HashSet::new();
        set.insert(ManagedEndpoint {
            port: 443,
            path: String::new(),
            funnel: true,
        });
        set.insert(ManagedEndpoint {
            port: 8443,
            path: "/api".into(),
            funnel: false,
        });

        let json = serialize_managed_endpoints(&set).expect("serialize endpoints");
        let parsed = deserialize_managed_endpoints(&json).expect("deserialize endpoints");
        assert_eq!(parsed, set);
    }
}
