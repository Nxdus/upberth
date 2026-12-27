use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    time::Duration,
};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use upberth_protocol::{
    BuildStrategy, ComposePortOverride, HostContainerInfo, HostListeningPort,
    RouteExposureMode, ServerMessage,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    compose::default_project_name,
    host_containers::{
        build_ownership_index, fetch_raw_host_containers_with_timeout, host_ips_overlap,
        verify_node_in_workspace, NodeContainerCategory, OwnershipIndex,
    },
    models::{ApplicationRecord, AuthenticatedSession},
    phase3::require_infrastructure_editor,
    state::AppState,
    team_store::role_rank,
    templates::{catalog, TemplateKind},
};

type ApiErr = (StatusCode, Json<Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(json!({ "error": msg.into() })))
}

pub fn can_force_override(role: &str) -> bool {
    role_rank(role) >= role_rank("admin")
}

pub fn can_view_os_process(role: &str) -> bool {
    role_rank(role) >= role_rank("admin")
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PortSource {
    ManagedService,
    ComposeApp,
    RouteLan,
    RouteTailscale,
    TailscaleSidecar,
    CoreProxy,
    SingleContainerEphemeral,
    DockerContainer,
    OsProcess,
    OtherWorkspace,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PortEntryState {
    Listening,
    Running,
    Stopped,
    Reserved,
    Ephemeral,
    Core,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NodePortEntry {
    pub port: u16,
    pub protocol: String,
    pub host_ip: String,
    pub state: PortEntryState,
    pub source: PortSource,
    pub reserves_host_port: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<Uuid>,
    pub owner_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_service: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_href: Option<String>,
    #[serde(default)]
    pub is_conflict: bool,
    #[serde(default)]
    pub conflicting_with: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NodePortConflict {
    pub port: u16,
    pub protocol: String,
    pub host_ip: String,
    pub existing_source: PortSource,
    pub existing_state: PortEntryState,
    pub existing_owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_owner_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_owner_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_container_name: Option<String>,
    #[serde(default)]
    pub suggested_ports: Vec<u16>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodePortCandidate {
    pub port: u16,
    #[serde(default = "default_tcp")]
    pub protocol: String,
    #[serde(default = "default_wildcard_ip")]
    pub host_ip: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

fn default_tcp() -> String {
    "tcp".into()
}

fn default_wildcard_ip() -> String {
    "0.0.0.0".into()
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PortExclusion {
    #[serde(default)]
    pub application_id: Option<Uuid>,
    #[serde(default)]
    pub service_id: Option<Uuid>,
    #[serde(default)]
    pub route_id: Option<Uuid>,
    #[serde(default)]
    pub container_names: Vec<String>,
    #[serde(default)]
    pub compose_project: Option<String>,
    #[serde(default)]
    pub skip_tailscale_routes: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodePortsResponse {
    pub node_id: Uuid,
    pub online: bool,
    pub scan_fresh: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_warning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanned_at: Option<DateTime<Utc>>,
    pub can_override: bool,
    pub entries: Vec<NodePortEntry>,
    pub conflicts: Vec<NodePortConflict>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodePortCheckRequest {
    #[serde(default)]
    pub candidates: Vec<NodePortCandidate>,
    #[serde(default)]
    pub exclude: PortExclusion,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodePortCheckResponse {
    pub node_id: Uuid,
    pub online: bool,
    pub scan_fresh: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_warning: Option<String>,
    pub can_override: bool,
    pub ok: bool,
    pub conflicts: Vec<NodePortConflict>,
    pub suggestions: BTreeMap<u16, Vec<u16>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SuggestPortsQuery {
    pub port: u16,
    #[serde(default = "default_tcp")]
    pub protocol: String,
    #[serde(default = "default_wildcard_ip")]
    pub host_ip: String,
    #[serde(default = "default_suggest_count")]
    pub count: usize,
    pub exclude_application_id: Option<Uuid>,
    pub exclude_service_id: Option<Uuid>,
    pub exclude_route_id: Option<Uuid>,
}

fn default_suggest_count() -> usize {
    5
}

#[derive(Debug, Clone, Serialize)]
pub struct SuggestPortsResponse {
    pub node_id: Uuid,
    pub requested_port: u16,
    pub protocol: String,
    pub host_ip: String,
    pub available: bool,
    pub suggested_ports: Vec<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedComposePort {
    pub service: String,
    pub raw_spec: String,
    pub host_ip: Option<String>,
    pub host_port: Option<u16>,
    pub effective_host_port: Option<u16>,
    pub container_port: u16,
    pub protocol: String,
    pub is_range: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_end_host_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved_env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env_var_name: Option<String>,
    #[serde(default)]
    pub overridden: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParseComposePortsResponse {
    pub ports: Vec<ParsedComposePort>,
    pub overrides: Vec<ComposePortOverride>,
    pub conflicts: Vec<NodePortConflict>,
    pub online: bool,
    pub scan_fresh: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_warning: Option<String>,
    pub can_override: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parse_error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SaveComposePortsRequest {
    pub overrides: Vec<ComposePortOverride>,
    #[serde(default)]
    pub force_override: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CheckTemplatePortsRequest {
    pub node_id: Option<Uuid>,
    #[serde(default)]
    pub env_overrides: BTreeMap<String, String>,
    #[serde(default)]
    pub compose_port_overrides: Vec<ComposePortOverride>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ParseAppComposePortsRequest {
    #[serde(default)]
    pub compose_port_overrides: Option<Vec<ComposePortOverride>>,
}

pub fn normalize_host_ip(ip: Option<&str>) -> String {
    match ip.unwrap_or("").trim() {
        "" | "*" => "0.0.0.0".to_string(),
        other => other
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string(),
    }
}

pub fn normalize_proto(proto: &str) -> String {
    let lower = proto.trim().to_ascii_lowercase();
    if lower == "udp" {
        "udp".into()
    } else {
        "tcp".into()
    }
}

pub fn parse_saved_compose_overrides(raw: Option<&str>) -> Vec<ComposePortOverride> {
    raw.and_then(|s| serde_json::from_str::<Vec<ComposePortOverride>>(s).ok())
        .unwrap_or_default()
}

/// Resolve `${VAR}`, `${VAR:-default}`, `${VAR-default}`, and `$VAR` using provided env vars.
fn resolve_env_expr(input: &str, env_vars: &BTreeMap<String, String>) -> (String, Option<String>, Option<String>) {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut unresolved: Option<String> = None;
    let mut first_var: Option<String> = None;

    while let Some(c) = chars.next() {
        if c == '$' && chars.peek() == Some(&'{') {
            chars.next();
            let mut expr = String::new();
            let mut depth = 1usize;
            for ch in chars.by_ref() {
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                expr.push(ch);
            }
            let (var_name, default_val, empty_is_unset) = if let Some((k, v)) = expr.split_once(":-") {
                (k.trim(), Some(v), true)
            } else if let Some((k, v)) = expr.split_once('-') {
                (k.trim(), Some(v), false)
            } else {
                (expr.trim(), None, true)
            };
            if first_var.is_none() && !var_name.is_empty() {
                first_var = Some(var_name.to_string());
            }
            match env_vars.get(var_name) {
                Some(v) if !(empty_is_unset && v.is_empty()) => out.push_str(v),
                _ => {
                    if let Some(def) = default_val {
                        out.push_str(def);
                    } else {
                        unresolved = Some(var_name.to_string());
                        out.push_str(&format!("${{{expr}}}"));
                    }
                }
            }
        } else if c == '$' && chars.peek().is_some_and(|ch| ch.is_ascii_alphabetic() || *ch == '_') {
            let mut var_name = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    var_name.push(ch);
                    chars.next();
                } else {
                    break;
                }
            }
            if first_var.is_none() {
                first_var = Some(var_name.clone());
            }
            match env_vars.get(&var_name) {
                Some(v) => out.push_str(v),
                None => {
                    unresolved = Some(var_name.clone());
                    out.push('$');
                    out.push_str(&var_name);
                }
            }
        } else {
            out.push(c);
        }
    }
    (out, unresolved, first_var)
}

fn parse_port_or_range(s: &str) -> Option<(u16, Option<u16>, bool)> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((start, end)) = trimmed.split_once('-') {
        let a = start.trim().parse::<u16>().ok().filter(|p| *p > 0)?;
        let b = end.trim().parse::<u16>().ok().filter(|p| *p >= a)?;
        Some((a, Some(b), b > a))
    } else {
        let a = trimmed.parse::<u16>().ok().filter(|p| *p > 0)?;
        Some((a, None, false))
    }
}

fn split_short_port_spec(spec: &str) -> Option<(Option<String>, String, String, String)> {
    let (base, proto) = match spec.rsplit_once('/') {
        Some((b, p)) if p.eq_ignore_ascii_case("tcp") || p.eq_ignore_ascii_case("udp") => {
            (b.trim(), p.to_ascii_lowercase())
        }
        _ => (spec.trim(), "tcp".to_string()),
    };

    // Handle bracketed IPv6 like [::1]:8080:80
    if let Some(rest) = base.strip_prefix('[') {
        let (ip, after) = rest.split_once(']')?;
        let after = after.strip_prefix(':')?;
        let (host_port, container_port) = split_unbraced_colons(after)
            .into_iter()
            .collect::<Vec<_>>()
            .split_first()
            .and_then(|(first, rest)| {
                if rest.len() == 1 {
                    Some((*first, rest[0]))
                } else {
                    None
                }
            })?;
        return Some((
            Some(ip.to_string()),
            host_port.trim().to_string(),
            container_port.trim().to_string(),
            proto,
        ));
    }

    let parts = split_unbraced_colons(base);
    match parts.len() {
        1 => None, // container-only port, no fixed host binding
        2 => Some((None, parts[0].trim().into(), parts[1].trim().into(), proto)),
        3 => Some((
            Some(parts[0].trim().into()),
            parts[1].trim().into(),
            parts[2].trim().into(),
            proto,
        )),
        _ => None,
    }
}

/// Splits a string on `:` while ignoring colons inside `${...}` expressions (e.g. `${PORT:-8080}:80`).
fn split_unbraced_colons(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for (idx, ch) in input.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => {
                parts.push(&input[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&input[start..]);
    parts
}

pub fn parse_compose_published_ports(
    yaml: &str,
    env_vars: &BTreeMap<String, String>,
    overrides: &[ComposePortOverride],
) -> Result<Vec<ParsedComposePort>, String> {
    let mut doc: serde_yaml::Value =
        serde_yaml::from_str(yaml).map_err(|e| format!("Could not parse Compose YAML: {e}"))?;
    let _ = doc.apply_merge();
    let Some(services) = doc.get("services").and_then(|v| v.as_mapping()) else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for (svc_key, svc_val) in services {
        let Some(service_name) = svc_key.as_str() else {
            continue;
        };
        let Some(ports_seq) = svc_val.get("ports").and_then(|v| v.as_sequence()) else {
            continue;
        };
        for item in ports_seq {
            let (raw_spec, host_ip, host_part_raw, container_part_raw, proto) = if let Some(s) =
                item.as_str()
            {
                let Some((ip, hp, cp, proto)) = split_short_port_spec(s) else {
                    continue;
                };
                (s.to_string(), ip, hp, cp, proto)
            } else if let Some(map) = item.as_mapping() {
                let target = map
                    .get("target")
                    .and_then(|v| {
                        v.as_u64()
                            .map(|n| n.to_string())
                            .or_else(|| v.as_str().map(str::to_string))
                    })
                    .unwrap_or_default();
                let published = match map.get("published") {
                    Some(v) => v
                        .as_u64()
                        .map(|n| n.to_string())
                        .or_else(|| v.as_str().map(str::to_string))
                        .unwrap_or_default(),
                    None => continue, // no fixed published host port
                };
                if target.is_empty() || published.is_empty() {
                    continue;
                }
                let ip = map
                    .get("host_ip")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let proto = map
                    .get("protocol")
                    .and_then(|v| v.as_str())
                    .map(normalize_proto)
                    .unwrap_or_else(|| "tcp".into());
                let raw = match &ip {
                    Some(h) => format!("{h}:{published}:{target}/{proto}"),
                    None => format!("{published}:{target}/{proto}"),
                };
                (raw, ip, published, target, proto)
            } else {
                continue;
            };

            let (resolved_host, unresolved_env, env_var_name) =
                resolve_env_expr(&host_part_raw, env_vars);
            let (resolved_container, _, _) = resolve_env_expr(&container_part_raw, env_vars);
            let Some((container_port, _, _)) = parse_port_or_range(&resolved_container) else {
                continue;
            };
            let (host_port, range_end_host_port, is_range) =
                if let Some((a, end, is_r)) = parse_port_or_range(&resolved_host) {
                    (Some(a), end, is_r)
                } else {
                    (None, None, false)
                };

            let matching_override = overrides.iter().find(|ov| {
                ov.service == service_name
                    && ov.container_port == container_port
                    && normalize_proto(&ov.protocol) == proto
                    && (ov.host_ip.as_deref().map(|s| normalize_host_ip(Some(s)))
                        == host_ip.as_deref().map(|s| normalize_host_ip(Some(s)))
                        || ov.host_ip.is_none())
            });

            out.push(ParsedComposePort {
                service: service_name.to_string(),
                raw_spec,
                host_ip: host_ip.map(|ip| normalize_host_ip(Some(&ip))),
                host_port,
                effective_host_port: matching_override.map(|o| o.host_port).or(host_port),
                container_port,
                protocol: proto,
                is_range,
                range_end_host_port,
                unresolved_env,
                env_var_name,
                overridden: matching_override.is_some(),
            });
        }
    }

    out.sort_by(|a, b| {
        (
            a.service.as_str(),
            a.effective_host_port.unwrap_or(0),
            a.container_port,
            a.protocol.as_str(),
        )
            .cmp(&(
                b.service.as_str(),
                b.effective_host_port.unwrap_or(0),
                b.container_port,
                b.protocol.as_str(),
            ))
    });
    Ok(out)
}

fn format_port_mapping(host_ip: Option<&str>, host_port: u16, container_port: u16, proto: &str) -> String {
    let proto_suffix = if proto == "udp" { "/udp" } else { "" };
    match host_ip.filter(|ip| !ip.is_empty() && *ip != "0.0.0.0") {
        Some(ip) if ip.contains(':') => format!("[{ip}]:{host_port}:{container_port}{proto_suffix}"),
        Some(ip) => format!("{ip}:{host_port}:{container_port}{proto_suffix}"),
        None => format!("{host_port}:{container_port}{proto_suffix}"),
    }
}

/// Rewrites published host ports directly inside an inline Compose YAML document.
/// Works on all Docker Compose versions (no `!override` tag dependency).
pub fn apply_compose_port_overrides_to_yaml(
    yaml: &str,
    env_vars: &BTreeMap<String, String>,
    overrides: &[ComposePortOverride],
) -> Result<String, String> {
    if overrides.is_empty() {
        return Ok(yaml.to_string());
    }
    let mut doc: serde_yaml::Value =
        serde_yaml::from_str(yaml).map_err(|e| format!("Could not parse Compose YAML: {e}"))?;
    let Some(services) = doc.get_mut("services").and_then(|v| v.as_mapping_mut()) else {
        return Ok(yaml.to_string());
    };

    for (svc_key, svc_val) in services.iter_mut() {
        let Some(service_name) = svc_key.as_str() else {
            continue;
        };
        let Some(ports_seq) = svc_val.get_mut("ports").and_then(|v| v.as_sequence_mut()) else {
            continue;
        };
        for item in ports_seq.iter_mut() {
            let (host_ip, container_part_raw, proto) = if let Some(s) = item.as_str() {
                let Some((ip, _hp, cp, proto)) = split_short_port_spec(s) else {
                    continue;
                };
                (ip, cp, proto)
            } else if let Some(map) = item.as_mapping() {
                let target = map
                    .get("target")
                    .and_then(|v| {
                        v.as_u64()
                            .map(|n| n.to_string())
                            .or_else(|| v.as_str().map(str::to_string))
                    })
                    .unwrap_or_default();
                if target.is_empty() || !map.contains_key("published") {
                    continue;
                }
                let ip = map
                    .get("host_ip")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let proto = map
                    .get("protocol")
                    .and_then(|v| v.as_str())
                    .map(normalize_proto)
                    .unwrap_or_else(|| "tcp".into());
                (ip, target, proto)
            } else {
                continue;
            };
            let (resolved_container, _, _) = resolve_env_expr(&container_part_raw, env_vars);
            let Some((container_port, _, is_range)) = parse_port_or_range(&resolved_container) else {
                continue;
            };
            if is_range {
                continue;
            }
            if let Some(ov) = overrides.iter().find(|o| {
                o.service == service_name
                    && o.container_port == container_port
                    && normalize_proto(&o.protocol) == proto
                    && (o.host_ip.as_deref().map(|s| normalize_host_ip(Some(s)))
                        == host_ip.as_deref().map(|s| normalize_host_ip(Some(s)))
                        || o.host_ip.is_none())
            }) {
                let effective_ip = ov.host_ip.as_deref().or(host_ip.as_deref());
                *item = serde_yaml::Value::String(format_port_mapping(
                    effective_ip,
                    ov.host_port,
                    container_port,
                    &proto,
                ));
            }
        }
    }

    serde_yaml::to_string(&doc).map_err(|e| format!("Failed to serialize Compose YAML: {e}"))
}

/// Builds a `docker-compose.upberth-override.yml` using `!override` for Git-repo Compose apps
/// without mutating the repository files.
pub fn build_compose_override_yaml(
    base_yaml: &str,
    env_vars: &BTreeMap<String, String>,
    overrides: &[ComposePortOverride],
) -> Result<Option<String>, String> {
    if overrides.is_empty() {
        return Ok(None);
    }
    let parsed = parse_compose_published_ports(base_yaml, env_vars, overrides)?;
    let mut by_service: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut overridden_services: BTreeSet<String> = BTreeSet::new();

    for p in &parsed {
        if p.overridden {
            overridden_services.insert(p.service.clone());
        }
    }
    if overridden_services.is_empty() {
        return Ok(None);
    }

    for p in &parsed {
        if !overridden_services.contains(&p.service) {
            continue;
        }
        let formatted = if let Some(hp) = p.effective_host_port {
            if p.is_range {
                p.raw_spec.clone()
            } else {
                format_port_mapping(p.host_ip.as_deref(), hp, p.container_port, &p.protocol)
            }
        } else {
            p.raw_spec.clone()
        };
        by_service.entry(p.service.clone()).or_default().push(formatted);
    }

    let mut out = String::from("services:\n");
    for (svc, ports) in by_service {
        out.push_str(&format!("  {svc}:\n    ports: !override\n"));
        for p in ports {
            out.push_str(&format!("      - \"{}\"\n", p.replace('"', "\\\"")));
        }
    }
    Ok(Some(out))
}

pub async fn fetch_raw_host_listening_ports(
    state: &AppState,
    node_id: Uuid,
) -> Result<Vec<HostListeningPort>, String> {
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_host_listening_ports(request_id).await;
    state
        .send_to_node(node_id, ServerMessage::ListHostListeningPorts { request_id })
        .await?;

    match tokio::time::timeout(Duration::from_secs(5), rx).await {
        Ok(Ok(resp)) if resp.success => Ok(resp.ports),
        Ok(Ok(resp)) => Err(resp
            .error
            .unwrap_or_else(|| "Agent failed to scan listening ports".into())),
        Ok(Err(_)) => Err("Agent channel closed".into()),
        Err(_) => Err("Timed out waiting for listening port scan from node".into()),
    }
}

pub struct RegistryBuildResult {
    pub response: NodePortsResponse,
}

fn entry_matches_exclusion(entry: &NodePortEntry, exclude: &PortExclusion) -> bool {
    if exclude.skip_tailscale_routes
        && matches!(
            entry.source,
            PortSource::RouteTailscale | PortSource::CoreProxy
        )
    {
        return true;
    }
    if let Some(app_id) = exclude.application_id {
        if entry.owner_type.as_deref() == Some("application") && entry.owner_id == Some(app_id) {
            return true;
        }
    }
    if let Some(svc_id) = exclude.service_id {
        if entry.owner_type.as_deref() == Some("service") && entry.owner_id == Some(svc_id) {
            return true;
        }
    }
    if let Some(route_id) = exclude.route_id {
        if entry.owner_type.as_deref() == Some("route") && entry.owner_id == Some(route_id) {
            return true;
        }
    }
    if let Some(ref proj) = exclude.compose_project {
        if entry.compose_project.as_deref() == Some(proj.as_str()) {
            return true;
        }
    }
    if !exclude.container_names.is_empty() {
        if let Some(ref cname) = entry.container_name {
            if exclude.container_names.iter().any(|n| n == cname) {
                return true;
            }
        }
    }
    false
}

fn ports_conflict(a_port: u16, a_proto: &str, a_ip: &str, b_port: u16, b_proto: &str, b_ip: &str) -> bool {
    a_port == b_port
        && normalize_proto(a_proto) == normalize_proto(b_proto)
        && host_ips_overlap(Some(a_ip), Some(b_ip))
}

fn source_label(src: PortSource) -> &'static str {
    match src {
        PortSource::ManagedService => "Managed Service",
        PortSource::ComposeApp => "Compose App",
        PortSource::RouteLan => "LAN Port Route",
        PortSource::RouteTailscale => "Tailscale Route",
        PortSource::TailscaleSidecar => "Tailscale Sidecar",
        PortSource::CoreProxy => "Upberth Core",
        PortSource::SingleContainerEphemeral => "App (ephemeral)",
        PortSource::DockerContainer => "Docker Container",
        PortSource::OsProcess => "Host Process",
        PortSource::OtherWorkspace => "Another Workspace",
    }
}

pub fn suggest_free_ports(
    entries: &[NodePortEntry],
    requested_port: u16,
    protocol: &str,
    host_ip: &str,
    count: usize,
    extra_reserved: &HashSet<u16>,
) -> Vec<u16> {
    let proto = normalize_proto(protocol);
    let ip = normalize_host_ip(Some(host_ip));
    let start = requested_port.max(1024);
    let mut suggestions = Vec::new();
    let max_tries = 1000u32;

    for offset in 1..=max_tries {
        let candidate_u32 = u32::from(start) + offset;
        let candidate = if candidate_u32 <= 65535 {
            candidate_u32 as u16
        } else {
            break;
        };
        if extra_reserved.contains(&candidate) {
            continue;
        }
        let occupied = entries.iter().any(|e| {
            e.reserves_host_port && ports_conflict(candidate, &proto, &ip, e.port, &e.protocol, &e.host_ip)
        });
        if !occupied {
            suggestions.push(candidate);
            if suggestions.len() >= count.clamp(1, 10) {
                break;
            }
        }
    }
    if suggestions.len() < count.clamp(1, 10) && start > 1025 {
        for candidate in (1024..start).rev() {
            if extra_reserved.contains(&candidate) {
                continue;
            }
            let occupied = entries.iter().any(|e| {
                e.reserves_host_port
                    && ports_conflict(candidate, &proto, &ip, e.port, &e.protocol, &e.host_ip)
            });
            if !occupied {
                suggestions.push(candidate);
                if suggestions.len() >= count.clamp(1, 10) {
                    break;
                }
            }
        }
    }
    suggestions
}

pub fn check_candidates_against_registry(
    entries: &[NodePortEntry],
    candidates: &[NodePortCandidate],
    exclude: &PortExclusion,
) -> (Vec<NodePortConflict>, BTreeMap<u16, Vec<u16>>) {
    let mut conflicts = Vec::new();
    let mut suggestions = BTreeMap::new();
    let mut batch_reserved: HashSet<u16> = candidates.iter().map(|c| c.port).collect();

    // Check against existing registry entries (excluding self)
    for cand in candidates {
        let proto = normalize_proto(&cand.protocol);
        let ip = normalize_host_ip(Some(&cand.host_ip));
        if let Some(existing) = entries.iter().find(|e| {
            e.reserves_host_port
                && !entry_matches_exclusion(e, exclude)
                && ports_conflict(cand.port, &proto, &ip, e.port, &e.protocol, &e.host_ip)
        }) {
            let suggested = suggest_free_ports(entries, cand.port, &proto, &ip, 5, &batch_reserved);
            for p in &suggested {
                batch_reserved.insert(*p);
            }
            let label = cand
                .label
                .as_deref()
                .map(|l| format!("{l}: "))
                .unwrap_or_default();
            let message = format!(
                "{label}Port {}/{} ({ip}) is already used by {} ({})",
                cand.port,
                proto,
                existing.owner_name,
                source_label(existing.source)
            );
            suggestions.insert(cand.port, suggested.clone());
            conflicts.push(NodePortConflict {
                port: cand.port,
                protocol: proto,
                host_ip: ip,
                existing_source: existing.source,
                existing_state: existing.state,
                existing_owner: existing.owner_name.clone(),
                existing_owner_type: existing.owner_type.clone(),
                existing_owner_id: existing.owner_id,
                existing_container_name: existing.container_name.clone(),
                suggested_ports: suggested,
                message,
            });
        }
    }

    // Also check intra-batch duplicates (e.g., two services inside the same Compose override claiming the same host port)
    for i in 0..candidates.len() {
        for j in (i + 1)..candidates.len() {
            let a = &candidates[i];
            let b = &candidates[j];
            if ports_conflict(a.port, &a.protocol, &a.host_ip, b.port, &b.protocol, &b.host_ip) {
                let proto = normalize_proto(&b.protocol);
                let ip = normalize_host_ip(Some(&b.host_ip));
                let suggested = suggest_free_ports(entries, b.port, &proto, &ip, 5, &batch_reserved);
                let owner = a.label.clone().unwrap_or_else(|| "another binding".into());
                suggestions.entry(b.port).or_insert_with(|| suggested.clone());
                conflicts.push(NodePortConflict {
                    port: b.port,
                    protocol: proto.clone(),
                    host_ip: ip.clone(),
                    existing_source: PortSource::ComposeApp,
                    existing_state: PortEntryState::Reserved,
                    existing_owner: owner.clone(),
                    existing_owner_type: None,
                    existing_owner_id: None,
                    existing_container_name: None,
                    suggested_ports: suggested,
                    message: format!(
                        "Port {}/{} ({ip}) conflicts with {owner} in the same configuration",
                        b.port, proto
                    ),
                });
            }
        }
    }

    (conflicts, suggestions)
}

pub async fn build_node_port_registry(
    state: &AppState,
    workspace_id: Uuid,
    node_id: Uuid,
    viewer_role: &str,
) -> Result<RegistryBuildResult, String> {
    let show_os_proc = can_view_os_process(viewer_role);
    let can_override = can_force_override(viewer_role);

    let is_online = state
        .nodes
        .read()
        .await
        .get(&node_id)
        .is_some_and(|n| n.status == crate::state::NodeStatus::Online);
    let node_ts_ip = state
        .nodes
        .read()
        .await
        .get(&node_id)
        .and_then(|n| n.metrics.as_ref())
        .and_then(|m| m.tailscale.as_ref())
        .and_then(|ts| ts.tailscale_ip.clone());

    // Fetch live container & OS port scans in parallel when online.
    let mut scan_fresh = false;
    let mut scan_warning: Option<String> = None;
    let mut scanned_at: Option<DateTime<Utc>> = None;
    let (raw_containers, raw_listening): (Vec<HostContainerInfo>, Vec<HostListeningPort>) =
        if is_online {
            let (c_res, p_res) = tokio::join!(
                fetch_raw_host_containers_with_timeout(state, node_id, Duration::from_secs(5)),
                fetch_raw_host_listening_ports(state, node_id),
            );
            let containers_opt = c_res.ok();
            let listening_opt = p_res.ok();
            if containers_opt.is_some() || listening_opt.is_some() {
                state
                    .update_node_port_scan_cache(
                        node_id,
                        containers_opt.clone(),
                        listening_opt.clone(),
                    )
                    .await;
                scanned_at = Some(Utc::now());
            }
            match (containers_opt, listening_opt) {
                (Some(c), Some(p)) => {
                    scan_fresh = true;
                    (c, p)
                }
                (c_opt, p_opt) => {
                    let cached = state.get_node_port_scan_cache(node_id).await;
                    scan_warning = Some(
                        "Live port scan was partially unavailable; showing cached/DB records where missing."
                            .into(),
                    );
                    (
                        c_opt.unwrap_or_else(|| cached.as_ref().map(|x| x.containers.clone()).unwrap_or_default()),
                        p_opt.unwrap_or_else(|| cached.as_ref().map(|x| x.listening_ports.clone()).unwrap_or_default()),
                    )
                }
            }
        } else {
            let cached = state.get_node_port_scan_cache(node_id).await;
            if let Some(c) = cached {
                scanned_at = c.scanned_at;
                scan_warning = Some(
                    "Node offline — checked DB records and last cached scan only; OS/container ports will be re-verified on deploy/start."
                        .into(),
                );
                (c.containers, c.listening_ports)
            } else {
                scan_warning = Some(
                    "Node offline — checked DB records only; OS/external container ports will be re-verified on deploy/start."
                        .into(),
                );
                (Vec::new(), Vec::new())
            }
        };

    let ownership = build_ownership_index(state, workspace_id, node_id).await?;
    let mut entries: Vec<NodePortEntry> = Vec::new();
    let mut known_container_names: HashSet<String> = HashSet::new();
    let mut known_compose_keys: HashSet<(String, String)> = HashSet::new();

    // 1. Gather Upberth DB records across ALL workspaces on this node
    let mut ws_ids = state.repo.list_node_workspace_ids(node_id).await?;
    if !ws_ids.contains(&workspace_id) {
        ws_ids.push(workspace_id);
    }

    for ws_id in ws_ids {
        let is_current = ws_id == workspace_id;
        let services = state.ops.list_services(ws_id).await?;
        for svc in services {
            if svc.node_id != Some(node_id) {
                continue;
            }
            known_container_names.insert(svc.container_name.clone());
            let matched = raw_containers.iter().find(|c| c.name == svc.container_name);
            let entry_state = match matched.map(|c| c.state.as_str()) {
                Some("running") => PortEntryState::Running,
                Some(_) => PortEntryState::Stopped,
                None => PortEntryState::Reserved,
            };
            entries.push(NodePortEntry {
                port: svc.host_port,
                protocol: "tcp".into(),
                host_ip: "127.0.0.1".into(),
                state: entry_state,
                source: if is_current {
                    PortSource::ManagedService
                } else {
                    PortSource::OtherWorkspace
                },
                reserves_host_port: true,
                owner_type: if is_current { Some("service".into()) } else { None },
                owner_id: if is_current { Some(svc.id) } else { None },
                owner_name: if is_current {
                    svc.name.clone()
                } else {
                    "another workspace".into()
                },
                container_name: if is_current {
                    Some(svc.container_name.clone())
                } else {
                    None
                },
                compose_project: None,
                compose_service: None,
                container_port: Some(svc.kind.default_port()),
                pid: None,
                process_name: None,
                link_href: if is_current {
                    Some(format!("/services/{}", svc.id))
                } else {
                    None
                },
                is_conflict: false,
                conflicting_with: Vec::new(),
            });
        }

        let apps = state.repo.list_applications(ws_id).await?;
        let sidecars = state.sidecars.list_for_workspace(ws_id).await?;
        for app in apps {
            if app.node_id != Some(node_id) {
                continue;
            }
            // Routes belonging to this app on this node
            let app_routes = state.repo.list_routes(ws_id, app.id).await?;
            for route in app_routes {
                match route.exposure_mode {
                    RouteExposureMode::LocalPort => {
                        if let Some(lp) = route.listen_port {
                            entries.push(NodePortEntry {
                                port: lp,
                                protocol: "tcp".into(),
                                host_ip: "0.0.0.0".into(),
                                state: PortEntryState::Listening,
                                source: if is_current {
                                    PortSource::RouteLan
                                } else {
                                    PortSource::OtherWorkspace
                                },
                                reserves_host_port: true,
                                owner_type: if is_current { Some("route".into()) } else { None },
                                owner_id: if is_current { Some(route.id) } else { None },
                                owner_name: if is_current {
                                    format!("{} (LAN:{lp})", app.name)
                                } else {
                                    "another workspace".into()
                                },
                                container_name: None,
                                compose_project: None,
                                compose_service: route.compose_service.clone(),
                                container_port: Some(route.target_port),
                                pid: None,
                                process_name: None,
                                link_href: if is_current {
                                    Some(format!("/applications/{}/{}", app.project_id, app.id))
                                } else {
                                    None
                                },
                                is_conflict: false,
                                conflicting_with: Vec::new(),
                            });
                        }
                    }
                    RouteExposureMode::Tailscale => {
                        if let Some(lp) = route.listen_port {
                            let bind_ip = node_ts_ip.clone().unwrap_or_else(|| "tailscale".into());
                            entries.push(NodePortEntry {
                                port: lp,
                                protocol: "tcp".into(),
                                host_ip: bind_ip,
                                state: PortEntryState::Listening,
                                source: if is_current {
                                    PortSource::RouteTailscale
                                } else {
                                    PortSource::OtherWorkspace
                                },
                                reserves_host_port: true,
                                owner_type: if is_current { Some("route".into()) } else { None },
                                owner_id: if is_current { Some(route.id) } else { None },
                                owner_name: if is_current {
                                    format!("{} (Tailscale:{lp})", app.name)
                                } else {
                                    "another workspace".into()
                                },
                                container_name: None,
                                compose_project: None,
                                compose_service: route.compose_service.clone(),
                                container_port: Some(route.target_port),
                                pid: None,
                                process_name: None,
                                link_href: if is_current {
                                    Some(format!("/applications/{}/{}", app.project_id, app.id))
                                } else {
                                    None
                                },
                                is_conflict: false,
                                conflicting_with: Vec::new(),
                            });
                        }
                    }
                    _ => {}
                }
            }

            if is_current {
                if let Some(sc) = sidecars.iter().find(|s| s.application_id == app.id) {
                    entries.push(NodePortEntry {
                        port: sc.listen_port,
                        protocol: "tcp".into(),
                        host_ip: "tailscale-sidecar".into(),
                        state: PortEntryState::Ephemeral,
                        source: PortSource::TailscaleSidecar,
                        reserves_host_port: false,
                        owner_type: Some("application".into()),
                        owner_id: Some(app.id),
                        owner_name: format!("{} (sidecar: {})", app.name, sc.hostname),
                        container_name: None,
                        compose_project: None,
                        compose_service: sc.compose_service.clone(),
                        container_port: Some(sc.target_port),
                        pid: None,
                        process_name: None,
                        link_href: Some(format!("/applications/{}/{}", app.project_id, app.id)),
                        is_conflict: false,
                        conflicting_with: Vec::new(),
                    });
                }
            }

            if app.build_strategy == BuildStrategy::Compose {
                let proj_name = default_project_name(&app, None);
                let overrides =
                    parse_saved_compose_overrides(app.compose_port_overrides_json.as_deref());
                let parsed_ports = if let Some(inline) = app.inline_compose_yaml.as_deref() {
                    let env_map = load_app_env_map(state, ws_id, app.id).await;
                    parse_compose_published_ports(inline, &env_map, &overrides).unwrap_or_default()
                } else {
                    Vec::new()
                };

                // Record parsed inline Compose ports (deduped against live container bindings)
                let mut covered_services: HashSet<String> = HashSet::new();
                for p in parsed_ports {
                    let Some(hp) = p.effective_host_port else {
                        continue;
                    };
                    covered_services.insert(p.service.clone());
                    known_compose_keys.insert((proj_name.clone(), p.service.clone()));
                    let matched = raw_containers.iter().find(|c| {
                        c.compose_project.as_deref() == Some(proj_name.as_str())
                            && c.compose_service.as_deref() == Some(p.service.as_str())
                    });
                    let entry_state = match matched.map(|c| c.state.as_str()) {
                        Some("running") => PortEntryState::Running,
                        Some(_) => PortEntryState::Stopped,
                        None => PortEntryState::Reserved,
                    };
                    entries.push(NodePortEntry {
                        port: hp,
                        protocol: p.protocol,
                        host_ip: p.host_ip.unwrap_or_else(|| "0.0.0.0".into()),
                        state: entry_state,
                        source: if is_current {
                            PortSource::ComposeApp
                        } else {
                            PortSource::OtherWorkspace
                        },
                        reserves_host_port: true,
                        owner_type: if is_current {
                            Some("application".into())
                        } else {
                            None
                        },
                        owner_id: if is_current { Some(app.id) } else { None },
                        owner_name: if is_current {
                            format!("{} / {}", app.name, p.service)
                        } else {
                            "another workspace".into()
                        },
                        container_name: if is_current {
                            matched.map(|c| c.name.clone())
                        } else {
                            None
                        },
                        compose_project: if is_current {
                            Some(proj_name.clone())
                        } else {
                            None
                        },
                        compose_service: if is_current {
                            Some(p.service.clone())
                        } else {
                            None
                        },
                        container_port: Some(p.container_port),
                        pid: None,
                        process_name: None,
                        link_href: if is_current {
                            Some(format!("/applications/{}/{}", app.project_id, app.id))
                        } else {
                            None
                        },
                        is_conflict: false,
                        conflicting_with: Vec::new(),
                    });
                }

                // Also track saved overrides for Git-repo Compose apps (when YAML isn't inline)
                for ov in overrides {
                    if covered_services.contains(&ov.service) {
                        continue;
                    }
                    known_compose_keys.insert((proj_name.clone(), ov.service.clone()));
                    let matched = raw_containers.iter().find(|c| {
                        c.compose_project.as_deref() == Some(proj_name.as_str())
                            && c.compose_service.as_deref() == Some(ov.service.as_str())
                    });
                    let entry_state = match matched.map(|c| c.state.as_str()) {
                        Some("running") => PortEntryState::Running,
                        Some(_) => PortEntryState::Stopped,
                        None => PortEntryState::Reserved,
                    };
                    entries.push(NodePortEntry {
                        port: ov.host_port,
                        protocol: normalize_proto(&ov.protocol),
                        host_ip: normalize_host_ip(ov.host_ip.as_deref()),
                        state: entry_state,
                        source: if is_current {
                            PortSource::ComposeApp
                        } else {
                            PortSource::OtherWorkspace
                        },
                        reserves_host_port: true,
                        owner_type: if is_current {
                            Some("application".into())
                        } else {
                            None
                        },
                        owner_id: if is_current { Some(app.id) } else { None },
                        owner_name: if is_current {
                            format!("{} / {}", app.name, ov.service)
                        } else {
                            "another workspace".into()
                        },
                        container_name: if is_current {
                            matched.map(|c| c.name.clone())
                        } else {
                            None
                        },
                        compose_project: if is_current {
                            Some(proj_name.clone())
                        } else {
                            None
                        },
                        compose_service: if is_current {
                            Some(ov.service.clone())
                        } else {
                            None
                        },
                        container_port: Some(ov.container_port),
                        pid: None,
                        process_name: None,
                        link_href: if is_current {
                            Some(format!("/applications/{}/{}", app.project_id, app.id))
                        } else {
                            None
                        },
                        is_conflict: false,
                        conflicting_with: Vec::new(),
                    });
                }
            } else if is_current && app.active_deployment_id.is_some() {
                // Single-container apps use ephemeral 127.0.0.1:0 — informational only.
                entries.push(NodePortEntry {
                    port: app.container_port,
                    protocol: "tcp".into(),
                    host_ip: "ephemeral".into(),
                    state: PortEntryState::Ephemeral,
                    source: PortSource::SingleContainerEphemeral,
                    reserves_host_port: false,
                    owner_type: Some("application".into()),
                    owner_id: Some(app.id),
                    owner_name: app.name.clone(),
                    container_name: None,
                    compose_project: None,
                    compose_service: None,
                    container_port: Some(app.container_port),
                    pid: None,
                    process_name: None,
                    link_href: Some(format!("/applications/{}/{}", app.project_id, app.id)),
                    is_conflict: false,
                    conflicting_with: Vec::new(),
                });
            }
        }
    }

    // 2. Gather Docker container port bindings (running AND stopped via HostConfig.PortBindings)
    let mut docker_bound_ports: Vec<(u16, String, String)> = Vec::new();
    let mut seen_docker_rows: HashSet<(String, u16, String, String)> = HashSet::new();
    for c in &raw_containers {
        if known_container_names.contains(&c.name) {
            continue;
        }
        if let (Some(proj), Some(svc)) = (c.compose_project.as_deref(), c.compose_service.as_deref()) {
            if known_compose_keys.contains(&(proj.to_string(), svc.to_string())) {
                for p in &c.ports {
                    if let Some(hp) = p.host_port {
                        docker_bound_ports.push((
                            hp,
                            normalize_proto(&p.protocol),
                            normalize_host_ip(p.host_ip.as_deref()),
                        ));
                    }
                }
                continue;
            }
        }

        let (cat, owner_ref) = classify_container_owner(c, &ownership);
        let is_other_ws = cat == NodeContainerCategory::OtherWorkspace;
        let is_core = c.is_core_protected || cat == NodeContainerCategory::UpberthCore;

        for p in &c.ports {
            let Some(hp) = p.host_port else {
                continue;
            };
            let proto = normalize_proto(&p.protocol);
            let hip = normalize_host_ip(p.host_ip.as_deref());
            // Deduplicate identical bindings merged from HostConfig.PortBindings ("" -> 0.0.0.0) and NetworkSettings.Ports.
            if !seen_docker_rows.insert((c.name.clone(), hp, proto.clone(), hip.clone())) {
                continue;
            }
            if c.state == "running" {
                docker_bound_ports.push((hp, proto.clone(), hip.clone()));
            }
            let state_enum = if is_core {
                PortEntryState::Core
            } else if c.state == "running" {
                PortEntryState::Running
            } else {
                PortEntryState::Stopped
            };
            let src = if is_core {
                PortSource::CoreProxy
            } else if is_other_ws {
                PortSource::OtherWorkspace
            } else {
                PortSource::DockerContainer
            };
            let owner_name = if is_other_ws {
                "another workspace".to_string()
            } else if let Some(own) = owner_ref {
                if let Some(svc) = c.compose_service.as_deref() {
                    format!("{} / {}", own.owner_name, svc)
                } else {
                    own.owner_name.clone()
                }
            } else {
                c.name.clone()
            };
            let link_href = if is_other_ws {
                None
            } else if let Some(own) = owner_ref {
                match own.owner_type.as_str() {
                    "service" => Some(format!("/services/{}", own.owner_id)),
                    _ => Some(format!("/nodes/{node_id}/containers")),
                }
            } else {
                Some(format!("/nodes/{node_id}/containers"))
            };

            entries.push(NodePortEntry {
                port: hp,
                protocol: proto,
                host_ip: hip,
                state: state_enum,
                source: src,
                reserves_host_port: true,
                owner_type: if is_other_ws {
                    None
                } else {
                    owner_ref.as_ref().map(|o| o.owner_type.clone()).or_else(|| Some("container".into()))
                },
                owner_id: if is_other_ws {
                    None
                } else {
                    owner_ref.as_ref().map(|o| o.owner_id)
                },
                owner_name,
                container_name: if is_other_ws { None } else { Some(c.name.clone()) },
                compose_project: if is_other_ws { None } else { c.compose_project.clone() },
                compose_service: if is_other_ws { None } else { c.compose_service.clone() },
                container_port: Some(p.container_port),
                pid: None,
                process_name: None,
                link_href,
                is_conflict: false,
                conflicting_with: Vec::new(),
            });
        }
    }

    // Track already-known running DB service/compose ports so OS docker-proxy sockets aren't duplicated
    for e in &entries {
        if e.reserves_host_port && matches!(e.state, PortEntryState::Running | PortEntryState::Core | PortEntryState::Listening) {
            docker_bound_ports.push((e.port, e.protocol.clone(), e.host_ip.clone()));
        }
    }

    // 3. Ensure core Upberth Caddy proxy ports are represented even if container list is unavailable
    for core_port in [(80u16, "0.0.0.0"), (443, "0.0.0.0"), (2019, "127.0.0.1")] {
        let already = entries.iter().any(|e| {
            e.source == PortSource::CoreProxy
                && e.port == core_port.0
                && e.protocol == "tcp"
                && host_ips_overlap(Some(&e.host_ip), Some(core_port.1))
        });
        if !already {
            entries.push(NodePortEntry {
                port: core_port.0,
                protocol: "tcp".into(),
                host_ip: core_port.1.into(),
                state: PortEntryState::Core,
                source: PortSource::CoreProxy,
                reserves_host_port: true,
                owner_type: Some("core".into()),
                owner_id: None,
                owner_name: "upberth-proxy (Caddy)".into(),
                container_name: Some("upberth-proxy".into()),
                compose_project: None,
                compose_service: None,
                container_port: Some(core_port.0),
                pid: None,
                process_name: None,
                link_href: Some(format!("/nodes/{node_id}/proxy")),
                is_conflict: false,
                conflicting_with: Vec::new(),
            });
        }
    }

    // 4. Add OS listening ports (skipping sockets already owned by a Docker container / docker-proxy)
    for lp in raw_listening {
        let proto = normalize_proto(&lp.protocol);
        let hip = normalize_host_ip(Some(&lp.local_ip));
        let is_docker_proxy = lp
            .process_name
            .as_deref()
            .is_some_and(|n| n.eq_ignore_ascii_case("docker-proxy") || n.eq_ignore_ascii_case("dockerd"));
        let already_docker = docker_bound_ports
            .iter()
            .any(|(dp, dproto, dip)| ports_conflict(lp.port, &proto, &hip, *dp, dproto, dip));
        if already_docker || (is_docker_proxy && already_docker) {
            continue;
        }
        let proc_display = if show_os_proc {
            lp.process_name.clone().or_else(|| Some("Host process".into()))
        } else {
            Some("Host process".into())
        };
        entries.push(NodePortEntry {
            port: lp.port,
            protocol: proto,
            host_ip: hip,
            state: PortEntryState::Listening,
            source: PortSource::OsProcess,
            reserves_host_port: true,
            owner_type: Some("os_process".into()),
            owner_id: None,
            owner_name: proc_display.clone().unwrap_or_else(|| "Host process".into()),
            container_name: None,
            compose_project: None,
            compose_service: None,
            container_port: None,
            pid: if show_os_proc { lp.pid } else { None },
            process_name: proc_display,
            link_href: None,
            is_conflict: false,
            conflicting_with: Vec::new(),
        });
    }

    // 5. Mark active & reserved conflicts across entries
    let mut conflicts = Vec::new();
    let mut seen_conflict_pairs: HashSet<(usize, usize)> = HashSet::new();
    let n = entries.len();
    for i in 0..n {
        if !entries[i].reserves_host_port {
            continue;
        }
        for j in (i + 1)..n {
            if !entries[j].reserves_host_port {
                continue;
            }
            if !ports_conflict(
                entries[i].port,
                &entries[i].protocol,
                &entries[i].host_ip,
                entries[j].port,
                &entries[j].protocol,
                &entries[j].host_ip,
            ) {
                continue;
            }
            // Don't flag same container or same core proxy against itself
            if entries[i].container_name.is_some()
                && entries[i].container_name == entries[j].container_name
            {
                continue;
            }
            if entries[i].source == PortSource::CoreProxy && entries[j].source == PortSource::CoreProxy {
                continue;
            }
            // Tailscale Serve/Funnel multiplexes paths inside tailscaled and coexists with Caddy :80/:443.
            if (entries[i].source == PortSource::RouteTailscale
                && matches!(entries[j].source, PortSource::CoreProxy | PortSource::RouteTailscale))
                || (entries[j].source == PortSource::RouteTailscale
                    && entries[i].source == PortSource::CoreProxy)
            {
                continue;
            }
            if entries[i].source == PortSource::CoreProxy
                && entries[j].source == PortSource::OsProcess
                && entries[j].process_name.as_deref().is_some_and(|p| {
                    p.to_ascii_lowercase().contains("docker") || p.to_ascii_lowercase().contains("caddy")
                })
            {
                continue;
            }
            // Avoid flagging IPv4 + IPv6 dual-stack sockets from the exact same OS process/PID
            if entries[i].source == PortSource::OsProcess
                && entries[j].source == PortSource::OsProcess
                && ((entries[i].pid.is_some() && entries[i].pid == entries[j].pid)
                    || entries[i].owner_name == entries[j].owner_name)
            {
                continue;
            }
            if seen_conflict_pairs.insert((i, j)) {
                let name_i = entries[i].owner_name.clone();
                let name_j = entries[j].owner_name.clone();
                entries[i].is_conflict = true;
                entries[j].is_conflict = true;
                if !entries[i].conflicting_with.contains(&name_j) {
                    entries[i].conflicting_with.push(name_j.clone());
                }
                if !entries[j].conflicting_with.contains(&name_i) {
                    entries[j].conflicting_with.push(name_i.clone());
                }
                conflicts.push(NodePortConflict {
                    port: entries[i].port,
                    protocol: entries[i].protocol.clone(),
                    host_ip: entries[i].host_ip.clone(),
                    existing_source: entries[j].source,
                    existing_state: entries[j].state,
                    existing_owner: name_j.clone(),
                    existing_owner_type: entries[j].owner_type.clone(),
                    existing_owner_id: entries[j].owner_id,
                    existing_container_name: entries[j].container_name.clone(),
                    suggested_ports: Vec::new(),
                    message: format!(
                        "Port {}/{} conflict between {} and {}",
                        entries[i].port, entries[i].protocol, name_i, name_j
                    ),
                });
            }
        }
    }

    entries.sort_by(|a, b| {
        (
            !a.reserves_host_port,
            !a.is_conflict,
            a.port,
            a.protocol.as_str(),
            a.host_ip.as_str(),
        )
            .cmp(&(
                !b.reserves_host_port,
                !b.is_conflict,
                b.port,
                b.protocol.as_str(),
                b.host_ip.as_str(),
            ))
    });

    Ok(RegistryBuildResult {
        response: NodePortsResponse {
            node_id,
            online: is_online,
            scan_fresh,
            scan_warning,
            scanned_at,
            can_override,
            entries,
            conflicts,
        },
    })
}

fn classify_container_owner<'a>(
    c: &HostContainerInfo,
    index: &'a OwnershipIndex,
) -> (NodeContainerCategory, Option<&'a crate::host_containers::OwnerRef>) {
    if c.is_core_protected {
        (NodeContainerCategory::UpberthCore, None)
    } else if let Some(own) = index.managed_containers.get(&c.name) {
        (NodeContainerCategory::Managed, Some(own))
    } else if let Some(own) = c
        .compose_project
        .as_deref()
        .and_then(|p| index.managed_compose_projects.get(p))
    {
        (NodeContainerCategory::Managed, Some(own))
    } else if index.other_workspace_containers.contains(&c.name)
        || c.compose_project
            .as_deref()
            .is_some_and(|p| index.other_workspace_projects.contains(p))
    {
        (NodeContainerCategory::OtherWorkspace, None)
    } else {
        (NodeContainerCategory::External, None)
    }
}

pub async fn load_app_env_map(
    state: &AppState,
    workspace_id: Uuid,
    app_id: Uuid,
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Ok(vars) = state.repo.list_env_vars(workspace_id, app_id).await {
        for v in vars {
            let aad = format!("{workspace_id}:{app_id}:{}", v.key);
            if let Ok(plain) = state.secrets.decrypt(&v.ciphertext, &v.nonce, &aad) {
                map.insert(v.key, plain);
            }
        }
    }
    map
}

#[allow(clippy::too_many_arguments)]
pub async fn enforce_port_candidates(
    state: &AppState,
    sess: &AuthenticatedSession,
    node_id: Uuid,
    candidates: &[NodePortCandidate],
    exclude: &PortExclusion,
    force_override: bool,
    override_reason: Option<&str>,
    context: &str,
) -> Result<(), ApiErr> {
    if candidates.is_empty() {
        return Ok(());
    }
    let reg = build_node_port_registry(state, sess.workspace.id, node_id, &sess.workspace.role)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let (conflicts, suggestions) =
        check_candidates_against_registry(&reg.response.entries, candidates, exclude);
    if conflicts.is_empty() {
        return Ok(());
    }

    if force_override {
        if !can_force_override(&sess.workspace.role) {
            return Err(err_json(
                StatusCode::FORBIDDEN,
                "Only workspace owners or admins can force-override port conflicts",
            ));
        }
        let reason = override_reason.unwrap_or("").trim();
        if reason.len() < 3 {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "A reason (at least 3 characters) is required when force-overriding a port conflict",
            ));
        }
        state
            .record_audit(
                sess.workspace.id,
                Some(sess.user.id),
                "node.port_conflict_override",
                "node",
                node_id.to_string(),
                json!({
                    "context": context,
                    "reason": reason,
                    "conflicts": conflicts,
                }),
            )
            .await;
        return Ok(());
    }

    let first_msg = conflicts[0].message.clone();
    Err((
        StatusCode::CONFLICT,
        Json(json!({
            "error": first_msg,
            "code": "port_conflict",
            "requires_override": true,
            "can_override": can_force_override(&sess.workspace.role),
            "scan_warning": reg.response.scan_warning,
            "conflicts": conflicts,
            "suggestions": suggestions,
        })),
    ))
}

pub async fn list_node_ports(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<NodePortsResponse>, ApiErr> {
    verify_node_in_workspace(&state, sess.workspace.id, node_id).await?;
    let reg = build_node_port_registry(&state, sess.workspace.id, node_id, &sess.workspace.role)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(reg.response))
}

pub async fn check_node_ports(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(req): Json<NodePortCheckRequest>,
) -> Result<Json<NodePortCheckResponse>, ApiErr> {
    verify_node_in_workspace(&state, sess.workspace.id, node_id).await?;
    let reg = build_node_port_registry(&state, sess.workspace.id, node_id, &sess.workspace.role)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let (conflicts, suggestions) =
        check_candidates_against_registry(&reg.response.entries, &req.candidates, &req.exclude);
    Ok(Json(NodePortCheckResponse {
        node_id,
        online: reg.response.online,
        scan_fresh: reg.response.scan_fresh,
        scan_warning: reg.response.scan_warning,
        can_override: reg.response.can_override,
        ok: conflicts.is_empty(),
        conflicts,
        suggestions,
    }))
}

pub async fn suggest_node_ports(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    Query(query): Query<SuggestPortsQuery>,
    State(state): State<AppState>,
) -> Result<Json<SuggestPortsResponse>, ApiErr> {
    verify_node_in_workspace(&state, sess.workspace.id, node_id).await?;
    let reg = build_node_port_registry(&state, sess.workspace.id, node_id, &sess.workspace.role)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let exclude = PortExclusion {
        application_id: query.exclude_application_id,
        service_id: query.exclude_service_id,
        route_id: query.exclude_route_id,
        ..Default::default()
    };
    let filtered: Vec<NodePortEntry> = reg
        .response
        .entries
        .iter()
        .filter(|e| !entry_matches_exclusion(e, &exclude))
        .cloned()
        .collect();
    let proto = normalize_proto(&query.protocol);
    let ip = normalize_host_ip(Some(&query.host_ip));
    let occupied = filtered.iter().any(|e| {
        e.reserves_host_port && ports_conflict(query.port, &proto, &ip, e.port, &e.protocol, &e.host_ip)
    });
    let mut reserved = HashSet::new();
    reserved.insert(query.port);
    let suggested = suggest_free_ports(&filtered, query.port, &proto, &ip, query.count, &reserved);
    Ok(Json(SuggestPortsResponse {
        node_id,
        requested_port: query.port,
        protocol: proto,
        host_ip: ip,
        available: !occupied,
        suggested_ports: suggested,
        scan_warning: reg.response.scan_warning,
    }))
}

async fn load_app_compose_yaml(
    state: &AppState,
    sess: &AuthenticatedSession,
    app: &ApplicationRecord,
) -> Result<String, Option<String>> {
    if let Some(inline) = app.inline_compose_yaml.as_deref() {
        return Ok(inline.to_string());
    }
    match crate::github::preview_build_file(
        AuthUser(sess.clone()),
        Path(app.id),
        State(state.clone()),
    )
    .await
    {
        Ok((_, Json(file))) => Ok(file.content),
        Err((_, Json(val))) => Err(val
            .get("error")
            .and_then(|v| v.as_str())
            .map(str::to_string)),
    }
}

pub async fn parse_application_compose_ports(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    body: Option<Json<ParseAppComposePortsRequest>>,
) -> Result<Json<ParseComposePortsResponse>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    if app.build_strategy != BuildStrategy::Compose {
        return Ok(Json(ParseComposePortsResponse {
            ports: Vec::new(),
            overrides: Vec::new(),
            conflicts: Vec::new(),
            online: false,
            scan_fresh: false,
            scan_warning: None,
            can_override: can_force_override(&sess.workspace.role),
            parse_error: None,
        }));
    }

    let overrides = body
        .and_then(|Json(b)| b.compose_port_overrides)
        .unwrap_or_else(|| parse_saved_compose_overrides(app.compose_port_overrides_json.as_deref()));

    let env_map = load_app_env_map(&state, sess.workspace.id, app.id).await;
    let yaml_res = load_app_compose_yaml(&state, &sess, &app).await;
    let (ports, parse_error) = match yaml_res {
        Ok(yaml) => match parse_compose_published_ports(&yaml, &env_map, &overrides) {
            Ok(p) => (p, None),
            Err(e) => (Vec::new(), Some(e)),
        },
        Err(err) => (Vec::new(), err),
    };

    let mut conflicts = Vec::new();
    let mut online = false;
    let mut scan_fresh = false;
    let mut scan_warning = None;
    if let Some(node_id) = app.node_id {
        if let Ok(reg) =
            build_node_port_registry(&state, sess.workspace.id, node_id, &sess.workspace.role).await
        {
            online = reg.response.online;
            scan_fresh = reg.response.scan_fresh;
            scan_warning = reg.response.scan_warning;
            let candidates: Vec<NodePortCandidate> = ports
                .iter()
                .filter_map(|p| {
                    p.effective_host_port.map(|hp| NodePortCandidate {
                        port: hp,
                        protocol: p.protocol.clone(),
                        host_ip: p.host_ip.clone().unwrap_or_else(|| "0.0.0.0".into()),
                        label: Some(p.service.clone()),
                    })
                })
                .collect();
            let exclude = PortExclusion {
                application_id: Some(app.id),
                compose_project: Some(default_project_name(&app, None)),
                ..Default::default()
            };
            conflicts =
                check_candidates_against_registry(&reg.response.entries, &candidates, &exclude).0;
        }
    }

    Ok(Json(ParseComposePortsResponse {
        ports,
        overrides,
        conflicts,
        online,
        scan_fresh,
        scan_warning,
        can_override: can_force_override(&sess.workspace.role),
        parse_error,
    }))
}

pub async fn save_application_compose_ports(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(req): Json<SaveComposePortsRequest>,
) -> Result<Json<ApplicationRecord>, ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    if app.build_strategy != BuildStrategy::Compose {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Compose port overrides apply only to Compose applications",
        ));
    }

    for ov in &req.overrides {
        if ov.host_port == 0 || ov.container_port == 0 || ov.service.trim().is_empty() {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "Each port override requires service, container_port (1-65535), and host_port (1-65535)",
            ));
        }
    }

    if let Some(node_id) = app.node_id {
        let env_map = load_app_env_map(&state, sess.workspace.id, app.id).await;
        let candidates: Vec<NodePortCandidate> = match load_app_compose_yaml(&state, &sess, &app).await {
            Ok(yaml) => parse_compose_published_ports(&yaml, &env_map, &req.overrides)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|p| {
                    p.effective_host_port.map(|hp| NodePortCandidate {
                        port: hp,
                        protocol: p.protocol,
                        host_ip: p.host_ip.unwrap_or_else(|| "0.0.0.0".into()),
                        label: Some(p.service),
                    })
                })
                .collect(),
            Err(_) => req
                .overrides
                .iter()
                .map(|ov| NodePortCandidate {
                    port: ov.host_port,
                    protocol: normalize_proto(&ov.protocol),
                    host_ip: normalize_host_ip(ov.host_ip.as_deref()),
                    label: Some(ov.service.clone()),
                })
                .collect(),
        };
        let exclude = PortExclusion {
            application_id: Some(app.id),
            compose_project: Some(default_project_name(&app, None)),
            ..Default::default()
        };
        enforce_port_candidates(
            &state,
            &sess,
            node_id,
            &candidates,
            &exclude,
            req.force_override,
            req.override_reason.as_deref(),
            "save_compose_ports",
        )
        .await?;
    }

    let json_val = if req.overrides.is_empty() {
        None
    } else {
        Some(
            serde_json::to_string(&req.overrides)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?,
        )
    };
    let updated = state
        .repo
        .set_application_compose_port_overrides(sess.workspace.id, app_id, json_val)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    Ok(Json(updated))
}

pub async fn check_template_ports(
    AuthUser(sess): AuthUser,
    Path(template_id): Path<String>,
    State(state): State<AppState>,
    Json(req): Json<CheckTemplatePortsRequest>,
) -> Result<Json<ParseComposePortsResponse>, ApiErr> {
    let template = catalog()
        .into_iter()
        .find(|t| t.id == template_id)
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Template not found"))?;

    let (ports, parse_error) = match (&template.kind, &template.compose) {
        (TemplateKind::InlineCompose, Some(compose)) => {
            match parse_compose_published_ports(
                &compose.yaml,
                &req.env_overrides,
                &req.compose_port_overrides,
            ) {
                Ok(p) => (p, None),
                Err(e) => (Vec::new(), Some(e)),
            }
        }
        _ => (Vec::new(), None),
    };

    let mut conflicts = Vec::new();
    let mut online = false;
    let mut scan_fresh = false;
    let mut scan_warning = None;
    if let Some(node_id) = req.node_id {
        if verify_node_in_workspace(&state, sess.workspace.id, node_id)
            .await
            .is_ok()
        {
            if let Ok(reg) =
                build_node_port_registry(&state, sess.workspace.id, node_id, &sess.workspace.role)
                    .await
            {
                online = reg.response.online;
                scan_fresh = reg.response.scan_fresh;
                scan_warning = reg.response.scan_warning;
                let candidates: Vec<NodePortCandidate> = ports
                    .iter()
                    .filter_map(|p| {
                        p.effective_host_port.map(|hp| NodePortCandidate {
                            port: hp,
                            protocol: p.protocol.clone(),
                            host_ip: p.host_ip.clone().unwrap_or_else(|| "0.0.0.0".into()),
                            label: Some(p.service.clone()),
                        })
                    })
                    .collect();
                conflicts = check_candidates_against_registry(
                    &reg.response.entries,
                    &candidates,
                    &PortExclusion::default(),
                )
                .0;
            }
        }
    }

    Ok(Json(ParseComposePortsResponse {
        ports,
        overrides: req.compose_port_overrides,
        conflicts,
        online,
        scan_fresh,
        scan_warning,
        can_override: can_force_override(&sess.workspace.role),
        parse_error,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_compose_ports_with_env_vars_and_ranges() {
        let yaml = r#"
services:
  web:
    ports:
      - "${APP_PORT:-8080}:80"
      - "127.0.0.1:9000:9000/tcp"
      - "5353:53/udp"
      - "8100-8102:8100-8102"
      - "3000"
  api:
    ports:
      - target: 4000
        published: "${API_PORT:-4000}"
        protocol: tcp
"#;
        let mut env = BTreeMap::new();
        env.insert("API_PORT".into(), "4400".into());
        let overrides = vec![ComposePortOverride {
            service: "web".into(),
            host_ip: None,
            container_port: 80,
            protocol: "tcp".into(),
            host_port: 8088,
        }];

        let parsed = parse_compose_published_ports(yaml, &env, &overrides).unwrap();
        assert_eq!(parsed.len(), 5);
        let web80 = parsed.iter().find(|p| p.service == "web" && p.container_port == 80).unwrap();
        assert_eq!(web80.host_port, Some(8080));
        assert_eq!(web80.effective_host_port, Some(8088));
        assert!(web80.overridden);

        let api = parsed.iter().find(|p| p.service == "api").unwrap();
        assert_eq!(api.host_port, Some(4400));

        let range = parsed.iter().find(|p| p.is_range).unwrap();
        assert_eq!(range.host_port, Some(8100));
        assert_eq!(range.range_end_host_port, Some(8102));
    }

    #[test]
    fn rewrites_inline_yaml_and_builds_override_file() {
        let yaml = r#"
services:
  web:
    image: nginx
    ports:
      - "8080:80"
      - "127.0.0.1:8443:443"
"#;
        let overrides = vec![ComposePortOverride {
            service: "web".into(),
            host_ip: None,
            container_port: 80,
            protocol: "tcp".into(),
            host_port: 8081,
        }];
        let rewritten = apply_compose_port_overrides_to_yaml(yaml, &BTreeMap::new(), &overrides).unwrap();
        assert!(rewritten.contains("8081:80"));
        assert!(rewritten.contains("127.0.0.1:8443:443"));

        let ov = build_compose_override_yaml(yaml, &BTreeMap::new(), &overrides)
            .unwrap()
            .unwrap();
        assert!(ov.contains("ports: !override"));
        assert!(ov.contains("8081:80"));
        assert!(ov.contains("127.0.0.1:8443:443"));
    }

    #[test]
    fn detects_ip_overlap_and_suggests_nearest_free_ports() {
        let entries = vec![
            NodePortEntry {
                port: 5432,
                protocol: "tcp".into(),
                host_ip: "127.0.0.1".into(),
                state: PortEntryState::Running,
                source: PortSource::ManagedService,
                reserves_host_port: true,
                owner_type: Some("service".into()),
                owner_id: None,
                owner_name: "pg-main".into(),
                container_name: Some("upberth-pg-1".into()),
                compose_project: None,
                compose_service: None,
                container_port: Some(5432),
                pid: None,
                process_name: None,
                link_href: None,
                is_conflict: false,
                conflicting_with: Vec::new(),
            },
            NodePortEntry {
                port: 5433,
                protocol: "tcp".into(),
                host_ip: "0.0.0.0".into(),
                state: PortEntryState::Stopped,
                source: PortSource::DockerContainer,
                reserves_host_port: true,
                owner_type: Some("container".into()),
                owner_id: None,
                owner_name: "old-pg".into(),
                container_name: Some("old-pg".into()),
                compose_project: None,
                compose_service: None,
                container_port: Some(5432),
                pid: None,
                process_name: None,
                link_href: None,
                is_conflict: false,
                conflicting_with: Vec::new(),
            },
        ];

        // Conflict with 5432 on 0.0.0.0 (wildcard overlaps 127.0.0.1)
        let (conflicts, _) = check_candidates_against_registry(
            &entries,
            &[NodePortCandidate {
                port: 5432,
                protocol: "tcp".into(),
                host_ip: "0.0.0.0".into(),
                label: None,
            }],
            &PortExclusion::default(),
        );
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].suggested_ports[0], 5434);

        // No conflict on specific LAN IP vs 127.0.0.1
        let (lan_conflicts, _) = check_candidates_against_registry(
            &entries,
            &[NodePortCandidate {
                port: 5432,
                protocol: "tcp".into(),
                host_ip: "192.168.1.50".into(),
                label: None,
            }],
            &PortExclusion::default(),
        );
        assert!(lan_conflicts.is_empty());

        // No conflict on UDP 5432
        let (udp_conflicts, _) = check_candidates_against_registry(
            &entries,
            &[NodePortCandidate {
                port: 5432,
                protocol: "udp".into(),
                host_ip: "0.0.0.0".into(),
                label: None,
            }],
            &PortExclusion::default(),
        );
        assert!(udp_conflicts.is_empty());
    }
}
