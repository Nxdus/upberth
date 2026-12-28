use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::{process::Command, sync::Mutex};
use tracing::{info, warn};
use upberth_protocol::{
    AppTailscaleSidecarAction, AppTailscaleSidecarCommand, AppTailscaleSidecarConfig,
    AppTailscaleSidecarResponse, AppTailscaleSidecarStatus, CaddyRouteSpec, RouteExposureMode,
    TailscaleControlAction, TailscaleControlCommand, TailscaleControlResponse, TailscaleProtocol,
    TailscaleStatus,
};
use uuid::Uuid;

const STATUS_TIMEOUT: Duration = Duration::from_secs(3);
const SERVE_TIMEOUT: Duration = Duration::from_secs(10);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(20);
const SIDECAR_START_TIMEOUT: Duration = Duration::from_secs(45);
const MANAGED_STATE_FILENAME: &str = "tailscale-managed.json";
pub const SIDECAR_IMAGE: &str = "tailscale/tailscale:stable";

/// HTTPS/TCP ports permitted by Tailscale Funnel.
pub const FUNNEL_ALLOWED_PORTS: [u16; 3] = [443, 8443, 10000];

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ManagedEndpoint {
    pub port: u16,
    pub path: String,
    pub funnel: bool,
    #[serde(default)]
    pub tcp: bool,
}

#[derive(Debug, Default)]
pub struct TailscaleReconcileOutcome {
    pub applied: usize,
    pub errors: Vec<String>,
    pub route_errors: BTreeMap<Uuid, String>,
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
            .then_with(|| a.tcp.cmp(&b.tcp))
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
    #[serde(rename = "AuthURL")]
    auth_url: Option<String>,
    #[serde(rename = "CertDomains")]
    cert_domains: Option<Vec<String>>,
    #[serde(rename = "Health")]
    health: Option<Vec<String>>,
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
    #[serde(rename = "CapMap")]
    cap_map: Option<HashMap<String, serde_json::Value>>,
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
    #[serde(rename = "TCP", default)]
    tcp: Option<HashMap<String, serde_json::Value>>,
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
    pub tcp_ports: HashSet<u16>,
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

