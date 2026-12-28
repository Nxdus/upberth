use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::Deserialize;
use tokio::process::Command;
use upberth_protocol::{ComposeProject, ComposeRouteTarget, ComposeService, ContainerRouteTarget};
use uuid::Uuid;

struct Container {
    id: String,
    service: String,
    running: bool,
    ports: Vec<u16>,
}

// Different domains can resolve against the same app during a single reconcile.
static NETWORK_CHANGES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RoutingNetwork {
    labels: BTreeMap<String, String>,
    containers: Option<BTreeMap<String, NetworkEndpoint>>,
}

#[derive(Deserialize)]
struct NetworkEndpoint {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "IPv4Address")]
    address: String,
}

async fn docker(args: &[&str]) -> Result<String, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new("docker")
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "Docker service detection timed out".to_string())?
    .map_err(|err| format!("Could not run Docker: {err}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Docker {} failed: {}", args[0], error.trim()));
    }
    String::from_utf8(output.stdout).map_err(|err| err.to_string())
}

async fn containers(
    project: &ComposeProject,
    include_stopped: bool,
) -> Result<Vec<Container>, String> {
    let project_filter = format!("label=com.docker.compose.project={}", project.name);
    let mut args = vec![
        "ps",
        "--quiet",
        "--no-trunc",
        "--filter",
        &project_filter,
        "--filter",
        "label=com.docker.compose.oneoff=False",
    ];
    if include_stopped {
        args.push("--all");
    }
    let ids = docker(&args).await?;
    let mut ids: Vec<_> = ids.lines().collect();
    ids.sort_unstable();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec![
        "inspect",
        "--type",
        "container",
        "--format",
        concat!(
            "{{json .Id}}\t{{json .State.Running}}\t",
            "{{json (index .Config.Labels \"com.docker.compose.service\")}}\t",
            "{{json (index .Config.Labels \"com.docker.compose.project.working_dir\")}}\t",
            "{{json .NetworkSettings.Ports}}",
        ),
    ];
    args.extend(ids);
    let inspection = docker(&args).await?;
    let mut result = Vec::new();
    for line in inspection.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let [id, running, service, directory, ports] = fields.as_slice() else {
            continue;
        };
        let running = *running == "true";
        if !running && !include_stopped {
            continue;
        }
        let directory: String = serde_json::from_str(directory).map_err(|err| err.to_string())?;
        if let Some(deployments) = &project.legacy_deployments {
            let owned = directory
                .split(['/', '\\'])
                .any(|part| uuid::Uuid::parse_str(part).is_ok_and(|id| deployments.contains(&id)));
            if !owned {
                continue;
            }
        }
        let service: String = serde_json::from_str(service).map_err(|err| err.to_string())?;
        if service.is_empty() {
            continue;
        }
        let bindings: Option<BTreeMap<String, serde_json::Value>> =
            serde_json::from_str(ports).map_err(|err| err.to_string())?;
        let ports = bindings
            .unwrap_or_default()
            .into_keys()
            .filter_map(|key| key.strip_suffix("/tcp")?.parse().ok())
            .collect();
        result.push(Container {
            id: serde_json::from_str(id).map_err(|err| err.to_string())?,
            service,
            running,
            ports,
        });
    }
    Ok(result)
}

pub async fn detect_services(project: &ComposeProject, include_stopped: bool) -> Result<String, String> {
    let mut services = BTreeMap::<String, (Option<String>, BTreeSet<u16>)>::new();
    for container in containers(project, include_stopped).await? {
        let (id, ports) = services.entry(container.service).or_default();
        if container.running {
            id.get_or_insert(container.id);
            ports.extend(container.ports);
        }
    }
    let services: Vec<_> = services
        .into_iter()
        .map(|(name, (id, ports))| ComposeService {
            name,
            container_id: id,
            ports: ports.into_iter().collect(),
        })
        .collect();
    serde_json::to_string(&services).map_err(|err| err.to_string())
}

async fn inspect_network(name: &str) -> Result<RoutingNetwork, String> {
    let details = docker(&["network", "inspect", "--format", "{{json .}}", name]).await?;
    serde_json::from_str(&details).map_err(|err| err.to_string())
}

pub async fn route_upstream(
    target: &ComposeRouteTarget,
    proxy: &str,
) -> Result<Option<String>, String> {
    let Some(container) = containers(&target.project, false)
        .await?
        .into_iter()
        .find(|container| container.service == target.service)
    else {
        return Ok(None);
    };

    ingress_upstream(target.application_id, "application", &container.id, target.port, proxy).await.map(Some)
}

pub async fn service_bucket_upstream(
    service_id: Uuid,
    container_name: &str,
    proxy: &str,
) -> Result<String, String> {
    let container_id = docker(&["inspect", "--format", "{{.Id}}", container_name]).await?;
    ingress_upstream(service_id, "service", container_id.trim(), 8333, proxy).await
}

pub async fn container_route_upstream(
    target: &ContainerRouteTarget,
    proxy: &str,
) -> Result<Option<String>, String> {
    let result = docker(&[
        "inspect",
        "--type",
        "container",
        "--format",
        r#"{{.Id}} {{.State.Running}} {{index .Config.Labels "upberth.app"}}"#,
        "--",
        &target.container_name,
    ])
    .await?;
    let mut fields = result.split_whitespace();
    let (Some(container_id), Some(running), Some(application_id)) =
        (fields.next(), fields.next(), fields.next())
    else {
        return Err("Could not inspect the application container".into());
    };
    if application_id.parse::<Uuid>() != Ok(target.application_id) {
        return Err("Container is not owned by this application".into());
    }
    if running != "true" {
        return Ok(None);
    }
    ingress_upstream(target.application_id, "application", container_id, target.port, proxy)
        .await
        .map(Some)
}

async fn ingress_upstream(
    owner_id: Uuid,
    owner_kind: &str,
    container_id: &str,
    port: u16,
    proxy: &str,
) -> Result<String, String> {
    let owner = owner_id.simple().to_string();
    let label = format!("upberth.ingress.{owner_kind}");
    let name = format!("upberth-ingress-{owner}");
    let _guard = NETWORK_CHANGES.lock().await;
    let network = match inspect_network(&name).await {
        Ok(network) => network,
        Err(error) if error.contains("not found") => {
            // An internal bridge does not replace either container's default gateway.
            docker(&[
                "network",
                "create",
                "--internal",
                "--driver",
                "bridge",
                "--label",
                &format!("{label}={owner}"),
                &name,
            ])
            .await?;
            inspect_network(&name).await?
        }
        Err(error) => return Err(error),
    };
    if network.labels.get(&label) != Some(&owner) {
        return Err(format!(
            "Docker network {name} is not owned by this {owner_kind}"
        ));
    }

    let endpoints = network.containers.unwrap_or_default();
    if !endpoints.contains_key(container_id) {
        docker(&["network", "connect", &name, container_id]).await?;
    }
    if !endpoints.values().any(|endpoint| endpoint.name == proxy) {
        docker(&["network", "connect", &name, proxy]).await?;
    }

    let network = inspect_network(&name).await?;
    let ip = network
        .containers
        .as_ref()
        .and_then(|endpoints| endpoints.get(container_id))
        .and_then(|endpoint| endpoint.address.split_once('/'))
        .and_then(|(address, _)| address.parse::<std::net::Ipv4Addr>().ok())
        .ok_or_else(|| format!("Could not resolve container address on {name}"))?;
    Ok(format!("{ip}:{port}"))
}
