use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use upberth_protocol::{
    CaddyRouteSpec, ManagedServiceKind, RouteExposureMode, ServiceBucketTarget,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    ops_store::{ManagedServiceRecord, ServiceDomain},
    state::{AppState, NodeStatus},
};

type ApiError = (StatusCode, Json<Value>);

pub(crate) static DOMAIN_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (status, Json(json!({ "error": message.into() })))
}

fn internal(message: String) -> ApiError {
    error(StatusCode::INTERNAL_SERVER_ERROR, message)
}

#[derive(Serialize)]
pub struct ServiceDomainResponse {
    domain: Option<ServiceDomain>,
    agent_ready: bool,
    apply_error: Option<String>,
}

#[derive(Deserialize)]
pub struct SaveServiceDomain {
    host: String,
    bucket: String,
}

async fn service(
    state: &AppState,
    workspace: Uuid,
    id: Uuid,
) -> Result<ManagedServiceRecord, ApiError> {
    state
        .ops
        .get_service_with_secrets(workspace, id)
        .await
        .map_err(internal)?
        .map(|service| service.record)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Managed service not found"))
}

async fn agent_ready(state: &AppState, node: Option<Uuid>) -> bool {
    let Some(node) = node else { return false };
    state
        .nodes
        .read()
        .await
        .get(&node)
        .is_some_and(|node| node.status == NodeStatus::Online && node.capabilities.service_domains)
}

pub async fn get(
    AuthUser(session): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ServiceDomainResponse>, ApiError> {
    let workspace = session.workspace.id;
    let service = service(&state, workspace, id).await?;
    let domain = state
        .ops
        .list_service_domains(workspace)
        .await
        .map_err(internal)?
        .into_iter()
        .find(|domain| domain.service_id == id);
    let apply_error = if domain.is_some() {
        state
            .get_route_reconcile_state(id)
            .await
            .and_then(|status| status.error)
    } else {
        None
    };
    Ok(Json(ServiceDomainResponse {
        domain,
        agent_ready: agent_ready(&state, service.node_id).await,
        apply_error,
    }))
}

pub async fn put(
    AuthUser(session): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(input): Json<SaveServiceDomain>,
) -> Result<Json<ServiceDomainResponse>, ApiError> {
    crate::phase4::require_min_role(&session, "developer")?;
    let _write = DOMAIN_WRITES.lock().await;
    let workspace = session.workspace.id;
    let service = service(&state, workspace, id).await?;
    if service.kind != ManagedServiceKind::Seaweedfs {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Public object domains are supported for SeaweedFS",
        ));
    }
    let host = input.host.trim().to_ascii_lowercase();
    let bucket = input.bucket.trim().to_string();
    if !crate::domains::is_valid_fqdn(&host) {
        return Err(error(StatusCode::BAD_REQUEST, "Enter a valid domain name"));
    }
    if !(3..=63).contains(&bucket.len())
        || !bucket.split('.').all(|part| {
            !part.is_empty()
                && part
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
        || bucket.parse::<std::net::Ipv4Addr>().is_ok()
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Enter a valid S3 bucket name",
        ));
    }
    let node = service
        .node_id
        .filter(|_| service.status == "running")
        .ok_or_else(|| {
            error(
                StatusCode::CONFLICT,
                "Start the service before adding a domain",
            )
        })?;
    if !agent_ready(&state, Some(node)).await {
        return Err(error(
            StatusCode::CONFLICT,
            "An online node agent with service domain support is required",
        ));
    }
    let routes = crate::routes::build_node_caddy_routes(&state, workspace, node)
        .await
        .map_err(internal)?;
    if routes
        .iter()
        .any(|route| route.route_id != id && host.eq_ignore_ascii_case(&route.host))
    {
        return Err(error(
            StatusCode::CONFLICT,
            "This domain is already in use on the node",
        ));
    }
    let domain = ServiceDomain {
        service_id: id,
        host,
        bucket,
    };
    if !state
        .ops
        .save_service_domain(workspace, domain.clone())
        .await
        .map_err(internal)?
    {
        return Err(error(StatusCode::CONFLICT, "This domain is already in use"));
    }
    let apply_error =
        match crate::routes::reconcile_workspace_node_proxy(&state, workspace, node).await {
            Err(error) => Some(error),
            Ok(_) => state
                .get_route_reconcile_state(id)
                .await
                .and_then(|status| status.error),
        };
    Ok(Json(ServiceDomainResponse {
        domain: Some(domain),
        agent_ready: true,
        apply_error,
    }))
}