    let mut tcp_ports = HashSet::new();
    if let Some(tcp_map) = &parsed.tcp {
        for (port_str, entry) in tcp_map {
            let has_forward = entry
                .get("TCPForward")
                .and_then(|v| v.as_str())
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            if has_forward {
                if let Ok(port) = port_str.parse::<u16>() {
                    tcp_ports.insert(port);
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
        tcp_ports,
    })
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

    let tailscale_ips: Vec<String> = parsed
        .self_node
        .as_ref()
        .and_then(|s| s.tailscale_ips.as_ref())
        .map(|ips| {
            ips.iter()
                .map(|ip| ip.trim().to_string())
                .filter(|ip| !ip.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let tailscale_ip = tailscale_ips.first().cloned();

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

    let auth_url = parsed
        .auth_url
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty());

    let https_enabled = parsed
        .cert_domains
        .as_ref()
        .map(|domains| domains.iter().any(|d| !d.trim().is_empty()));

    let funnel_capable = parsed.self_node.as_ref().and_then(|s| {
        s.cap_map.as_ref().map(|caps| {
            caps.keys().any(|k| {
                let lower = k.to_ascii_lowercase();
                lower == "funnel" || lower.ends_with("/cap/funnel") || lower.contains("funnel")
            })
        })
    });

    let health = parsed
        .health
        .unwrap_or_default()
        .into_iter()
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
        .collect();

    Ok(TailscaleStatus {
        installed: true,
        connected,
        backend_state,
        tailscale_ip,
        tailscale_ips,
        dns_name,
        tailnet_name,
        auth_url,
        https_enabled,
        funnel_capable,
        health,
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
    let is_tcp = route.tailscale_protocol == TailscaleProtocol::Tcp;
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

    if is_tcp {
        let host_upstream = normalize_host_upstream(&route.upstream);
        let addr = host_upstream
            .strip_prefix("http://")
            .or_else(|| host_upstream.strip_prefix("https://"))
            .unwrap_or(&host_upstream);
        let addr = addr.split('/').next().unwrap_or(addr);
        return Ok(vec![
            subcmd.to_string(),
            "--bg".to_string(),
            "--yes".to_string(),
            format!("--tcp={port}"),
            format!("tcp://{addr}"),
        ]);
    }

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
    if endpoint.tcp {
        return vec![
            subcmd.to_string(),
            format!("--tcp={}", endpoint.port),
            "off".to_string(),
        ];
    }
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

/// Detects ports that mix Tailnet-private Serve routes and Public Funnel routes.
/// Tailscale's `AllowFunnel` applies per port, so mixing both on one port risks
/// exposing private paths publicly.
pub fn find_mixed_funnel_ports(routes: &[&CaddyRouteSpec]) -> HashSet<u16> {
    let mut port_flags: HashMap<u16, (bool, bool)> = HashMap::new();
    for route in routes {
        let port = route.listen_port.unwrap_or(443);
        let entry = port_flags.entry(port).or_insert((false, false));
        if route.tailscale_funnel {
            entry.0 = true;
        } else {
            entry.1 = true;
        }
    }
    port_flags
        .into_iter()
        .filter_map(|(port, (has_funnel, has_private))| (has_funnel && has_private).then_some(port))
        .collect()
}

fn extract_auth_url(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|token| {
        let cleaned = token.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | ',' | ';'));
        if cleaned.starts_with("https://login.tailscale.com/") {
            Some(cleaned.to_string())
        } else {
            None
        }
    })
}

/// Runs a Tailscale lifecycle action (`status`, `up`, or `down`) on this host.
/// Auth keys are passed directly to the CLI and never logged.
pub async fn control_tailscale(cmd: TailscaleControlCommand) -> TailscaleControlResponse {
    match cmd.action {
        TailscaleControlAction::Status => {
            let status = detect_status().await;
            let auth_url = status.as_ref().and_then(|s| s.auth_url.clone());
            let installed = status.as_ref().map(|s| s.installed).unwrap_or(false);
            TailscaleControlResponse {
                request_id: cmd.request_id,
                success: status.is_some(),
                status,
                auth_url,
                output: String::new(),
                error: if installed {
                    None
                } else {
                    Some("tailscale binary is not installed on this host".into())
                },
            }
        }
        TailscaleControlAction::Down => {
            let future = Command::new("tailscale").arg("down").output();
            match tokio::time::timeout(CONTROL_TIMEOUT, future).await {
                Ok(Ok(out)) if out.status.success() => {
                    let status = detect_status().await;
                    TailscaleControlResponse {
                        request_id: cmd.request_id,
                        success: true,
                        status,
                        auth_url: None,
                        output: String::from_utf8_lossy(&out.stdout).trim().to_string(),
                        error: None,
                    }
                }
                Ok(Ok(out)) => {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    TailscaleControlResponse {
                        request_id: cmd.request_id,
                        success: false,
                        status: detect_status().await,
                        auth_url: None,
                        output: String::from_utf8_lossy(&out.stdout).trim().to_string(),
                        error: Some(if stderr.is_empty() {
                            "tailscale down failed".into()
                        } else {
                            stderr
                        }),
                    }
                }
                Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                    TailscaleControlResponse {
                        request_id: cmd.request_id,
                        success: false,
                        status: None,
                        auth_url: None,
                        output: String::new(),
                        error: Some("tailscale binary is not installed on this host".into()),
                    }
                }
                Ok(Err(err)) => TailscaleControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    status: None,
                    auth_url: None,
                    output: String::new(),
                    error: Some(format!("Failed spawning tailscale down: {err}")),
                },
                Err(_) => TailscaleControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    status: detect_status().await,
                    auth_url: None,
                    output: String::new(),
                    error: Some("Timed out running tailscale down".into()),
                },
            }
        }
        TailscaleControlAction::Up { auth_key } => {
            let mut command = Command::new("tailscale");
            command.arg("up");
            let trimmed_key = auth_key
                .as_deref()
                .map(str::trim)
                .filter(|k| !k.is_empty());
            if let Some(key) = trimmed_key {
                command.arg(format!("--auth-key={key}"));
            }
            command.arg("--timeout=15s");

            // Give interactive logins a short timeout so the server receives the auth URL promptly.
            match tokio::time::timeout(CONTROL_TIMEOUT, command.output()).await {
                Ok(Ok(out)) => {
                    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    let status = detect_status().await;
                    let auth_url = extract_auth_url(&stderr)
                        .or_else(|| extract_auth_url(&stdout))
                        .or_else(|| status.as_ref().and_then(|s| s.auth_url.clone()));
                    let connected = status.as_ref().map(|s| s.connected).unwrap_or(false);
                    let ok = out.status.success() || connected || auth_url.is_some();
                    let error = if ok {
                        None
                    } else if !stderr.is_empty() {
                        Some(stderr)
                    } else if !stdout.is_empty() {
                        Some(stdout.clone())
                    } else {
                        Some("tailscale up did not complete".into())
                    };
                    TailscaleControlResponse {
                        request_id: cmd.request_id,
                        success: ok,
                        status,
                        auth_url,
                        output: stdout,
                        error,
                    }
                }
                Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                    TailscaleControlResponse {
                        request_id: cmd.request_id,
                        success: false,
                        status: None,
                        auth_url: None,
                        output: String::new(),
                        error: Some("tailscale binary is not installed on this host".into()),
                    }
                }
                Ok(Err(err)) => TailscaleControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    status: None,
                    auth_url: None,
                    output: String::new(),
                    error: Some(format!("Failed spawning tailscale up: {err}")),
                },
                Err(_) => {
                    let status = detect_status().await;
                    let auth_url = status.as_ref().and_then(|s| s.auth_url.clone());
                    TailscaleControlResponse {
                        request_id: cmd.request_id,
                        success: auth_url.is_some(),
                        status,
                        auth_url,
                        output: String::new(),
                        error: Some(
                            "Tailscale is waiting for login approval; open the login URL if shown."
                                .into(),
                        ),
                    }
                }
            }
        }
    }
}

