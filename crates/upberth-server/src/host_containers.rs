use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::Duration,
};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use upberth_protocol::{
    DeploymentPhase, HostContainerControlAction, HostContainerControlCommand,
    HostContainerControlResponse, HostContainerControlTarget, HostContainerInfo,
    HostContainerMount, HostContainerPort, ServerMessage,
};
use uuid::Uuid;

use crate::{auth::AuthUser, phase3::require_infrastructure_editor, state::AppState};

type ApiErr = (StatusCode, Json<Value>);

fn err_json(status: StatusCode, message: impl Into<String>) -> ApiErr {
    (status, Json(json!({ "error": message.into() })))
}

const IGNORED_BIND_MOUNT_PATHS: &[&str] = &[
    "/var/run/docker.sock",
    "/run/docker.sock",
    "/etc/localtime",
    "/etc/timezone",
    "/proc",
    "/sys",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NodeContainerCategory {
    UpberthCore,
    Managed,
    OtherWorkspace,
    Orphaned,
    External,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContainerConflict {
    pub kind: String,
    pub value: String,
    pub other_containers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContainerConflictSummary {
    pub kind: String,
    pub value: String,
    pub containers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NodeContainerItem {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_service: Option<String>,
    pub ports: Vec<HostContainerPort>,
    pub mounts: Vec<HostContainerMount>,
    pub is_core_protected: bool,
    pub category: NodeContainerCategory,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_name: Option<String>,
    #[serde(default)]
    pub conflicts: Vec<ContainerConflict>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeContainersResponse {
    pub node_id: Uuid,
    pub containers: Vec<NodeContainerItem>,
    pub conflicts: Vec<ContainerConflictSummary>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NodeContainerActionRequest {
    pub target: HostContainerControlTarget,
    pub action: String,
    #[serde(default)]
    pub remove_volumes: bool,
    #[serde(default)]
    pub force_override: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OwnerRef {
    pub owner_type: String,
    pub owner_id: Uuid,
    pub owner_name: String,
}

#[derive(Debug, Default)]
pub struct OwnershipIndex {
    pub managed_containers: HashMap<String, OwnerRef>,
    pub managed_compose_projects: HashMap<String, OwnerRef>,
    pub other_workspace_containers: HashSet<String>,
    pub other_workspace_projects: HashSet<String>,
}

pub fn sidecar_container_name(application_id: Uuid) -> String {
    let short = application_id.simple().to_string();
    format!("upberth-ts-{}", &short[..12])
}

pub fn is_valid_docker_name(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 {
        return false;
    }
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn normalize_host_path(path: &str) -> Option<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = if trimmed.len() > 1 {
        trimmed.trim_end_matches('/')
    } else {
        trimmed
    };
    if normalized.is_empty() {
        return None;
    }
    if IGNORED_BIND_MOUNT_PATHS.contains(&normalized)
        || normalized.starts_with("/proc/")
        || normalized.starts_with("/sys/")
    {
        return None;
    }
    Some(normalized.to_string())
}

pub(crate) fn is_wildcard_ip(ip: Option<&str>) -> bool {
    matches!(ip.unwrap_or("").trim(), "" | "0.0.0.0" | "::" | "[::]")
}

pub(crate) fn host_ips_overlap(a: Option<&str>, b: Option<&str>) -> bool {
    is_wildcard_ip(a) || is_wildcard_ip(b) || a.unwrap_or("") == b.unwrap_or("")
}

fn has_hex_suffix(value: &str, min_len: usize) -> bool {
    if let Some((prefix, tail)) = value.rsplit_once('-') {
        if !prefix.is_empty()
            && tail.len() >= min_len
            && tail.chars().all(|c| c.is_ascii_hexdigit())
        {
            return true;
        }
    }
    false
}

fn looks_like_orphaned_upberth(c: &HostContainerInfo) -> bool {
    if c.name.starts_with("upberth-ts-") {
        return true;
    }
    if c.image.to_ascii_lowercase().starts_with("upberth/") {
        return true;
    }
    if let Some(proj) = c.compose_project.as_deref() {
        if let Some(stripped) = proj.strip_prefix("upberth-") {
            if stripped.len() >= 8 && stripped.chars().all(|ch| ch.is_ascii_hexdigit()) {
                return true;
            }
        }
        let base = proj
            .rsplit_once("-pr")
            .filter(|(_, pr)| !pr.is_empty() && pr.chars().all(|ch| ch.is_ascii_digit()))
            .map(|(b, _)| b)
            .unwrap_or(proj);
        if has_hex_suffix(base, 8) {
            return true;
        }
    }
    has_hex_suffix(&c.name, 8)
}

pub fn classify_and_detect_conflicts(
    raw: Vec<HostContainerInfo>,
    index: &OwnershipIndex,
) -> (Vec<NodeContainerItem>, Vec<ContainerConflictSummary>) {
    let mut items: Vec<NodeContainerItem> = Vec::with_capacity(raw.len());
    let mut categories_by_name: HashMap<String, NodeContainerCategory> = HashMap::new();

    for c in &raw {
        let (category, owner) = if c.is_core_protected {
            (NodeContainerCategory::UpberthCore, None)
        } else if let Some(own) = index.managed_containers.get(&c.name) {
            (NodeContainerCategory::Managed, Some(own.clone()))
        } else if let Some(own) = c
            .compose_project
            .as_deref()
            .and_then(|p| index.managed_compose_projects.get(p))
        {
            (NodeContainerCategory::Managed, Some(own.clone()))
        } else if index.other_workspace_containers.contains(&c.name)
            || c.compose_project
                .as_deref()
                .is_some_and(|p| index.other_workspace_projects.contains(p))
        {
            (NodeContainerCategory::OtherWorkspace, None)
        } else if looks_like_orphaned_upberth(c) {
            (NodeContainerCategory::Orphaned, None)
        } else {
            (NodeContainerCategory::External, None)
        };
        categories_by_name.insert(c.name.clone(), category);

        let is_other_ws = category == NodeContainerCategory::OtherWorkspace;
        items.push(NodeContainerItem {
            id: if is_other_ws {
                c.id.chars().take(12).collect()
            } else {
                c.id.clone()
            },
            name: c.name.clone(),
            image: if is_other_ws {
                String::new()
            } else {
                c.image.clone()
            },
            state: c.state.clone(),
            status: c.status.clone(),
            health: c.health.clone(),
            created_at: c.created_at.clone(),
            compose_project: if is_other_ws {
                None
            } else {
                c.compose_project.clone()
            },
            compose_service: if is_other_ws {
                None
            } else {
                c.compose_service.clone()
            },
            ports: if is_other_ws {
                Vec::new()
            } else {
                c.ports.clone()
            },
            mounts: if is_other_ws {
                Vec::new()
            } else {
                c.mounts.clone()
            },
            is_core_protected: c.is_core_protected,
            category,
            owner_type: owner.as_ref().map(|o| o.owner_type.clone()),
            owner_id: owner.as_ref().map(|o| o.owner_id),
            owner_name: owner.as_ref().map(|o| o.owner_name.clone()),
            conflicts: Vec::new(),
        });
    }

    let mut per_container_conflicts: HashMap<String, Vec<ContainerConflict>> = HashMap::new();
    let mut summaries: Vec<ContainerConflictSummary> = Vec::new();

    // Bind mount conflicts across all containers (running or stopped, since Compose/bind collisions happen even while restarting).
    let mut bind_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in &raw {
        let mut seen_for_container = HashSet::new();
        for m in &c.mounts {
            if m.mount_type != "bind" {
                continue;
            }
            let Some(norm) = normalize_host_path(&m.source) else {
                continue;
            };
            if seen_for_container.insert(norm.clone()) {
                bind_map.entry(norm).or_default().push(c.name.clone());
            }
        }
    }
    for (path, mut names) in bind_map {
        names.sort();
        names.dedup();
        if names.len() < 2 {
            continue;
        }
        let all_other_ws = names
            .iter()
            .all(|n| categories_by_name.get(n) == Some(&NodeContainerCategory::OtherWorkspace));
        if all_other_ws {
            continue;
        }
        let display_names: Vec<String> = names
            .iter()
            .map(|n| {
                if categories_by_name.get(n) == Some(&NodeContainerCategory::OtherWorkspace) {
                    "another workspace".into()
                } else {
                    n.clone()
                }
            })
            .collect();
        summaries.push(ContainerConflictSummary {
            kind: "bind_mount".into(),
            value: path.clone(),
            containers: display_names,
        });
        for name in &names {
            if categories_by_name.get(name) == Some(&NodeContainerCategory::OtherWorkspace) {
                continue;
            }
            let others: Vec<String> = names
                .iter()
                .filter(|o| *o != name)
                .map(|o| {
                    if categories_by_name.get(o) == Some(&NodeContainerCategory::OtherWorkspace) {
                        "another workspace".into()
                    } else {
                        o.clone()
                    }
                })
                .collect();
            per_container_conflicts
                .entry(name.clone())
                .or_default()
                .push(ContainerConflict {
                    kind: "bind_mount".into(),
                    value: path.clone(),
                    other_containers: others,
                });
        }
    }

    // Published host port conflicts among running containers only.
    type PortBindingEntry = (String, Option<String>);
    let mut port_map: BTreeMap<(u16, String), Vec<PortBindingEntry>> = BTreeMap::new();
    for c in &raw {
        if c.state != "running" {
            continue;
        }
        for p in &c.ports {
            let Some(host_port) = p.host_port else {
                continue;
            };
            port_map
                .entry((host_port, p.protocol.to_ascii_lowercase()))
                .or_default()
                .push((c.name.clone(), p.host_ip.clone()));
        }
    }
    for ((host_port, proto), entries) in port_map {
        let mut conflicting_names: HashSet<String> = HashSet::new();
        for i in 0..entries.len() {
            for j in (i + 1)..entries.len() {
                if entries[i].0 != entries[j].0
                    && host_ips_overlap(entries[i].1.as_deref(), entries[j].1.as_deref())
                {
                    conflicting_names.insert(entries[i].0.clone());
                    conflicting_names.insert(entries[j].0.clone());
                }
            }
        }
        if conflicting_names.len() < 2 {
            continue;
        }
        let mut names: Vec<String> = conflicting_names.into_iter().collect();
        names.sort();
        let all_other_ws = names
            .iter()
            .all(|n| categories_by_name.get(n) == Some(&NodeContainerCategory::OtherWorkspace));
        if all_other_ws {
            continue;
        }
        let value = format!("{host_port}/{proto}");
        let display_names: Vec<String> = names
            .iter()
            .map(|n| {
                if categories_by_name.get(n) == Some(&NodeContainerCategory::OtherWorkspace) {
                    "another workspace".into()
                } else {
                    n.clone()
                }
            })
            .collect();
        summaries.push(ContainerConflictSummary {
            kind: "port".into(),
            value: value.clone(),
            containers: display_names,
        });
        for name in &names {
            if categories_by_name.get(name) == Some(&NodeContainerCategory::OtherWorkspace) {
                continue;
            }
            let others: Vec<String> = names
                .iter()
                .filter(|o| *o != name)
                .map(|o| {
                    if categories_by_name.get(o) == Some(&NodeContainerCategory::OtherWorkspace) {
                        "another workspace".into()
                    } else {
                        o.clone()
                    }
                })
                .collect();
            per_container_conflicts
                .entry(name.clone())
                .or_default()
                .push(ContainerConflict {
                    kind: "port".into(),
                    value: value.clone(),
                    other_containers: others,
                });
        }
    }

    for item in &mut items {
        if let Some(c) = per_container_conflicts.remove(&item.name) {
            item.conflicts = c;
        }
    }

    (items, summaries)
}

pub fn check_action_allowed(
    role: &str,
    action: HostContainerControlAction,
    targets: &[&NodeContainerItem],
) -> Result<(), (StatusCode, String)> {
    if targets.is_empty() {
        return Err((
            StatusCode::NOT_FOUND,
            "No matching container(s) found on node".into(),
        ));
    }
    if targets
        .iter()
        .any(|c| c.category == NodeContainerCategory::OtherWorkspace)
    {
        return Err((
            StatusCode::FORBIDDEN,
            "Container belongs to another workspace and cannot be accessed".into(),
        ));
    }

    if action == HostContainerControlAction::Logs {
        return Ok(());
    }

    if targets
        .iter()
        .any(|c| c.category == NodeContainerCategory::UpberthCore)
    {
        return Err((
            StatusCode::FORBIDDEN,
            "Protected Upberth core container cannot be modified or removed".into(),
        ));
    }

    if targets
        .iter()
        .any(|c| c.category == NodeContainerCategory::Managed)
    {
        return Err((
            StatusCode::CONFLICT,
            "Container is actively managed by an Upberth application or service; manage it from its resource page"
                .into(),
        ));
    }

    require_infrastructure_editor(role).map_err(|(code, Json(val))| {
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Forbidden")
            .to_string();
        (code, msg)
    })
}

pub(crate) async fn verify_node_in_workspace(
    state: &AppState,
    workspace_id: Uuid,
    node_id: Uuid,
) -> Result<(), ApiErr> {
    let enrolled = state
        .repo
        .list_workspace_nodes(workspace_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if enrolled.iter().any(|n| n.id == node_id) {
        return Ok(());
    }
    if !state.repo.is_postgres() && state.nodes.read().await.contains_key(&node_id) {
        return Ok(());
    }
    if state.is_bootstrap_node(node_id).await {
        return Ok(());
    }
    Err(err_json(
        StatusCode::NOT_FOUND,
        "Node not found in this workspace",
    ))
}

pub(crate) async fn build_ownership_index(
    state: &AppState,
    workspace_id: Uuid,
    node_id: Uuid,
) -> Result<OwnershipIndex, String> {
    let mut index = OwnershipIndex::default();

    let mut ws_ids = state.repo.list_node_workspace_ids(node_id).await?;
    if !ws_ids.contains(&workspace_id) {
        ws_ids.push(workspace_id);
    }

    for ws_id in ws_ids {
        let is_current = ws_id == workspace_id;
        let apps = state.repo.list_applications(ws_id).await?;
        let sidecars = state.sidecars.list_for_workspace(ws_id).await?;
        let sidecar_app_ids: HashSet<Uuid> = sidecars.into_iter().map(|s| s.application_id).collect();

        for app in apps {
            if app.node_id != Some(node_id) {
                continue;
            }
            let owner = OwnerRef {
                owner_type: "application".into(),
                owner_id: app.id,
                owner_name: app.name.clone(),
            };
            if sidecar_app_ids.contains(&app.id) {
                let sc_name = sidecar_container_name(app.id);
                if is_current {
                    index.managed_containers.insert(sc_name, owner.clone());
                } else {
                    index.other_workspace_containers.insert(sc_name);
                }
            }

            let deps = state.repo.list_deployments(ws_id, app.id).await?;
            for dep in deps {
                let is_active = app.active_deployment_id == Some(dep.id)
                    || (dep.preview_pr_number.is_some()
                        && matches!(dep.status, DeploymentPhase::Running));
                if !is_active {
                    continue;
                }
                if let Some(cname) = dep.container_name.filter(|s| !s.trim().is_empty()) {
                    if is_current {
                        index.managed_containers.insert(cname, owner.clone());
                    } else {
                        index.other_workspace_containers.insert(cname);
                    }
                }
                if let Some(proj) = dep
                    .image_tag
                    .as_deref()
                    .and_then(|tag| tag.strip_prefix("compose:"))
                    .filter(|s| !s.trim().is_empty())
                {
                    if is_current {
                        index
                            .managed_compose_projects
                            .insert(proj.to_string(), owner.clone());
                    } else {
                        index.other_workspace_projects.insert(proj.to_string());
                    }
                }
            }
        }

        let services = state.ops.list_services(ws_id).await?;
        for svc in services {
            if svc.node_id != Some(node_id) {
                continue;
            }
            let owner = OwnerRef {
                owner_type: "service".into(),
                owner_id: svc.id,
                owner_name: svc.name.clone(),
            };
            if is_current {
                index
                    .managed_containers
                    .insert(svc.container_name.clone(), owner);
            } else {
                index.other_workspace_containers.insert(svc.container_name);
            }
        }
    }

    Ok(index)
}

pub(crate) async fn fetch_raw_host_containers(
    state: &AppState,
    node_id: Uuid,
) -> Result<Vec<HostContainerInfo>, ApiErr> {
    fetch_raw_host_containers_with_timeout(state, node_id, Duration::from_secs(20)).await
}

pub(crate) async fn fetch_raw_host_containers_with_timeout(
    state: &AppState,
    node_id: Uuid,
    timeout: Duration,
) -> Result<Vec<HostContainerInfo>, ApiErr> {
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_host_containers(request_id).await;
    state
        .send_to_node(node_id, ServerMessage::ListHostContainers { request_id })
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(resp)) if resp.success => Ok(resp.containers),
        Ok(Ok(resp)) => Err(err_json(
            StatusCode::BAD_GATEWAY,
            resp.error
                .unwrap_or_else(|| "Agent failed to list Docker containers".into()),
        )),
        Ok(Err(_)) => Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => Err(err_json(
            StatusCode::GATEWAY_TIMEOUT,
            "Timed out waiting for container list from node",
        )),
    }
}

pub async fn list_node_containers(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<NodeContainersResponse>, ApiErr> {
    verify_node_in_workspace(&state, sess.workspace.id, node_id).await?;
    let raw = fetch_raw_host_containers(&state, node_id).await?;
    let index = build_ownership_index(&state, sess.workspace.id, node_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let (containers, conflicts) = classify_and_detect_conflicts(raw, &index);
    Ok(Json(NodeContainersResponse {
        node_id,
        containers,
        conflicts,
    }))
}

pub async fn control_node_containers(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(req): Json<NodeContainerActionRequest>,
) -> Result<Json<HostContainerControlResponse>, ApiErr> {
    let Some(action) = HostContainerControlAction::parse(&req.action) else {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "action must be start, stop, restart, logs, or remove",
        ));
    };

    match &req.target {
        HostContainerControlTarget::Container { container_name } => {
            if !is_valid_docker_name(container_name) {
                return Err(err_json(StatusCode::BAD_REQUEST, "Invalid container name"));
            }
        }
        HostContainerControlTarget::ComposeProject { project_name } => {
            if !is_valid_docker_name(project_name) {
                return Err(err_json(
                    StatusCode::BAD_REQUEST,
                    "Invalid Compose project name",
                ));
            }
            if action == HostContainerControlAction::Logs {
                return Err(err_json(
                    StatusCode::BAD_REQUEST,
                    "Logs action requires a single container target",
                ));
            }
        }
    }

    verify_node_in_workspace(&state, sess.workspace.id, node_id).await?;

    let raw = fetch_raw_host_containers(&state, node_id).await?;
    let index = build_ownership_index(&state, sess.workspace.id, node_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let (items, _) = classify_and_detect_conflicts(raw, &index);

    let targets: Vec<&NodeContainerItem> = match &req.target {
        HostContainerControlTarget::Container { container_name } => {
            items.iter().filter(|c| c.name == *container_name).collect()
        }
        HostContainerControlTarget::ComposeProject { project_name } => items
            .iter()
            .filter(|c| c.compose_project.as_deref() == Some(project_name.as_str()))
            .collect(),
    };

    if let Err((code, msg)) = check_action_allowed(&sess.workspace.role, action, &targets) {
        return Err(err_json(code, msg));
    }

    if action == HostContainerControlAction::Start {
        let mut candidates = Vec::new();
        let mut container_names = Vec::new();
        for t in &targets {
            container_names.push(t.name.clone());
            for p in &t.ports {
                if let Some(hp) = p.host_port {
                    candidates.push(crate::ports::NodePortCandidate {
                        port: hp,
                        protocol: p.protocol.clone(),
                        host_ip: p.host_ip.clone().unwrap_or_else(|| "0.0.0.0".into()),
                        label: Some(t.name.clone()),
                    });
                }
            }
        }
        if !candidates.is_empty() {
            crate::ports::enforce_port_candidates(
                &state,
                &sess,
                node_id,
                &candidates,
                &crate::ports::PortExclusion {
                    container_names,
                    ..Default::default()
                },
                req.force_override,
                req.override_reason.as_deref(),
                "host_container_start",
            )
            .await?;
        }
    }

    let request_id = Uuid::new_v4();
    let rx = state
        .register_pending_host_container_control(request_id)
        .await;
    let cmd = ServerMessage::HostContainerControl(HostContainerControlCommand {
        request_id,
        target: req.target.clone(),
        action,
        remove_volumes: req.remove_volumes && action == HostContainerControlAction::Remove,
    });

    state
        .send_to_node(node_id, cmd)
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    let resp = match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => return Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => {
            return Err(err_json(
                StatusCode::GATEWAY_TIMEOUT,
                "Timed out waiting for container action result",
            ))
        }
    };

    if action != HostContainerControlAction::Logs {
        state
            .record_audit(
                sess.workspace.id,
                Some(sess.user.id),
                &format!("node.host_container.{}", action.as_str()),
                "node",
                node_id.to_string(),
                json!({
                    "target": req.target,
                    "remove_volumes": req.remove_volumes,
                    "success": resp.success,
                    "removed_containers": resp.removed_containers,
                    "removed_volumes": resp.removed_volumes,
                    "skipped_volumes": resp.skipped_volumes,
                }),
            )
            .await;
    }

    Ok(Json(resp))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_container(
        name: &str,
        image: &str,
        state: &str,
        compose_project: Option<&str>,
        is_core: bool,
        ports: Vec<HostContainerPort>,
        mounts: Vec<HostContainerMount>,
    ) -> HostContainerInfo {
        HostContainerInfo {
            id: format!("abcdef1234567890-{name}"),
            name: name.into(),
            image: image.into(),
            state: state.into(),
            status: state.into(),
            health: None,
            created_at: None,
            compose_project: compose_project.map(String::from),
            compose_service: None,
            ports,
            mounts,
            is_core_protected: is_core,
        }
    }

    #[test]
    fn classifies_core_managed_other_workspace_orphaned_and_external() {
        let app_id = Uuid::new_v4();
        let active_ts_app = Uuid::new_v4();
        let deleted_ts_app = Uuid::new_v4();
        let other_ws_app = Uuid::new_v4();

        let mut index = OwnershipIndex::default();
        index.managed_compose_projects.insert(
            "langkruabiz-app-a0b709c5".into(),
            OwnerRef {
                owner_type: "application".into(),
                owner_id: app_id,
                owner_name: "langkruabiz-app".into(),
            },
        );
        index.managed_containers.insert(
            sidecar_container_name(active_ts_app),
            OwnerRef {
                owner_type: "application".into(),
                owner_id: active_ts_app,
                owner_name: "active-ts".into(),
            },
        );
        index
            .other_workspace_containers
            .insert(sidecar_container_name(other_ws_app));
        index
            .other_workspace_projects
            .insert("ws2-app-11223344".into());

        let raw = vec![
            mk_container("upberth-proxy", "caddy:2-alpine", "running", None, true, vec![], vec![]),
            mk_container(
                "langkruabiz-app-a0b709c5-frontend-1",
                "img:latest",
                "running",
                Some("langkruabiz-app-a0b709c5"),
                false,
                vec![],
                vec![],
            ),
            mk_container(
                &sidecar_container_name(active_ts_app),
                "tailscale/tailscale:latest",
                "running",
                None,
                false,
                vec![],
                vec![],
            ),
            mk_container(
                &sidecar_container_name(deleted_ts_app),
                "tailscale/tailscale:latest",
                "running",
                None,
                false,
                vec![],
                vec![],
            ),
            mk_container(
                "langkruabiz-app-cb6b2626-seaweedfs-1",
                "chrislusf/seaweedfs:latest",
                "running",
                Some("langkruabiz-app-cb6b2626"),
                false,
                vec![],
                vec![],
            ),
            mk_container(
                &sidecar_container_name(other_ws_app),
                "tailscale/tailscale:latest",
                "running",
                None,
                false,
                vec![HostContainerPort {
                    host_ip: Some("0.0.0.0".into()),
                    host_port: Some(9000),
                    container_port: 9000,
                    protocol: "tcp".into(),
                }],
                vec![HostContainerMount {
                    mount_type: "bind".into(),
                    source: "/secret/ws2".into(),
                    destination: "/data".into(),
                    name: None,
                    rw: true,
                }],
            ),
            mk_container(
                "ws2-app-11223344-web-1",
                "ws2/web:1",
                "running",
                Some("ws2-app-11223344"),
                false,
                vec![],
                vec![],
            ),
            mk_container("my-nginx", "nginx:alpine", "running", None, false, vec![], vec![]),
        ];

        let (items, _) = classify_and_detect_conflicts(raw, &index);
        let by_name: HashMap<&str, &NodeContainerItem> =
            items.iter().map(|i| (i.name.as_str(), i)).collect();

        assert_eq!(by_name["upberth-proxy"].category, NodeContainerCategory::UpberthCore);
        assert_eq!(
            by_name["langkruabiz-app-a0b709c5-frontend-1"].category,
            NodeContainerCategory::Managed
        );
        assert_eq!(
            by_name["langkruabiz-app-a0b709c5-frontend-1"]
                .owner_name
                .as_deref(),
            Some("langkruabiz-app")
        );
        assert_eq!(
            by_name[sidecar_container_name(active_ts_app).as_str()].category,
            NodeContainerCategory::Managed
        );
        assert_eq!(
            by_name[sidecar_container_name(deleted_ts_app).as_str()].category,
            NodeContainerCategory::Orphaned
        );
        assert_eq!(
            by_name["langkruabiz-app-cb6b2626-seaweedfs-1"].category,
            NodeContainerCategory::Orphaned
        );

        let other_sc = by_name[sidecar_container_name(other_ws_app).as_str()];
        assert_eq!(other_sc.category, NodeContainerCategory::OtherWorkspace);
        assert!(other_sc.owner_name.is_none());
        assert!(other_sc.owner_id.is_none());
        assert!(other_sc.image.is_empty());
        assert!(other_sc.mounts.is_empty());
        assert!(other_sc.ports.is_empty());
        assert_eq!(
            by_name["ws2-app-11223344-web-1"].category,
            NodeContainerCategory::OtherWorkspace
        );
        assert_eq!(by_name["my-nginx"].category, NodeContainerCategory::External);
    }

    #[test]
    fn detects_bind_mount_and_port_conflicts_and_ignores_system_paths() {
        let raw = vec![
            mk_container(
                "c1",
                "img:1",
                "running",
                None,
                false,
                vec![HostContainerPort {
                    host_ip: Some("0.0.0.0".into()),
                    host_port: Some(8080),
                    container_port: 8080,
                    protocol: "tcp".into(),
                }],
                vec![
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/data/seaweedfs".into(),
                        destination: "/data".into(),
                        name: None,
                        rw: true,
                    },
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/var/run/docker.sock".into(),
                        destination: "/var/run/docker.sock".into(),
                        name: None,
                        rw: true,
                    },
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/etc/localtime".into(),
                        destination: "/etc/localtime".into(),
                        name: None,
                        rw: false,
                    },
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/etc/timezone".into(),
                        destination: "/etc/timezone".into(),
                        name: None,
                        rw: false,
                    },
                ],
            ),
            mk_container(
                "c2",
                "img:2",
                "running",
                None,
                false,
                vec![HostContainerPort {
                    host_ip: Some("127.0.0.1".into()),
                    host_port: Some(8080),
                    container_port: 8080,
                    protocol: "tcp".into(),
                }],
                vec![
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/data/seaweedfs/".into(),
                        destination: "/data".into(),
                        name: None,
                        rw: true,
                    },
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/var/run/docker.sock".into(),
                        destination: "/var/run/docker.sock".into(),
                        name: None,
                        rw: true,
                    },
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/etc/localtime".into(),
                        destination: "/etc/localtime".into(),
                        name: None,
                        rw: false,
                    },
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/etc/timezone".into(),
                        destination: "/etc/timezone".into(),
                        name: None,
                        rw: false,
                    },
                ],
            ),
            mk_container(
                "c3-stopped",
                "img:3",
                "exited",
                None,
                false,
                vec![HostContainerPort {
                    host_ip: Some("0.0.0.0".into()),
                    host_port: Some(9090),
                    container_port: 9090,
                    protocol: "tcp".into(),
                }],
                vec![],
            ),
            mk_container(
                "c4-running",
                "img:4",
                "running",
                None,
                false,
                vec![HostContainerPort {
                    host_ip: Some("0.0.0.0".into()),
                    host_port: Some(9090),
                    container_port: 9090,
                    protocol: "tcp".into(),
                }],
                vec![],
            ),
        ];

        let (_, summaries) = classify_and_detect_conflicts(raw, &OwnershipIndex::default());
        assert_eq!(summaries.len(), 2);
        assert!(summaries
            .iter()
            .any(|s| s.kind == "bind_mount" && s.value == "/data/seaweedfs" && s.containers.len() == 2));
        assert!(summaries
            .iter()
            .any(|s| s.kind == "port" && s.value == "8080/tcp" && s.containers.len() == 2));
    }

    #[test]
    fn action_guards_enforce_rbac_core_managed_and_cross_workspace() {
        let mk_item = |name: &str, category: NodeContainerCategory| NodeContainerItem {
            id: name.into(),
            name: name.into(),
            image: String::new(),
            state: "running".into(),
            status: "running".into(),
            health: None,
            created_at: None,
            compose_project: None,
            compose_service: None,
            ports: Vec::new(),
            mounts: Vec::new(),
            is_core_protected: category == NodeContainerCategory::UpberthCore,
            category,
            owner_type: None,
            owner_id: None,
            owner_name: None,
            conflicts: Vec::new(),
        };

        let core = mk_item("upberth-server-1", NodeContainerCategory::UpberthCore);
        let managed = mk_item("app-web-1", NodeContainerCategory::Managed);
        let other = mk_item("ws2-web-1", NodeContainerCategory::OtherWorkspace);
        let orphan = mk_item("stale-1", NodeContainerCategory::Orphaned);

        for act in [
            HostContainerControlAction::Start,
            HostContainerControlAction::Stop,
            HostContainerControlAction::Restart,
            HostContainerControlAction::Remove,
        ] {
            assert_eq!(
                check_action_allowed("viewer", act, &[&orphan]).unwrap_err().0,
                StatusCode::FORBIDDEN
            );
            assert!(check_action_allowed("developer", act, &[&orphan]).is_ok());
            assert!(check_action_allowed("admin", act, &[&orphan]).is_ok());
            assert!(check_action_allowed("owner", act, &[&orphan]).is_ok());
            assert_eq!(
                check_action_allowed("owner", act, &[&orphan, &core]).unwrap_err().0,
                StatusCode::FORBIDDEN
            );
            assert_eq!(
                check_action_allowed("owner", act, &[&orphan, &other]).unwrap_err().0,
                StatusCode::FORBIDDEN
            );
            assert_eq!(
                check_action_allowed("owner", act, &[&orphan, &managed]).unwrap_err().0,
                StatusCode::CONFLICT
            );
        }

        assert!(check_action_allowed("viewer", HostContainerControlAction::Logs, &[&orphan]).is_ok());
        assert!(check_action_allowed("viewer", HostContainerControlAction::Logs, &[&core]).is_ok());
        assert!(check_action_allowed("viewer", HostContainerControlAction::Logs, &[&managed]).is_ok());
        assert_eq!(
            check_action_allowed("owner", HostContainerControlAction::Logs, &[&other])
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
    }
}