pub async fn delete(
    AuthUser(session): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ServiceDomainResponse>, ApiError> {
    crate::phase4::require_min_role(&session, "developer")?;
    let _write = DOMAIN_WRITES.lock().await;
    let workspace = session.workspace.id;
    let service = service(&state, workspace, id).await?;
    let domain = state
        .ops
        .list_service_domains(workspace)
        .await
        .map_err(internal)?
        .into_iter()
        .find(|domain| domain.service_id == id);
    if let Some(domain) = domain {
        let node = service
            .node_id
            .ok_or_else(|| error(StatusCode::CONFLICT, "Service has no node"))?;
        if !agent_ready(&state, Some(node)).await {
            return Err(error(
                StatusCode::CONFLICT,
                "Bring the node agent online before removing the domain",
            ));
        }
        state
            .ops
            .delete_service_domain(workspace, id)
            .await
            .map_err(internal)?;
        if let Err(reason) =
            crate::routes::reconcile_workspace_node_proxy(&state, workspace, node).await
        {
            if !state
                .ops
                .save_service_domain(workspace, domain)
                .await
                .map_err(internal)?
            {
                return Err(error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Could not restore the saved domain entry",
                ));
            }
            return Err(error(
                StatusCode::BAD_GATEWAY,
                format!("Could not confirm domain removal: {reason}"),
            ));
        }
        state.clear_route_reconcile_state(id).await;
    }
    Ok(Json(ServiceDomainResponse {
        domain: None,
        agent_ready: agent_ready(&state, service.node_id).await,
        apply_error: None,
    }))
}

pub async fn route_specs(
    state: &AppState,
    workspace: Uuid,
    node: Uuid,
) -> Result<Vec<CaddyRouteSpec>, String> {
    if !agent_ready(state, Some(node)).await {
        return Ok(vec![]);
    }
    let domains = state.ops.list_service_domains(workspace).await?;
    if domains.is_empty() {
        return Ok(vec![]);
    }
    let services = state.ops.list_services(workspace).await?;
    Ok(domains
        .into_iter()
        .filter_map(|domain| {
            let service = services.iter().find(|service| {
                service.id == domain.service_id
                    && service.node_id == Some(node)
                    && service.kind == ManagedServiceKind::Seaweedfs
            })?;
            Some(CaddyRouteSpec {
                route_id: domain.service_id,
                host: domain.host,
                path_prefix: "/".into(),
                upstream: "127.0.0.1:1".into(),
                compose_target: None,
                container_target: None,
                service_bucket: Some(ServiceBucketTarget {
                    container_name: service.container_name.clone(),
                    bucket: domain.bucket,
                }),
                auto_https: true,
                exposure_mode: RouteExposureMode::Domain,
                listen_port: None,
                tailscale_funnel: false,
                tailscale_protocol: Default::default(),
            })
        })
        .collect())
}

pub async fn sync_provisioned_service(state: &AppState, node: Uuid, id: Uuid) {
    let Ok(workspaces) = state.repo.list_node_workspace_ids(node).await else {
        return;
    };
    for workspace in workspaces {
        let Ok(domains) = state.ops.list_service_domains(workspace).await else {
            continue;
        };
        if domains.iter().any(|domain| domain.service_id == id) {
            if let Err(error) =
                crate::routes::reconcile_workspace_node_proxy(state, workspace, node).await
            {
                tracing::warn!(%id, %node, %error, "Could not restore service domain after provisioning");
            }
        }
    }
}