/// Reconciles routes with `exposure_mode == RouteExposureMode::Tailscale` using
/// `tailscale serve` (or `tailscale funnel` when `tailscale_funnel == true`),
/// persists managed endpoints across restarts, **only** turns off endpoints that
/// Upberth itself persisted (never deleting user-owned Serve rules), blocks mixed
/// Funnel + Private routes on the same port, and reports per-route errors.
pub async fn reconcile_tailscale_routes(routes: &[CaddyRouteSpec]) -> TailscaleReconcileOutcome {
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

    let mixed_funnel_ports = find_mixed_funnel_ports(&ts_routes);

    let desired: HashSet<ManagedEndpoint> = ts_routes
        .iter()
        .filter(|r| !mixed_funnel_ports.contains(&r.listen_port.unwrap_or(443)))
        .map(|r| {
            let is_tcp = r.tailscale_protocol == TailscaleProtocol::Tcp;
            ManagedEndpoint {
                port: r.listen_port.unwrap_or(443),
                path: if is_tcp {
                    String::new()
                } else {
                    normalize_path_prefix(&r.path_prefix)
                },
                funnel: r.tailscale_funnel,
                tcp: is_tcp,
            }
        })
        .collect();

    let stale_managed: Vec<ManagedEndpoint> = store
        .endpoints
        .iter()
        .filter(|ep| !desired.contains(*ep))
        .cloned()
        .collect();

    if ts_routes.is_empty() && stale_managed.is_empty() {
        return TailscaleReconcileOutcome::default();
    }

    let mut observed = inspect_serve_status().await.unwrap_or_default();
    let mut outcome = TailscaleReconcileOutcome::default();
    let mut state_dirty = false;

    // 1. Turn off ONLY previously persisted Upberth-managed endpoints that are no longer desired.
    //    User-owned `tailscale serve` rules outside `tailscale-managed.json` are never touched.
    for ep in stale_managed {
        match run_tailscale_off(&ep).await {
            Ok(()) => {
                info!(
                    port = ep.port,
                    path = %ep.path,
                    funnel = ep.funnel,
                    tcp = ep.tcp,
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
                outcome.errors.push(msg.clone());
                for route in &ts_routes {
                    outcome.route_errors.insert(route.route_id, msg.clone());
                }
                return outcome;
            }
            Err((false, msg)) => {
                warn!(%msg, "Failed disabling stale Tailscale route");
                outcome.errors.push(msg);
            }
        }
    }

    // 2. Apply desired routes; block mixed Funnel+Private ports and ensure Funnel is disabled
    //    before switching a managed port back to Tailnet-only Serve.
    let desired_funnel_ports: HashSet<u16> = desired
        .iter()
        .filter(|ep| ep.funnel)
        .map(|ep| ep.port)
        .collect();

    for route in ts_routes {
        let port = route.listen_port.unwrap_or(443);
        if mixed_funnel_ports.contains(&port) {
            let msg = format!(
                "Cannot mix Tailscale Funnel and Tailnet-private routes on port {port}; use separate ports"
            );
            warn!(route_id = %route.route_id, port, %msg);
            outcome.route_errors.insert(route.route_id, msg.clone());
            outcome.errors.push(msg);
            continue;
        }

        let args = match build_tailscale_args(route) {
            Ok(args) => args,
            Err(err) => {
                warn!(route_id = %route.route_id, %err, "Invalid Tailscale route");
                outcome.route_errors.insert(route.route_id, err.clone());
                outcome.errors.push(err);
                continue;
            }
        };

        let is_tcp = route.tailscale_protocol == TailscaleProtocol::Tcp;
        let subcmd = if route.tailscale_funnel {
            "funnel"
        } else {
            "serve"
        };
        let path = if is_tcp {
            String::new()
        } else {
            normalize_path_prefix(&route.path_prefix)
        };

        if !route.tailscale_funnel
            && FUNNEL_ALLOWED_PORTS.contains(&port)
            && !desired_funnel_ports.contains(&port)
            && observed.funnel_ports.contains(&port)
        {
            let funnel_off = ManagedEndpoint {
                port,
                path: String::new(),
                funnel: true,
                tcp: is_tcp,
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
                    tcp = is_tcp,
                    "Applied Tailscale route"
                );
                if store.endpoints.insert(ManagedEndpoint {
                    port,
                    path,
                    funnel: route.tailscale_funnel,
                    tcp: is_tcp,
                }) {
                    state_dirty = true;
                }
                outcome.applied += 1;
            }
            Ok(Ok(out)) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let msg = if stderr.is_empty() {
                    format!("tailscale {subcmd} failed for route {}", route.route_id)
                } else {
                    format!("tailscale {subcmd} failed: {stderr}")
                };
                warn!(route_id = %route.route_id, %msg, "Failed applying Tailscale route");
                outcome.route_errors.insert(route.route_id, msg.clone());
                outcome.errors.push(msg);
            }
            Ok(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => {
                if state_dirty {
                    save_managed_endpoints_to(&state_path, &store.endpoints);
                }
                let msg = "tailscale binary is not installed".to_string();
                outcome.errors.push(msg.clone());
                outcome.route_errors.insert(route.route_id, msg);
                return outcome;
            }
            Ok(Err(err)) => {
                let msg = format!("Failed running tailscale {subcmd}: {err}");
                warn!(route_id = %route.route_id, %msg, "Failed spawning tailscale");
                outcome.route_errors.insert(route.route_id, msg.clone());
                outcome.errors.push(msg);
            }
            Err(_) => {
                let msg = format!("Timed out running tailscale {subcmd} on port {port}");
                warn!(route_id = %route.route_id, %msg, "Timed out applying Tailscale route");
                outcome.route_errors.insert(route.route_id, msg.clone());
                outcome.errors.push(msg);
            }
        }
    }

    if state_dirty {
        save_managed_endpoints_to(&state_path, &store.endpoints);
    }

    outcome
}

