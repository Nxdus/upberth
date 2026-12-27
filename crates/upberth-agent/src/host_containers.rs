use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    time::Duration,
};

use serde::Deserialize;
use tokio::process::Command;
use upberth_protocol::{
    HostContainerControlAction, HostContainerControlCommand, HostContainerControlResponse,
    HostContainerControlTarget, HostContainerInfo, HostContainerMount, HostContainerPort,
    HostContainersResponse,
};
use uuid::Uuid;

const INSPECT_FORMAT: &str = concat!(
    "{\"Id\":{{json .Id}},",
    "\"Name\":{{json .Name}},",
    "\"Created\":{{json .Created}},",
    "\"Config\":{\"Image\":{{json .Config.Image}},\"Labels\":{{json .Config.Labels}}},",
    "\"State\":{{json .State}},",
    "\"HostConfig\":{\"PortBindings\":{{json .HostConfig.PortBindings}}},",
    "\"NetworkSettings\":{\"Ports\":{{json .NetworkSettings.Ports}}},",
    "\"Mounts\":{{json .Mounts}}}",
);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectContainer {
    id: String,
    name: String,
    created: Option<String>,
    config: InspectConfig,
    state: InspectState,
    host_config: Option<InspectHostConfig>,
    network_settings: Option<InspectNetworkSettings>,
    mounts: Option<Vec<InspectMount>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectHostConfig {
    port_bindings: Option<BTreeMap<String, Option<Vec<InspectPortBinding>>>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectConfig {
    image: Option<String>,
    labels: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectState {
    status: Option<String>,
    running: Option<bool>,
    health: Option<InspectHealth>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectHealth {
    status: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectNetworkSettings {
    ports: Option<BTreeMap<String, Option<Vec<InspectPortBinding>>>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectPortBinding {
    host_ip: Option<String>,
    host_port: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectMount {
    #[serde(rename = "Type")]
    mount_type: Option<String>,
    source: Option<String>,
    destination: Option<String>,
    name: Option<String>,
    #[serde(rename = "RW")]
    rw: Option<bool>,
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

pub fn is_protected_core_container(name: &str, image: &str) -> bool {
    let clean_name = name.trim_start_matches('/').to_ascii_lowercase();
    if clean_name == "upberth-proxy"
        || clean_name.starts_with("upberth-server")
        || clean_name.starts_with("upberth-web")
        || clean_name.starts_with("upberth-postgres")
        || clean_name.starts_with("upberth-updater")
    {
        return true;
    }

    let clean_image = image.trim().to_ascii_lowercase();
    clean_image.starts_with("ghcr.io/nxdus/upberth-")
        || clean_image.contains("/upberth-server")
        || clean_image.contains("/upberth-web")
        || clean_image.contains("/upberth-updater")
        || clean_image.contains("/upberth-agent")
}

pub fn apply_dynamic_core_protection(containers: &mut [HostContainerInfo]) {
    let mut protected_projects: HashSet<String> = HashSet::new();
    for c in containers.iter_mut() {
        if is_protected_core_container(&c.name, &c.image) {
            c.is_core_protected = true;
            if let Some(proj) = c
                .compose_project
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                protected_projects.insert(proj.to_string());
            }
        }
    }

    if protected_projects.is_empty() {
        return;
    }

    for c in containers.iter_mut() {
        if let Some(proj) = c.compose_project.as_deref() {
            if protected_projects.contains(proj) {
                c.is_core_protected = true;
            }
        }
    }
}

pub fn partition_named_volumes(
    all_containers: &[HostContainerInfo],
    target_names: &HashSet<String>,
) -> (Vec<String>, Vec<String>) {
    let mut candidates: BTreeSet<String> = BTreeSet::new();
    let mut in_use_by_others: HashSet<String> = HashSet::new();

    for c in all_containers {
        let is_target = target_names.contains(&c.name);
        for m in &c.mounts {
            if m.mount_type != "volume" {
                continue;
            }
            let Some(name) = m.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if is_target {
                candidates.insert(name.to_string());
            } else {
                in_use_by_others.insert(name.to_string());
            }
        }
    }

    let mut to_delete = Vec::new();
    let mut skipped_shared = Vec::new();
    for vol in candidates {
        if in_use_by_others.contains(&vol) {
            skipped_shared.push(vol);
        } else {
            to_delete.push(vol);
        }
    }
    (to_delete, skipped_shared)
}

pub fn parse_inspect_line(line: &str) -> Result<HostContainerInfo, String> {
    let raw: InspectContainer =
        serde_json::from_str(line).map_err(|e| format!("Failed to parse docker inspect: {e}"))?;

    let labels = raw.config.labels.unwrap_or_default();
    let compose_project = labels
        .get("com.docker.compose.project")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let compose_service = labels
        .get("com.docker.compose.service")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let health = raw
        .state
        .health
        .and_then(|h| h.status)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let state = raw
        .state
        .status
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if raw.state.running.unwrap_or(false) {
                "running".into()
            } else {
                "exited".into()
            }
        });

    let status = match &health {
        Some(h) => format!("{state} ({h})"),
        None => state.clone(),
    };

    let mut ports = Vec::new();
    let mut seen_bindings: HashSet<(Option<String>, Option<u16>, u16, String)> = HashSet::new();
    let mut push_port_map = |port_map: BTreeMap<String, Option<Vec<InspectPortBinding>>>, include_exposed_only: bool| {
        for (spec, bindings) in port_map {
            let Some((port_str, proto)) = spec.split_once('/') else {
                continue;
            };
            let Ok(container_port) = port_str.parse::<u16>() else {
                continue;
            };
            let proto_lower = proto.to_ascii_lowercase();
            match bindings {
                Some(list) if !list.is_empty() => {
                    for b in list {
                        let host_ip = b.host_ip.filter(|s| !s.is_empty());
                        let norm_ip = match host_ip.as_deref() {
                            None | Some("") | Some("*") => "0.0.0.0",
                            Some(ip) => ip,
                        };
                        let host_port = b.host_port.as_deref().and_then(|p| p.parse::<u16>().ok());
                        let key = (Some(norm_ip.to_string()), host_port, container_port, proto_lower.clone());
                        if seen_bindings.insert(key) {
                            ports.push(HostContainerPort {
                                host_ip,
                                host_port,
                                container_port,
                                protocol: proto_lower.clone(),
                            });
                        }
                    }
                }
                _ if include_exposed_only => {
                    let key = (None, None, container_port, proto_lower.clone());
                    if seen_bindings.insert(key) {
                        ports.push(HostContainerPort {
                            host_ip: None,
                            host_port: None,
                            container_port,
                            protocol: proto_lower,
                        });
                    }
                }
                _ => {}
            }
        }
    };
    // Always merge HostConfig.PortBindings so stopped containers retain their reserved host ports.
    if let Some(pb) = raw.host_config.and_then(|hc| hc.port_bindings) {
        push_port_map(pb, false);
    }
    if let Some(port_map) = raw.network_settings.and_then(|ns| ns.ports) {
        push_port_map(port_map, true);
    }

    let mounts = raw
        .mounts
        .unwrap_or_default()
        .into_iter()
        .map(|m| HostContainerMount {
            mount_type: m.mount_type.unwrap_or_default().to_ascii_lowercase(),
            source: m.source.unwrap_or_default(),
            destination: m.destination.unwrap_or_default(),
            name: m.name.filter(|s| !s.trim().is_empty()),
            rw: m.rw.unwrap_or(false),
        })
        .collect();

    Ok(HostContainerInfo {
        id: raw.id,
        name: raw.name.trim_start_matches('/').to_string(),
        image: raw.config.image.unwrap_or_default(),
        state,
        status,
        health,
        created_at: raw.created.filter(|s| !s.trim().is_empty()),
        compose_project,
        compose_service,
        ports,
        mounts,
        is_core_protected: false,
    })
}

async fn run_docker_timeout(args: &[String], secs: u64) -> Result<(String, String), String> {
    let out = tokio::time::timeout(
        Duration::from_secs(secs),
        Command::new("docker")
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| format!("docker {} timed out after {secs}s", args.first().map(String::as_str).unwrap_or("")))?
    .map_err(|e| format!("Failed to execute docker: {e}"))?;

    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok((stdout, stderr))
    } else {
        Err(if stderr.is_empty() {
            format!("docker exited with {}", out.status)
        } else {
            stderr
        })
    }
}

async fn list_all_containers_internal() -> Result<Vec<HostContainerInfo>, String> {
    let ps_args = vec![
        "ps".into(),
        "-a".into(),
        "--quiet".into(),
        "--no-trunc".into(),
    ];
    let (ids_raw, _) = run_docker_timeout(&ps_args, 10).await?;
    let ids: Vec<String> = ids_raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    let mut inspect_args = vec![
        "inspect".into(),
        "--type".into(),
        "container".into(),
        "--format".into(),
        INSPECT_FORMAT.into(),
        "--".into(),
    ];
    inspect_args.extend(ids);

    let (inspected, _) = run_docker_timeout(&inspect_args, 15).await?;
    let mut containers = Vec::new();
    for line in inspected.lines().filter(|l| !l.trim().is_empty()) {
        if let Ok(info) = parse_inspect_line(line) {
            containers.push(info);
        }
    }
    apply_dynamic_core_protection(&mut containers);
    containers.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(containers)
}

pub async fn list_host_containers(request_id: Uuid) -> HostContainersResponse {
    match list_all_containers_internal().await {
        Ok(containers) => HostContainersResponse {
            request_id,
            success: true,
            containers,
            error: None,
        },
        Err(error) => HostContainersResponse {
            request_id,
            success: false,
            containers: Vec::new(),
            error: Some(error),
        },
    }
}

fn control_err(request_id: Uuid, msg: impl Into<String>) -> HostContainerControlResponse {
    HostContainerControlResponse {
        request_id,
        success: false,
        output: String::new(),
        removed_containers: Vec::new(),
        removed_volumes: Vec::new(),
        skipped_volumes: Vec::new(),
        error: Some(msg.into()),
    }
}

pub async fn control_host_containers(
    cmd: HostContainerControlCommand,
) -> HostContainerControlResponse {
    match &cmd.target {
        HostContainerControlTarget::Container { container_name } => {
            if !is_valid_docker_name(container_name) {
                return control_err(cmd.request_id, "Invalid container name");
            }
        }
        HostContainerControlTarget::ComposeProject { project_name } => {
            if !is_valid_docker_name(project_name) {
                return control_err(cmd.request_id, "Invalid Compose project name");
            }
        }
    }

    let all = match list_all_containers_internal().await {
        Ok(list) => list,
        Err(err) => return control_err(cmd.request_id, err),
    };

    let targets: Vec<&HostContainerInfo> = match &cmd.target {
        HostContainerControlTarget::Container { container_name } => {
            all.iter().filter(|c| c.name == *container_name).collect()
        }
        HostContainerControlTarget::ComposeProject { project_name } => all
            .iter()
            .filter(|c| c.compose_project.as_deref() == Some(project_name.as_str()))
            .collect(),
    };

    if targets.is_empty() {
        return control_err(cmd.request_id, "No matching container(s) found on node");
    }

    if cmd.action == HostContainerControlAction::Logs {
        let HostContainerControlTarget::Container { container_name } = &cmd.target else {
            return control_err(
                cmd.request_id,
                "Logs action requires a single container target",
            );
        };
        let args = vec![
            "logs".into(),
            "--timestamps".into(),
            "--tail".into(),
            "200".into(),
            "--".into(),
            container_name.clone(),
        ];
        return match tokio::time::timeout(
            Duration::from_secs(15),
            Command::new("docker")
                .args(&args)
                .kill_on_drop(true)
                .output(),
        )
        .await
        {
            Ok(Ok(out)) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let mut lines: Vec<&str> = stdout
                    .lines()
                    .chain(stderr.lines())
                    .filter(|l| !l.trim().is_empty())
                    .collect();
                lines.sort_by(|a, b| {
                    let ta = a.split_whitespace().next().unwrap_or("");
                    let tb = b.split_whitespace().next().unwrap_or("");
                    ta.cmp(tb)
                });
                HostContainerControlResponse {
                    request_id: cmd.request_id,
                    success: true,
                    output: lines.join("\n"),
                    removed_containers: Vec::new(),
                    removed_volumes: Vec::new(),
                    skipped_volumes: Vec::new(),
                    error: None,
                }
            }
            Ok(Ok(out)) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                control_err(
                    cmd.request_id,
                    if stderr.is_empty() {
                        format!("docker logs exited with {}", out.status)
                    } else {
                        stderr
                    },
                )
            }
            Ok(Err(err)) => control_err(cmd.request_id, format!("Failed to execute docker logs: {err}")),
            Err(_) => control_err(cmd.request_id, "docker logs timed out"),
        };
    }

    if let Some(protected) = targets.iter().find(|c| c.is_core_protected) {
        return control_err(
            cmd.request_id,
            format!(
                "Refused: container '{}' is protected Upberth core infrastructure",
                protected.name
            ),
        );
    }

    let target_names: Vec<String> = targets.iter().map(|c| c.name.clone()).collect();
    if target_names.iter().any(|n| !is_valid_docker_name(n)) {
        return control_err(cmd.request_id, "Target contains an invalid Docker name");
    }

    match cmd.action {
        HostContainerControlAction::Start
        | HostContainerControlAction::Stop
        | HostContainerControlAction::Restart => {
            let sub = cmd.action.as_str();
            let mut args = vec![sub.to_string(), "--".to_string()];
            args.extend(target_names.clone());
            match run_docker_timeout(&args, 30).await {
                Ok((stdout, _)) => HostContainerControlResponse {
                    request_id: cmd.request_id,
                    success: true,
                    output: if stdout.trim().is_empty() {
                        format!("Action {sub} completed for {} container(s)", target_names.len())
                    } else {
                        stdout.trim().to_string()
                    },
                    removed_containers: Vec::new(),
                    removed_volumes: Vec::new(),
                    skipped_volumes: Vec::new(),
                    error: None,
                },
                Err(err) => control_err(cmd.request_id, err),
            }
        }
        HostContainerControlAction::Remove => {
            let target_set: HashSet<String> = target_names.iter().cloned().collect();
            let (volumes_to_delete, mut skipped_volumes) = if cmd.remove_volumes {
                partition_named_volumes(&all, &target_set)
            } else {
                (Vec::new(), Vec::new())
            };

            let mut rm_args = vec!["rm".into(), "-f".into(), "--".into()];
            rm_args.extend(target_names.clone());
            if let Err(err) = run_docker_timeout(&rm_args, 30).await {
                return control_err(cmd.request_id, err);
            }

            let mut removed_volumes = Vec::new();
            for vol in volumes_to_delete {
                if !is_valid_docker_name(&vol) {
                    skipped_volumes.push(vol);
                    continue;
                }
                let vol_args = vec!["volume".into(), "rm".into(), "--".into(), vol.clone()];
                match run_docker_timeout(&vol_args, 15).await {
                    Ok(_) => removed_volumes.push(vol),
                    Err(_) => skipped_volumes.push(vol),
                }
            }

            HostContainerControlResponse {
                request_id: cmd.request_id,
                success: true,
                output: format!(
                    "Removed {} container(s), {} volume(s), skipped {} volume(s)",
                    target_names.len(),
                    removed_volumes.len(),
                    skipped_volumes.len()
                ),
                removed_containers: target_names,
                removed_volumes,
                skipped_volumes,
                error: None,
            }
        }
        HostContainerControlAction::Logs => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_container(
        name: &str,
        image: &str,
        compose_project: Option<&str>,
        mounts: Vec<HostContainerMount>,
    ) -> HostContainerInfo {
        HostContainerInfo {
            id: format!("id-{name}"),
            name: name.into(),
            image: image.into(),
            state: "running".into(),
            status: "running".into(),
            health: None,
            created_at: None,
            compose_project: compose_project.map(String::from),
            compose_service: None,
            ports: Vec::new(),
            mounts,
            is_core_protected: false,
        }
    }

    #[test]
    fn validates_docker_identifiers() {
        assert!(is_valid_docker_name("upberth-server-1"));
        assert!(is_valid_docker_name("app.prod_01"));
        assert!(!is_valid_docker_name(""));
        assert!(!is_valid_docker_name("-flag"));
        assert!(!is_valid_docker_name("a/b"));
        assert!(!is_valid_docker_name("foo;rm -rf /"));
        assert!(!is_valid_docker_name("foo bar"));
    }

    #[test]
    fn protects_core_containers_and_not_tailscale_sidecars() {
        assert!(is_protected_core_container("upberth-proxy", "caddy:2-alpine"));
        assert!(is_protected_core_container("/upberth-server-1", "custom/server:latest"));
        assert!(is_protected_core_container("upberth-web-1", "node:22-alpine"));
        assert!(is_protected_core_container("upberth-postgres-1", "postgres:17-alpine"));
        assert!(is_protected_core_container("upberth-updater-1", "alpine:latest"));
        assert!(is_protected_core_container(
            "custom-name",
            "ghcr.io/nxdus/upberth-server:0.4.1"
        ));

        assert!(!is_protected_core_container(
            "upberth-ts-0123456789ab",
            "tailscale/tailscale:latest"
        ));
        assert!(!is_protected_core_container(
            "langkruabiz-app-cb6b2626-seaweedfs-1",
            "chrislusf/seaweedfs:latest"
        ));
        assert!(!is_protected_core_container(
            "app-postgres-1",
            "postgres:17-alpine"
        ));
    }

    #[test]
    fn dynamic_core_protection_covers_custom_head_compose_project() {
        let mut containers = vec![
            sample_container(
                "my-control-plane",
                "ghcr.io/nxdus/upberth-server:0.4.1",
                Some("my-head-stack"),
                vec![],
            ),
            sample_container(
                "custom-db-1",
                "postgres:17-alpine",
                Some("my-head-stack"),
                vec![],
            ),
            sample_container(
                "other-db-1",
                "postgres:17-alpine",
                Some("other-stack"),
                vec![],
            ),
        ];

        apply_dynamic_core_protection(&mut containers);
        assert!(containers[0].is_core_protected);
        assert!(containers[1].is_core_protected);
        assert!(!containers[2].is_core_protected);
    }

    #[test]
    fn partitions_exclusive_vs_shared_named_volumes_and_ignores_bind_mounts() {
        let a = sample_container(
            "target-a",
            "app:latest",
            Some("stale-proj"),
            vec![
                HostContainerMount {
                    mount_type: "volume".into(),
                    source: "/var/lib/docker/volumes/vol-only/_data".into(),
                    destination: "/only".into(),
                    name: Some("vol-only".into()),
                    rw: true,
                },
                HostContainerMount {
                    mount_type: "volume".into(),
                    source: "/var/lib/docker/volumes/vol-shared/_data".into(),
                    destination: "/shared".into(),
                    name: Some("vol-shared".into()),
                    rw: true,
                },
                HostContainerMount {
                    mount_type: "bind".into(),
                    source: "/data/seaweedfs".into(),
                    destination: "/data".into(),
                    name: None,
                    rw: true,
                },
            ],
        );
        let b = sample_container(
            "keeper-b",
            "app:latest",
            Some("active-proj"),
            vec![
                HostContainerMount {
                    mount_type: "volume".into(),
                    source: "/var/lib/docker/volumes/vol-shared/_data".into(),
                    destination: "/shared".into(),
                    name: Some("vol-shared".into()),
                    rw: true,
                },
                HostContainerMount {
                    mount_type: "bind".into(),
                    source: "/data/seaweedfs".into(),
                    destination: "/data".into(),
                    name: None,
                    rw: true,
                },
            ],
        );

        let targets = HashSet::from(["target-a".to_string()]);
        let (to_delete, skipped) = partition_named_volumes(&[a, b], &targets);
        assert_eq!(to_delete, vec!["vol-only".to_string()]);
        assert_eq!(skipped, vec!["vol-shared".to_string()]);
    }

    #[test]
    fn inspect_format_avoids_missing_health_key_lookup() {
        assert!(!INSPECT_FORMAT.contains(".State.Health"));
        assert!(INSPECT_FORMAT.contains("\"State\":{{json .State}}"));
        assert!(!INSPECT_FORMAT.contains(".Config.Env"));
    }

    #[test]
    fn parse_inspect_line_omits_env_and_extracts_mounts_ports_health() {
        let line = r#"{"Id":"abc123","Name":"/langkruabiz-app-cb6b2626-seaweedfs-1","Created":"2026-12-26T09:00:00Z","Config":{"Image":"chrislusf/seaweedfs:latest","Labels":{"com.docker.compose.project":"langkruabiz-app-cb6b2626","com.docker.compose.service":"seaweedfs"},"Env":["SECRET=should-never-be-read"]},"State":{"Status":"running","Running":true,"Health":{"Status":"healthy"}},"NetworkSettings":{"Ports":{"8333/tcp":[{"HostIp":"0.0.0.0","HostPort":"8333"}],"9333/tcp":null}},"Mounts":[{"Type":"bind","Source":"/data/langkruabiz-seaweedfs","Destination":"/data","RW":true},{"Type":"volume","Name":"pg_data","Source":"/var/lib/docker/volumes/pg_data/_data","Destination":"/pg","RW":true}]}"#;
        let info = parse_inspect_line(line).expect("parse inspect line");
        assert_eq!(info.name, "langkruabiz-app-cb6b2626-seaweedfs-1");
        assert_eq!(info.image, "chrislusf/seaweedfs:latest");
        assert_eq!(info.state, "running");
        assert_eq!(info.health.as_deref(), Some("healthy"));
        assert_eq!(info.status, "running (healthy)");
        assert_eq!(
            info.compose_project.as_deref(),
            Some("langkruabiz-app-cb6b2626")
        );
        assert_eq!(info.compose_service.as_deref(), Some("seaweedfs"));
        assert_eq!(info.ports.len(), 2);
        assert_eq!(info.mounts.len(), 2);
        assert_eq!(info.mounts[0].mount_type, "bind");
        assert_eq!(info.mounts[1].name.as_deref(), Some("pg_data"));
    }
}