pub fn sidecar_container_name(application_id: Uuid) -> String {
    let short = application_id.simple().to_string();
    format!("upberth-ts-{}", &short[..12])
}

pub fn sidecar_volume_name(application_id: Uuid) -> String {
    let short = application_id.simple().to_string();
    format!("upberth_ts_{}", &short[..12])
}

/// Validates a Tailscale MagicDNS hostname label (`[a-z0-9]`, internal hyphens, 1..=63 chars).
pub fn validate_sidecar_hostname(raw: &str) -> Result<String, String> {
    let host = raw.trim().to_ascii_lowercase();
    if host.is_empty() || host.len() > 63 {
        return Err("Hostname must be between 1 and 63 characters".into());
    }
    if host.starts_with('-') || host.ends_with('-') {
        return Err("Hostname cannot start or end with a hyphen".into());
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("Hostname may only contain lowercase letters, digits, and hyphens".into());
    }
    Ok(host)
}

/// Builds `tailscale serve/funnel` args executed inside a per-app sidecar container.
/// Preserves container-routable upstreams (`host.docker.internal` or Docker bridge IP).
pub fn build_sidecar_serve_args(
    upstream: &str,
    listen_port: u16,
    funnel: bool,
    protocol: TailscaleProtocol,
) -> Result<Vec<String>, String> {
    if listen_port == 0 {
        return Err("Sidecar listen_port must be between 1 and 65535".into());
    }
    if funnel && !FUNNEL_ALLOWED_PORTS.contains(&listen_port) {
        return Err(format!(
            "Tailscale Funnel only supports ports 443, 8443, or 10000 (got {listen_port})"
        ));
    }
    let subcmd = if funnel { "funnel" } else { "serve" };
    let trimmed = upstream.trim();
    if protocol == TailscaleProtocol::Tcp {
        let addr = trimmed
            .strip_prefix("http://")
            .or_else(|| trimmed.strip_prefix("https://"))
            .or_else(|| trimmed.strip_prefix("tcp://"))
            .unwrap_or(trimmed);
        let addr = addr.split('/').next().unwrap_or(addr);
        return Ok(vec![
            subcmd.to_string(),
            "--bg".to_string(),
            "--yes".to_string(),
            format!("--tcp={listen_port}"),
            format!("tcp://{addr}"),
        ]);
    }

    let url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    Ok(vec![
        subcmd.to_string(),
        "--bg".to_string(),
        "--yes".to_string(),
        format!("--https={listen_port}"),
        url,
    ])
}

async fn docker_output(args: &[String], timeout: Duration) -> Result<std::process::Output, String> {
    let future = Command::new("docker").args(args).output();
    match tokio::time::timeout(timeout, future).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(err)) => Err(format!("Failed running docker: {err}")),
        Err(_) => Err("Timed out waiting for docker command".into()),
    }
}

async fn inspect_sidecar_container(container: &str) -> (bool, bool, Option<String>) {
    let args = vec![
        "inspect".to_string(),
        "--format".to_string(),
        "{{.State.Running}}|{{.Config.Hostname}}".to_string(),
        container.to_string(),
    ];
    match docker_output(&args, STATUS_TIMEOUT).await {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let mut parts = text.splitn(2, '|');
            let running = parts.next() == Some("true");
            let hostname = parts
                .next()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            (true, running, hostname)
        }
        _ => (false, false, None),
    }
}

async fn inspect_sidecar_tailscale_status(container: &str) -> Option<TailscaleStatus> {
    let args = vec![
        "exec".to_string(),
        container.to_string(),
        "tailscale".to_string(),
        "status".to_string(),
        "--json".to_string(),
    ];
    let out = docker_output(&args, STATUS_TIMEOUT).await.ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_status_json(&stdout).ok()
}

async fn inspect_sidecar_serving(container: &str) -> bool {
    let args = vec![
        "exec".to_string(),
        container.to_string(),
        "tailscale".to_string(),
        "serve".to_string(),
        "status".to_string(),
        "--json".to_string(),
    ];
    let Ok(out) = docker_output(&args, STATUS_TIMEOUT).await else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    match parse_serve_status_json(&stdout) {
        Ok(obs) => !obs.handlers.is_empty() || !obs.tcp_ports.is_empty(),
        Err(_) => false,
    }
}

pub async fn inspect_sidecar_status(application_id: Uuid) -> AppTailscaleSidecarStatus {
    let container_name = sidecar_container_name(application_id);
    let (exists, running, _) = inspect_sidecar_container(&container_name).await;
    if !exists {
        return AppTailscaleSidecarStatus {
            application_id,
            container_name,
            running: false,
            connected: false,
            ..Default::default()
        };
    }
    if !running {
        return AppTailscaleSidecarStatus {
            application_id,
            container_name,
            running: false,
            connected: false,
            backend_state: Some("Stopped".into()),
            ..Default::default()
        };
    }
    match inspect_sidecar_tailscale_status(&container_name).await {
        Some(ts) => {
            let serving = if ts.connected {
                inspect_sidecar_serving(&container_name).await
            } else {
                false
            };
            AppTailscaleSidecarStatus {
                application_id,
                container_name,
                running: true,
                connected: ts.connected,
                backend_state: ts.backend_state,
                dns_name: ts.dns_name,
                tailscale_ips: ts.tailscale_ips,
                auth_url: ts.auth_url,
                https_enabled: ts.https_enabled,
                funnel_capable: ts.funnel_capable,
                serving,
                error: None,
            }
        }
        None => AppTailscaleSidecarStatus {
            application_id,
            container_name,
            running: true,
            connected: false,
            backend_state: Some("Starting".into()),
            error: None,
            ..Default::default()
        },
    }
}

async fn apply_sidecar_serve(
    container_name: &str,
    config: &AppTailscaleSidecarConfig,
    upstream: &str,
) -> Result<(), String> {
    let args = build_sidecar_serve_args(
        upstream,
        config.listen_port,
        config.funnel,
        config.protocol,
    )?;

    // Ensure clean state when switching Funnel <-> Private or port/protocol inside the sidecar.
    let reset_args = vec![
        "exec".to_string(),
        container_name.to_string(),
        "tailscale".to_string(),
        "serve".to_string(),
        "reset".to_string(),
    ];
    let _ = docker_output(&reset_args, SERVE_TIMEOUT).await;

    let mut exec_args = vec![
        "exec".to_string(),
        container_name.to_string(),
        "tailscale".to_string(),
    ];
    exec_args.extend(args);
    let out = docker_output(&exec_args, SERVE_TIMEOUT).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "Failed configuring tailscale serve inside sidecar".into()
        } else {
            stderr
        });
    }
    Ok(())
}

async fn upsert_sidecar(
    request_id: Uuid,
    config: AppTailscaleSidecarConfig,
    auth_key: Option<String>,
) -> AppTailscaleSidecarResponse {
    let app_id = config.application_id;
    let hostname = match validate_sidecar_hostname(&config.hostname) {
        Ok(h) => h,
        Err(err) => {
            return AppTailscaleSidecarResponse {
                request_id,
                success: false,
                status: None,
                output: String::new(),
                error: Some(err),
            };
        }
    };

    if config.funnel && !FUNNEL_ALLOWED_PORTS.contains(&config.listen_port) {
        return AppTailscaleSidecarResponse {
            request_id,
            success: false,
            status: None,
            output: String::new(),
            error: Some(format!(
                "Tailscale Funnel only supports ports 443, 8443, or 10000 (got {})",
                config.listen_port
            )),
        };
    }

    let container_name = sidecar_container_name(app_id);
    let volume_name = sidecar_volume_name(app_id);

    // Ensure shared Docker network exists so non-Compose apps are reachable.
    let _ = docker_output(
        &[
            "network".into(),
            "create".into(),
            crate::caddy::PROXY_NETWORK.into(),
        ],
        SERVE_TIMEOUT,
    )
    .await;

    let (exists, running, current_hostname) = inspect_sidecar_container(&container_name).await;
    let trimmed_key = auth_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    let needs_recreate = !exists
        || current_hostname.as_deref() != Some(hostname.as_str())
        || trimmed_key.is_some();

    if needs_recreate {
        if exists {
            let _ = docker_output(
                &["rm".into(), "-f".into(), container_name.clone()],
                SERVE_TIMEOUT,
            )
            .await;
        }
        let mut run_args = vec![
            "run".into(),
            "-d".into(),
            "--name".into(),
            container_name.clone(),
            "--hostname".into(),
            hostname.clone(),
            "--restart".into(),
            "unless-stopped".into(),
            "--network".into(),
            crate::caddy::PROXY_NETWORK.into(),
            "--add-host=host.docker.internal:host-gateway".into(),
            "-e".into(),
            "TS_STATE_DIR=/var/lib/tailscale".into(),
            "-e".into(),
            "TS_USERSPACE=true".into(),
            "-e".into(),
            format!("TS_HOSTNAME={hostname}"),
            "-v".into(),
            format!("{volume_name}:/var/lib/tailscale"),
        ];
        if let Some(key) = trimmed_key {
            // Never log `run_args` or `key`.
            run_args.push("-e".into());
            run_args.push(format!("TS_AUTHKEY={key}"));
        }
        run_args.push(SIDECAR_IMAGE.into());

        match docker_output(&run_args, SIDECAR_START_TIMEOUT).await {
            Ok(out) if out.status.success() => {
                info!(app_id = %app_id, container = %container_name, %hostname, "Started Tailscale sidecar container");
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return AppTailscaleSidecarResponse {
                    request_id,
                    success: false,
                    status: Some(inspect_sidecar_status(app_id).await),
                    output: String::new(),
                    error: Some(if stderr.is_empty() {
                        "Failed starting Tailscale sidecar container".into()
                    } else {
                        stderr
                    }),
                };
            }
            Err(err) => {
                return AppTailscaleSidecarResponse {
                    request_id,
                    success: false,
                    status: None,
                    output: String::new(),
                    error: Some(err),
                };
            }
        }
    } else if !running {
        let _ = docker_output(
            &["start".into(), container_name.clone()],
            SERVE_TIMEOUT,
        )
        .await;
    }

    // Wait briefly for tailscaled inside the sidecar to initialize.
    let mut status = inspect_sidecar_status(app_id).await;
    for _ in 0..8 {
        if status.connected || status.auth_url.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(750)).await;
        status = inspect_sidecar_status(app_id).await;
    }

    let upstream = if let Some(target) = &config.compose_target {
        match crate::compose::route_upstream(target, &container_name).await {
            Ok(Some(resolved)) => resolved,
            Ok(None) => {
                let msg = format!(
                    "Compose service '{}' is not running or has no reachable port",
                    target.service
                );
                status.error = Some(msg.clone());
                return AppTailscaleSidecarResponse {
                    request_id,
                    success: false,
                    status: Some(status),
                    output: String::new(),
                    error: Some(msg),
                };
            }
            Err(err) => {
                status.error = Some(err.clone());
                return AppTailscaleSidecarResponse {
                    request_id,
                    success: false,
                    status: Some(status),
                    output: String::new(),
                    error: Some(err),
                };
            }
        }
    } else {
        config.upstream.clone()
    };

    if status.connected {
        if let Err(err) = apply_sidecar_serve(&container_name, &config, &upstream).await {
            status.serving = false;
            status.error = Some(err.clone());
            return AppTailscaleSidecarResponse {
                request_id,
                success: false,
                status: Some(status),
                output: String::new(),
                error: Some(err),
            };
        }
        status.serving = true;
    }

    AppTailscaleSidecarResponse {
        request_id,
        success: true,
        status: Some(status.clone()),
        output: if status.connected {
            format!("Sidecar {container_name} active on {}", status.dns_name.unwrap_or(hostname))
        } else {
            format!("Sidecar {container_name} started; complete Tailscale login to activate serving.")
        },
        error: None,
    }
}

pub async fn control_app_sidecar(cmd: AppTailscaleSidecarCommand) -> AppTailscaleSidecarResponse {
    match cmd.action {
        AppTailscaleSidecarAction::Status { application_id } => {
            let status = inspect_sidecar_status(application_id).await;
            AppTailscaleSidecarResponse {
                request_id: cmd.request_id,
                success: true,
                status: Some(status),
                output: String::new(),
                error: None,
            }
        }
        AppTailscaleSidecarAction::Upsert { config, auth_key } => {
            upsert_sidecar(cmd.request_id, *config, auth_key).await
        }
        AppTailscaleSidecarAction::Remove {
            application_id,
            purge_state,
        } => {
            let container_name = sidecar_container_name(application_id);
            let _ = docker_output(
                &["rm".into(), "-f".into(), container_name.clone()],
                SERVE_TIMEOUT,
            )
            .await;
            if purge_state {
                let volume_name = sidecar_volume_name(application_id);
                let _ = docker_output(
                    &["volume".into(), "rm".into(), volume_name],
                    SERVE_TIMEOUT,
                )
                .await;
            }
            AppTailscaleSidecarResponse {
                request_id: cmd.request_id,
                success: true,
                status: Some(AppTailscaleSidecarStatus {
                    application_id,
                    container_name,
                    running: false,
                    connected: false,
                    ..Default::default()
                }),
                output: "Tailscale sidecar removed".into(),
                error: None,
            }
        }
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
            container_target: None,
            service_bucket: None,
            auto_https: true,
            exposure_mode: RouteExposureMode::Tailscale,
            listen_port,
            tailscale_funnel,
            tailscale_protocol: TailscaleProtocol::Https,
        }
    }

    #[test]
    fn parses_connected_tailscale_status_json() {
        let json = r#"{
            "BackendState": "Running",
            "CertDomains": ["homelab.tail12345.ts.net"],
            "Health": ["Some warning"],
            "Self": {
                "TailscaleIPs": ["100.64.0.12", "fd7a:115c:a1e0::12"],
                "DNSName": "homelab.tail12345.ts.net.",
                "CapMap": { "https://tailscale.com/cap/funnel": null }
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
        assert_eq!(status.tailscale_ips.len(), 2);
        assert_eq!(status.dns_name.as_deref(), Some("homelab.tail12345.ts.net"));
        assert_eq!(status.tailnet_name.as_deref(), Some("tail12345.ts.net"));
        assert_eq!(status.https_enabled, Some(true));
        assert_eq!(status.funnel_capable, Some(true));
        assert_eq!(status.health, vec!["Some warning"]);
    }

    #[test]
    fn parses_stopped_tailscale_status_json() {
        let json = r#"{
            "BackendState": "NeedsLogin",
            "AuthURL": "https://login.tailscale.com/a/abc123",
            "CertDomains": [],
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
        assert_eq!(
            status.auth_url.as_deref(),
            Some("https://login.tailscale.com/a/abc123")
        );
        assert_eq!(status.https_enabled, Some(false));
        assert_eq!(status.funnel_capable, None);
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
                tcp: false,
            }),
            vec!["serve", "--https=443", "off"]
        );

        assert_eq!(
            build_tailscale_off_args(&ManagedEndpoint {
                port: 8443,
                path: "/api".into(),
                funnel: true,
                tcp: false,
            }),
            vec!["funnel", "--https=8443", "--set-path=/api", "off"]
        );

        assert_eq!(
            build_tailscale_off_args(&ManagedEndpoint {
                port: 5432,
                path: String::new(),
                funnel: false,
                tcp: true,
            }),
            vec!["serve", "--tcp=5432", "off"]
        );
    }

    #[test]
    fn builds_tailscale_tcp_args_and_detects_mixed_funnel_ports() {
        let mut tcp_route = ts_route("/", "host.docker.internal:5432", Some(5432), false);
        tcp_route.tailscale_protocol = TailscaleProtocol::Tcp;
        assert_eq!(
            build_tailscale_args(&tcp_route).unwrap(),
            vec!["serve", "--bg", "--yes", "--tcp=5432", "tcp://127.0.0.1:5432"]
        );

        let public_root = ts_route("/", "127.0.0.1:3000", Some(443), true);
        let private_admin = ts_route("/admin", "127.0.0.1:3001", Some(443), false);
        let private_other = ts_route("/", "127.0.0.1:3002", Some(8443), false);
        let mixed = find_mixed_funnel_ports(&[&public_root, &private_admin, &private_other]);
        assert!(mixed.contains(&443));
        assert!(!mixed.contains(&8443));
    }

    #[test]
    fn roundtrips_managed_endpoints_serialization() {
        let mut set = HashSet::new();
        set.insert(ManagedEndpoint {
            port: 443,
            path: String::new(),
            funnel: true,
            tcp: false,
        });
        set.insert(ManagedEndpoint {
            port: 8443,
            path: "/api".into(),
            funnel: false,
            tcp: false,
        });
        set.insert(ManagedEndpoint {
            port: 5432,
            path: String::new(),
            funnel: false,
            tcp: true,
        });

        let json = serialize_managed_endpoints(&set).expect("serialize endpoints");
        let parsed = deserialize_managed_endpoints(&json).expect("deserialize endpoints");
        assert_eq!(parsed, set);

        // Legacy entries without `tcp` deserialize cleanly.
        let legacy = r#"[{"port":443,"path":"","funnel":false}]"#;
        let legacy_parsed = deserialize_managed_endpoints(legacy).expect("legacy json");
        assert!(legacy_parsed.contains(&ManagedEndpoint {
            port: 443,
            path: String::new(),
            funnel: false,
            tcp: false,
        }));
    }

    #[test]
    fn validates_sidecar_hostname_and_builds_serve_args() {
        assert_eq!(validate_sidecar_hostname("My-App-1").unwrap(), "my-app-1");
        assert!(validate_sidecar_hostname("-bad").is_err());
        assert!(validate_sidecar_hostname("bad.domain").is_err());
        assert!(validate_sidecar_hostname("").is_err());

        assert_eq!(
            build_sidecar_serve_args(
                "host.docker.internal:3000",
                443,
                false,
                TailscaleProtocol::Https
            )
            .unwrap(),
            vec!["serve", "--bg", "--yes", "--https=443", "http://host.docker.internal:3000"]
        );
        assert_eq!(
            build_sidecar_serve_args("10.0.0.5:5432", 5432, false, TailscaleProtocol::Tcp)
                .unwrap(),
            vec!["serve", "--bg", "--yes", "--tcp=5432", "tcp://10.0.0.5:5432"]
        );
        assert!(
            build_sidecar_serve_args("host.docker.internal:3000", 3000, true, TailscaleProtocol::Https)
                .is_err()
        );
    }

    #[test]
    fn parses_serve_status_tcp_forward_vs_https_entry() {
        let json = r#"{
            "TCP": {
                "443": { "HTTPS": true },
                "5432": { "TCPForward": "127.0.0.1:5432" }
            },
            "Web": {}
        }"#;
        let obs = parse_serve_status_json(json).expect("valid json");
        assert!(obs.handlers.is_empty());
        assert!(obs.tcp_ports.contains(&5432));
        assert!(!obs.tcp_ports.contains(&443));
    }
}
