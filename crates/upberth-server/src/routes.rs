use std::{
    collections::{BTreeMap, HashSet},
    convert::Infallible,
    future::ready,
    time::Duration,
};

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::sse::{Event, KeepAlive, Sse},
    Json,
};
use chrono::{DateTime, Utc};
use futures_util::{stream, Stream, StreamExt};
use serde::{Deserialize, Serialize};
use tokio_stream::wrappers::BroadcastStream;
use upberth_protocol::{
    deployment_container_name, docker_network_name, BuildStrategy, CaddyRouteSpec,
    ContainerActionCommand, ContainerActionKind, ContainerRouteTarget, DeployCommand,
    DeployLogChunk, DeploymentPhase, FanControlAction,
    FanControlCommand, FanControlResponse, LogStream, NodeCapabilities, ProxyAction,
    ProxyControlCommand, ProxyControlResponse, ReconcileRoutesCommand, ResourceLimits,
    RouteExposureMode, ServerMessage, TailscaleControlAction, TailscaleControlCommand,
    TailscaleControlResponse, TailscaleProtocol, VolumeMountSpec, PROTOCOL_VERSION,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::{generate_token, sha256_hex, verify_github_signature},
    models::{
        ApplicationRecord, DeploymentLogRecord, DeploymentRecord, EncryptedSecret, EnvVarPublic,
        ProjectRecord, RouteRecord,
    },
    repo::{slugify, CreateApplicationInput, DeploymentHistoryFilter},
    state::{AppState, NodeSnapshot, NodeStatus},
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub version: &'static str,
    pub protocol_version: u32,
    pub database: &'static str,
    pub connected_nodes: usize,
}

#[derive(Debug, Serialize)]
pub struct NodesResponse {
    pub nodes: Vec<NodeSnapshot>,
}

pub async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    let database = if state.repo.is_postgres() {
        "connected"
    } else {
        "disabled"
    };

    Json(HealthResponse {
        status: "ok",
        service: "upberth-server",
        version: env!("CARGO_PKG_VERSION"),
        protocol_version: PROTOCOL_VERSION,
        database,
        connected_nodes: state.online_node_count().await,
    })
}

pub async fn list_nodes(State(state): State<AppState>) -> Json<NodesResponse> {
    Json(NodesResponse {
        nodes: state.list_nodes().await,
    })
}

pub async fn list_workspace_nodes(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<NodesResponse>, ApiErr> {
    let live = state.list_nodes().await;
    let enrolled = state
        .repo
        .list_workspace_nodes(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let mut merged: BTreeMap<Uuid, NodeSnapshot> = BTreeMap::new();
    for node in enrolled {
        merged.insert(
            node.id,
            NodeSnapshot {
                node_id: node.id,
                node_name: node.name,
                hostname: node.hostname,
                status: if node.status == "online" {
                    NodeStatus::Online
                } else {
                    NodeStatus::Offline
                },
                agent_version: node.agent_version,
                os: node.os,
                arch: node.arch,
                runtime_mode: None,
                capabilities: NodeCapabilities::default(),
                metrics: None,
                connected_at: node.last_heartbeat_at.unwrap_or_else(Utc::now),
                last_heartbeat_at: node.last_heartbeat_at,
            },
        );
    }

    for live_node in live {
        let is_bootstrap = state.is_bootstrap_node(live_node.node_id).await;
        if is_bootstrap && !merged.contains_key(&live_node.node_id) {
            let _ = state
                .repo
                .ensure_bootstrap_node(
                    sess.workspace.id,
                    live_node.node_id,
                    &live_node.node_name,
                    &live_node.hostname,
                    &live_node.agent_version,
                    &live_node.os,
                    &live_node.arch,
                )
                .await;
        }
        if !state.repo.is_postgres() || merged.contains_key(&live_node.node_id) || is_bootstrap {
            merged.insert(live_node.node_id, live_node);
        }
    }

    let mut nodes: Vec<NodeSnapshot> = merged.into_values().collect();
    nodes.sort_by(|a, b| a.node_name.cmp(&b.node_name));
    Ok(Json(NodesResponse { nodes }))
}

const INSTALL_AGENT_SH: &str = include_str!("../../../deploy/install-agent.sh");
const INSTALL_AGENT_PS1: &str = include_str!("../../../deploy/install-agent.ps1");

pub async fn install_node_sh(
    State(state): State<AppState>,
) -> ([(axum::http::header::HeaderName, &'static str); 1], String) {
    let server_url = state.config.public_url.trim_end_matches('/');
    let script = INSTALL_AGENT_SH.replace("__UPBERTH_CONTROL_PLANE_URL__", server_url);
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/x-shellscript; charset=utf-8",
        )],
        script,
    )
}

pub async fn install_node_ps1(
    State(state): State<AppState>,
) -> ([(axum::http::header::HeaderName, &'static str); 1], String) {
    let server_url = state.config.public_url.trim_end_matches('/');
    let script = INSTALL_AGENT_PS1.replace("__UPBERTH_CONTROL_PLANE_URL__", server_url);
    (
        [(axum::http::header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        script,
    )
}

#[derive(Debug, Deserialize)]
pub struct CreateEnrollTokenRequest {
    pub node_name_hint: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CreateEnrollTokenResponse {
    pub token: String,
    pub expires_at: DateTime<Utc>,
    pub command: String,
    pub windows_command: String,
    pub docker_command: String,
}

pub async fn create_enroll_token(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateEnrollTokenRequest>,
) -> Result<Json<CreateEnrollTokenResponse>, ApiErr> {
    let raw_token = generate_token("ub_enroll");
    let expires_at = state
        .repo
        .create_enrollment_token(
            sess.workspace.id,
            sess.user.id,
            &sha256_hex(&raw_token),
            body.node_name_hint.as_deref(),
            15,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let server_url = state.config.public_url.trim_end_matches('/');
    let clean_hint = body
        .node_name_hint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let sh_name_flag = clean_hint
        .map(|name| format!(" --name '{}'", name.replace('\'', "'\\''")))
        .unwrap_or_default();
    let ps_name_flag = clean_hint
        .map(|name| format!(" -Name '{}'", name.replace('\'', "''")))
        .unwrap_or_default();
    let docker_name_flag = clean_hint
        .map(|name| format!(" -e UPBERTH_NODE_NAME='{}'", name.replace('\'', "'\\''")))
        .unwrap_or_default();

    let command = format!(
        "curl -fsSL {server_url}/install-node.sh | sudo sh -s -- --token {raw_token}{sh_name_flag}"
    );
    let windows_command = format!(
        "& ([scriptblock]::Create((irm {server_url}/install-node.ps1))) -Token {raw_token}{ps_name_flag}"
    );
    let docker_command = format!(
        "docker run -d --name upberth-agent --restart unless-stopped -v /var/run/docker.sock:/var/run/docker.sock -v upberth_agent_data:/var/lib/upberth-agent -e UPBERTH_CONTROL_PLANE_URL={server_url} -e UPBERTH_ENROLL_TOKEN={raw_token}{docker_name_flag} ghcr.io/nxdus/upberth-agent:latest"
    );

    Ok(Json(CreateEnrollTokenResponse {
        token: raw_token,
        expires_at,
        command,
        windows_command,
        docker_command,
    }))
}

#[derive(Debug, Deserialize)]
pub struct NodeEnrollRequest {
    pub token: String,
    pub node_name: Option<String>,
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub client_cert_pem: Option<String>,
    pub cert_fingerprint_sha256: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct NodeEnrollResponse {
    pub node_id: Uuid,
    pub node_name: String,
    pub agent_token: String,
    pub ws_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cert_fingerprint_sha256: Option<String>,
}

pub async fn enroll_node(
    State(state): State<AppState>,
    Json(body): Json<NodeEnrollRequest>,
) -> Result<Json<NodeEnrollResponse>, ApiErr> {
    let raw_agent_token = generate_token("ub_node");
    let node = state
        .repo
        .enroll_node_with_token(
            &sha256_hex(&body.token),
            body.node_name.as_deref(),
            &body.hostname,
            &body.os,
            &body.arch,
            &sha256_hex(&raw_agent_token),
        )
        .await
        .map_err(|err| match err.as_str() {
            "invalid_enrollment_token" | "enrollment_token_used" | "enrollment_token_expired" => {
                err_json(StatusCode::UNAUTHORIZED, err)
            }
            _ => err_json(StatusCode::INTERNAL_SERVER_ERROR, err),
        })?;

    let bound_fingerprint = if let Some(pem) = body
        .client_cert_pem
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(crate::mtls::fingerprint_from_pem(pem).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?)
    } else if let Some(raw) = body
        .cert_fingerprint_sha256
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(
            crate::mtls::normalize_fingerprint(raw)
                .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Invalid cert_fingerprint_sha256"))?,
        )
    } else {
        None
    };

    if let Some(fp) = bound_fingerprint.as_deref() {
        let _ = state
            .repo
            .set_node_cert_fingerprint(node.workspace_id, node.id, Some(fp))
            .await;
    }

    let ws_base = state
        .config
        .public_url
        .trim_end_matches('/')
        .replace("https://", "wss://")
        .replace("http://", "ws://");

    Ok(Json(NodeEnrollResponse {
        node_id: node.id,
        node_name: node.name,
        agent_token: raw_agent_token,
        ws_url: format!("{ws_base}/agent/ws"),
        cert_fingerprint_sha256: bound_fingerprint,
    }))
}

#[derive(Debug, Serialize)]
pub struct ProjectsResponse {
    pub projects: Vec<ProjectRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateProjectRequest {
    pub name: Option<String>,
    pub description: Option<String>,
}

pub async fn list_projects(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<ProjectsResponse>, ApiErr> {
    let projects = state
        .repo
        .list_projects(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(ProjectsResponse { projects }))
}

pub async fn create_project(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateProjectRequest>,
) -> Result<(StatusCode, Json<ProjectRecord>), ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    if body.name.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Project name is required"));
    }
    let project = state
        .repo
        .create_project(sess.workspace.id, body.name.trim(), body.description.trim())
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "project.created",
            "project",
            project.id.to_string(),
            serde_json::json!({ "name": project.name }),
        )
        .await;
    Ok((StatusCode::CREATED, Json(project)))
}

pub async fn get_project(
    AuthUser(sess): AuthUser,
    Path(project_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ProjectRecord>, ApiErr> {
    let Some(project) = state
        .repo
        .get_project(sess.workspace.id, project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    else {
        return Err(err_json(StatusCode::NOT_FOUND, "Project not found"));
    };
    Ok(Json(project))
}

pub async fn update_project(
    AuthUser(sess): AuthUser,
    Path(project_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateProjectRequest>,
) -> Result<Json<ProjectRecord>, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let trimmed_name = body.name.as_deref().map(str::trim);
    if let Some(name) = trimmed_name {
        if name.is_empty() {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "Project name cannot be empty",
            ));
        }
    }
    let trimmed_desc = body.description.as_deref().map(str::trim);

    let updated = state
        .repo
        .update_project(sess.workspace.id, project_id, trimmed_name, trimmed_desc)
        .await
        .map_err(|e| {
            let status = if e.contains("already exists") || e.contains("duplicate key") {
                StatusCode::CONFLICT
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            err_json(status, e)
        })?;

    let Some(project) = updated else {
        return Err(err_json(StatusCode::NOT_FOUND, "Project not found"));
    };

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "project.updated",
            "project",
            project.id.to_string(),
            serde_json::json!({ "name": project.name }),
        )
        .await;

    Ok(Json(project))
}

pub async fn delete_project(
    AuthUser(sess): AuthUser,
    Path(project_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    match state
        .repo
        .delete_project(sess.workspace.id, project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    {
        crate::repo::DeleteProjectResult::Deleted => {
            state
                .record_audit(
                    sess.workspace.id,
                    Some(sess.user.id),
                    "project.deleted",
                    "project",
                    project_id.to_string(),
                    serde_json::json!({}),
                )
                .await;
            Ok(StatusCode::NO_CONTENT)
        }
        crate::repo::DeleteProjectResult::NotFound => {
            Err(err_json(StatusCode::NOT_FOUND, "Project not found"))
        }
        crate::repo::DeleteProjectResult::HasApplications(count) => Err(err_json(
            StatusCode::CONFLICT,
            format!(
                "Cannot delete project while it still has {count} application(s). Delete the applications first."
            ),
        )),
    }
}

#[derive(Debug, Serialize)]
pub struct ApplicationsResponse {
    pub applications: Vec<ApplicationRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateApplicationRequest {
    pub project_id: Uuid,
    pub environment_id: Option<Uuid>,
    pub node_id: Option<Uuid>,
    pub name: String,
    pub build_strategy: BuildStrategy,
    pub git_repository: Option<String>,
    pub git_branch: Option<String>,
    pub github_connection_id: Option<Uuid>,
    pub github_repo_full_name: Option<String>,
    pub image: Option<String>,
    pub dockerfile_path: Option<String>,
    pub compose_path: Option<String>,
    pub healthcheck_path: Option<String>,
    pub container_port: Option<u16>,
}

pub async fn list_applications(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<ApplicationsResponse>, ApiErr> {
    let applications = state
        .repo
        .list_applications(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(ApplicationsResponse { applications }))
}

pub async fn create_application(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateApplicationRequest>,
) -> Result<(StatusCode, Json<ApplicationRecord>), ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    if body.name.trim().is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Application name is required",
        ));
    }

    let projects = state
        .repo
        .list_projects(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let Some(project) = projects.into_iter().find(|p| p.id == body.project_id) else {
        return Err(err_json(StatusCode::NOT_FOUND, "Project not found"));
    };

    let environment_id = body.environment_id.unwrap_or(project.default_environment_id);
    let slug = slugify(&body.name);
    let container_port = body.container_port.unwrap_or(3000).max(1);

    let app = state
        .repo
        .create_application(CreateApplicationInput {
            workspace_id: sess.workspace.id,
            project_id: project.id,
            environment_id,
            node_id: body.node_id,
            slug,
            name: body.name.trim().into(),
            build_strategy: body.build_strategy,
            git_repository: body.git_repository.filter(|s| !s.trim().is_empty()),
            git_branch: body
                .git_branch
                .filter(|s| !s.trim().is_empty())
                .or_else(|| Some("main".into())),
            github_connection_id: body.github_connection_id,
            github_repo_full_name: body.github_repo_full_name.filter(|s| !s.trim().is_empty()),
            image: body.image.filter(|s| !s.trim().is_empty()),
            dockerfile_path: body
                .dockerfile_path
                .filter(|s| !s.trim().is_empty())
                .or_else(|| Some("Dockerfile".into())),
            compose_path: body
                .compose_path
                .filter(|s| !s.trim().is_empty())
                .or_else(|| Some("docker-compose.yml".into())),
            inline_compose_yaml: None,
            inline_compose_files_json: None,
            compose_port_overrides_json: None,
            healthcheck_path: body
                .healthcheck_path
                .filter(|s| !s.trim().is_empty())
                .or_else(|| Some("/health".into())),
            container_port,
            webhook_secret: None,
        })
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok((StatusCode::CREATED, Json(app)))
}

pub async fn get_application(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ApplicationRecord>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    Ok(Json(app))
}

pub async fn delete_application(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let deleted = state
        .repo
        .delete_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Application not found"));
    }
    // Best-effort remove any orphaned per-app Tailscale sidecar and reconcile proxy routes.
    if let Some(app_record) = app {
        if let Some(node_id) = app_record.node_id {
            let _ = state
                .send_to_node(
                    node_id,
                    ServerMessage::AppTailscaleSidecar(
                        upberth_protocol::AppTailscaleSidecarCommand {
                            request_id: Uuid::new_v4(),
                            action: upberth_protocol::AppTailscaleSidecarAction::Remove {
                                application_id: app_id,
                                purge_state: true,
                            },
                        },
                    ),
                )
                .await;
            let _ = reconcile_app_routes(&state, &app_record, node_id).await;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
pub struct RotateWebhookResponse {
    pub webhook_url: String,
    pub secret: String,
}

pub async fn rotate_webhook_secret(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<RotateWebhookResponse>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let secret = generate_token("ub_wh");
    let aad = format!("{}:{}:webhook_secret", app.workspace_id, app.id);
    let (ciphertext, nonce) = state
        .secrets
        .encrypt(&secret, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state
        .repo
        .set_application_webhook_secret(
            sess.workspace.id,
            app.id,
            EncryptedSecret { ciphertext, nonce },
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let base = crate::domains::effective_public_url(&state, sess.workspace.id).await;
    Ok(Json(RotateWebhookResponse {
        webhook_url: format!("{base}/api/v1/webhooks/github/{}", app.id),
        secret,
    }))
}

#[derive(Debug, Deserialize)]
pub struct RevealQuery {
    #[serde(default)]
    pub reveal: bool,
}

#[derive(Debug, Serialize)]
pub struct EnvVarsResponse {
    pub env_vars: Vec<EnvVarPublic>,
}

#[derive(Debug, Deserialize)]
pub struct UpsertEnvRequest {
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub is_build_time: bool,
    #[serde(default = "default_true")]
    pub is_secret: bool,
}

fn default_true() -> bool {
    true
}

pub async fn list_env_vars(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    Query(query): Query<RevealQuery>,
    State(state): State<AppState>,
) -> Result<Json<EnvVarsResponse>, ApiErr> {
    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let rows = state
        .repo
        .list_env_vars(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let mut env_vars = Vec::with_capacity(rows.len());
    for row in rows {
        let value = if !row.is_secret || query.reveal {
            let aad = format!("{}:{}:{}", sess.workspace.id, app_id, row.key);
            Some(
                state
                    .secrets
                    .decrypt(&row.ciphertext, &row.nonce, &aad)
                    .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?,
            )
        } else {
            None
        };
        env_vars.push(EnvVarPublic {
            id: row.id,
            key: row.key,
            value,
            is_build_time: row.is_build_time,
            is_secret: row.is_secret,
            updated_at: row.updated_at,
        });
    }

    Ok(Json(EnvVarsResponse { env_vars }))
}

pub async fn upsert_env_var(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpsertEnvRequest>,
) -> Result<Json<EnvVarPublic>, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let key = body.key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Env key must contain only ASCII letters, digits, or underscores",
        ));
    }

    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let aad = format!("{}:{}:{}", sess.workspace.id, app_id, key);
    let (ciphertext, nonce) = state
        .secrets
        .encrypt(&body.value, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let row = state
        .repo
        .upsert_env_var(
            sess.workspace.id,
            app_id,
            key,
            EncryptedSecret { ciphertext, nonce },
            body.is_build_time,
            body.is_secret,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(EnvVarPublic {
        id: row.id,
        key: row.key,
        value: if row.is_secret {
            None
        } else {
            Some(body.value)
        },
        is_build_time: row.is_build_time,
        is_secret: row.is_secret,
        updated_at: row.updated_at,
    }))
}

#[derive(Debug, Deserialize)]
pub struct BulkUpsertEnvRequest {
    pub items: Vec<UpsertEnvRequest>,
}

pub async fn upsert_env_vars_bulk(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<BulkUpsertEnvRequest>,
) -> Result<Json<EnvVarsResponse>, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    const MAX_BULK_ITEMS: usize = 200;

    if body.items.is_empty() {
        return Ok(Json(EnvVarsResponse { env_vars: vec![] }));
    }
    if body.items.len() > MAX_BULK_ITEMS {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Cannot save more than {MAX_BULK_ITEMS} environment variables at once"),
        ));
    }

    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let mut seen = std::collections::HashSet::with_capacity(body.items.len());
    let mut encrypted = Vec::with_capacity(body.items.len());
    let mut plain_values = std::collections::HashMap::with_capacity(body.items.len());

    for item in body.items {
        let key = item.key.trim().to_owned();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                format!("Invalid env key '{key}': must contain only ASCII letters, digits, or underscores"),
            ));
        }
        if !seen.insert(key.clone()) {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                format!("Duplicate env key '{key}' in bulk request"),
            ));
        }
        let aad = format!("{}:{}:{}", sess.workspace.id, app_id, key);
        let (ciphertext, nonce) = state
            .secrets
            .encrypt(&item.value, &aad)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        plain_values.insert(key.clone(), item.value);
        encrypted.push((
            key,
            EncryptedSecret { ciphertext, nonce },
            item.is_build_time,
            item.is_secret,
        ));
    }

    let rows = state
        .repo
        .upsert_env_vars_bulk(sess.workspace.id, app_id, encrypted)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let env_vars = rows
        .into_iter()
        .map(|row| {
            let value = if row.is_secret {
                None
            } else {
                plain_values.remove(&row.key)
            };
            EnvVarPublic {
                id: row.id,
                key: row.key,
                value,
                is_build_time: row.is_build_time,
                is_secret: row.is_secret,
                updated_at: row.updated_at,
            }
        })
        .collect();

    Ok(Json(EnvVarsResponse { env_vars }))
}

pub async fn delete_env_var(
    AuthUser(sess): AuthUser,
    Path((app_id, key)): Path<(Uuid, String)>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let deleted = state
        .repo
        .delete_env_var(sess.workspace.id, app_id, &key)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Env variable not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
pub struct RoutesResponse {
    pub routes: Vec<RouteRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateRouteRequest {
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_path_prefix")]
    pub path_prefix: String,
    pub target_port: Option<u16>,
    pub compose_service: Option<String>,
    pub auto_https: Option<bool>,
    #[serde(default)]
    pub exposure_mode: RouteExposureMode,
    pub listen_port: Option<u16>,
    #[serde(default)]
    pub tailscale_funnel: bool,
    #[serde(default)]
    pub tailscale_protocol: TailscaleProtocol,
    #[serde(default)]
    pub force_override: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct UpdateRouteRequest {
    pub path_prefix: Option<String>,
    pub target_port: Option<u16>,
    pub compose_service: Option<String>,
    pub auto_https: Option<bool>,
    pub listen_port: Option<u16>,
    pub tailscale_funnel: Option<bool>,
    pub tailscale_protocol: Option<TailscaleProtocol>,
    #[serde(default)]
    pub force_override: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
}

fn normalize_ts_path(path_prefix: &str) -> String {
    let trimmed = path_prefix.trim();
    if trimmed.is_empty() || trimmed == "/" {
        "/".to_string()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

async fn get_node_tailscale_dns(state: &AppState, node_id: Option<Uuid>) -> Option<String> {
    let node_id = node_id?;
    let nodes = state.nodes.read().await;
    nodes
        .get(&node_id)
        .and_then(|n| n.metrics.as_ref())
        .and_then(|m| m.tailscale.as_ref())
        .and_then(|ts| ts.dns_name.as_deref())
        .map(|d| d.trim().trim_end_matches('.').to_lowercase())
        .filter(|d| !d.is_empty())
}

fn resolve_live_tailscale_host(route: &mut RouteRecord, node_dns: Option<&str>) {
    if route.exposure_mode != RouteExposureMode::Tailscale {
        return;
    }
    let Some(dns) = node_dns else {
        return;
    };
    let port = route.listen_port.unwrap_or(443);
    let stored_base = route.host.split(':').next().unwrap_or("").trim();
    if stored_base.is_empty() || stored_base == "tailscale" {
        route.host = if port == 443 || route.tailscale_protocol == TailscaleProtocol::Tcp {
            dns.to_string()
        } else {
            format!("{dns}:{port}")
        };
    }
}

async fn enrich_route_record(
    state: &AppState,
    route: &mut RouteRecord,
    node_dns: Option<&str>,
) {
    resolve_live_tailscale_host(route, node_dns);
    if let Some(st) = state.get_route_reconcile_state(route.id).await {
        route.reconcile_status = Some(st.status);
        route.reconcile_error = st.error;
    }
}

struct TailscaleConflictCheck<'a> {
    listen_port: u16,
    path_prefix: &'a str,
    tailscale_funnel: bool,
    tailscale_protocol: TailscaleProtocol,
    exclude_route_id: Option<Uuid>,
}

async fn validate_tailscale_route_conflicts(
    state: &AppState,
    workspace_id: Uuid,
    app: &ApplicationRecord,
    check: TailscaleConflictCheck<'_>,
) -> Result<(), ApiErr> {
    let norm_path = normalize_ts_path(check.path_prefix);
    let apps = state
        .repo
        .list_applications(workspace_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    for other_app in apps {
        let same_scope = match app.node_id {
            Some(node_id) => other_app.node_id == Some(node_id),
            None => other_app.id == app.id,
        };
        if !same_scope {
            continue;
        }
        let existing_routes = state
            .repo
            .list_routes(workspace_id, other_app.id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

        for existing in existing_routes {
            if Some(existing.id) == check.exclude_route_id
                || existing.exposure_mode != RouteExposureMode::Tailscale
            {
                continue;
            }
            let existing_port = existing.listen_port.unwrap_or(443);
            if existing_port != check.listen_port {
                continue;
            }

            if existing.tailscale_funnel != check.tailscale_funnel {
                let existing_scope = if existing.tailscale_funnel {
                    "Public Funnel"
                } else {
                    "Tailnet Private"
                };
                return Err(err_json(
                    StatusCode::CONFLICT,
                    format!(
                        "Port :{} already has a {existing_scope} route ({}). Tailscale Funnel applies to the entire port — use a separate port to avoid exposing private routes publicly.",
                        check.listen_port, other_app.name
                    ),
                ));
            }

            let is_tcp_conflict = existing.tailscale_protocol == TailscaleProtocol::Tcp
                || check.tailscale_protocol == TailscaleProtocol::Tcp;
            let existing_path = normalize_ts_path(&existing.path_prefix);
            if is_tcp_conflict || existing_path == norm_path {
                return Err(err_json(
                    StatusCode::CONFLICT,
                    format!(
                        "Tailscale port :{} ({}) is already in use by {}",
                        check.listen_port,
                        if is_tcp_conflict { "TCP" } else { &norm_path },
                        other_app.name
                    ),
                ));
            }
        }
    }

    Ok(())
}

fn default_path_prefix() -> String {
    "/".into()
}

pub async fn list_routes(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<RoutesResponse>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let node_dns = match app.as_ref().and_then(|a| a.node_id) {
        Some(node_id) => get_node_tailscale_dns(&state, Some(node_id)).await,
        None => None,
    };
    let mut routes = state
        .repo
        .list_routes(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    for route in &mut routes {
        enrich_route_record(&state, route, node_dns.as_deref()).await;
    }
    Ok(Json(RoutesResponse { routes }))
}

pub async fn create_route(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateRouteRequest>,
) -> Result<(StatusCode, Json<RouteRecord>), ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let exposure_mode = body.exposure_mode;
    let _domain_write = if exposure_mode == RouteExposureMode::Domain {
        Some(crate::service_domains::DOMAIN_WRITES.lock().await)
    } else {
        None
    };
    let trimmed_host = body.host.trim();
    let (resolved_host, resolved_auto_https, resolved_listen_port, resolved_tailscale_funnel) =
        match exposure_mode {
            RouteExposureMode::Domain => {
                if trimmed_host.is_empty() || !trimmed_host.contains('.') {
                    return Err(err_json(
                        StatusCode::BAD_REQUEST,
                        "Provide a valid domain name (e.g. app.example.com)",
                    ));
                }
                (
                    trimmed_host.to_lowercase(),
                    body.auto_https.unwrap_or(true),
                    None,
                    false,
                )
            }
            RouteExposureMode::LocalPort => {
                let port = match body.listen_port {
                    Some(p @ 1024..=65535) => p,
                    _ => {
                        return Err(err_json(
                            StatusCode::BAD_REQUEST,
                            "Provide a listen_port between 1024 and 65535 for local_port mode",
                        ));
                    }
                };
                let canonical_local_host = format!("local:{port}");
                if let Some(node_id) = app.node_id {
                    crate::ports::enforce_port_candidates(
                        &state,
                        &sess,
                        node_id,
                        &[crate::ports::NodePortCandidate {
                            port,
                            protocol: "tcp".into(),
                            host_ip: "0.0.0.0".into(),
                            label: Some(format!("LAN route for {}", app.name)),
                        }],
                        &crate::ports::PortExclusion::default(),
                        body.force_override,
                        body.override_reason.as_deref(),
                        "create_lan_route",
                    )
                    .await?;
                }
                let host = if trimmed_host.is_empty() {
                    canonical_local_host
                } else {
                    trimmed_host.to_lowercase()
                };
                (host, false, Some(port), false)
            }
            RouteExposureMode::LocalDomain => {
                if trimmed_host.is_empty() || trimmed_host.chars().any(char::is_whitespace) {
                    return Err(err_json(
                        StatusCode::BAD_REQUEST,
                        "Provide a valid local domain or hostname (e.g. app.192.168.1.10.nip.io or app.local)",
                    ));
                }
                if let Some(0) = body.listen_port {
                    return Err(err_json(
                        StatusCode::BAD_REQUEST,
                        "listen_port must be between 1 and 65535",
                    ));
                }
                (
                    trimmed_host.to_lowercase(),
                    body.auto_https.unwrap_or(false),
                    body.listen_port,
                    false,
                )
            }
            RouteExposureMode::Tailscale => {
                let listen_port = body.listen_port.unwrap_or(443);
                if listen_port == 0 {
                    return Err(err_json(
                        StatusCode::BAD_REQUEST,
                        "listen_port must be between 1 and 65535",
                    ));
                }
                if body.tailscale_funnel && !matches!(listen_port, 443 | 8443 | 10000) {
                    return Err(err_json(
                        StatusCode::BAD_REQUEST,
                        "Tailscale Funnel only supports ports 443, 8443, or 10000",
                    ));
                }
                let base_host = if !trimmed_host.is_empty() {
                    trimmed_host
                        .split(':')
                        .next()
                        .unwrap_or(trimmed_host)
                        .trim_end_matches('.')
                        .to_lowercase()
                } else {
                    let node_dns = if let Some(node_id) = app.node_id {
                        let nodes = state.nodes.read().await;
                        nodes
                            .get(&node_id)
                            .and_then(|n| n.metrics.as_ref())
                            .and_then(|m| m.tailscale.as_ref())
                            .and_then(|ts| ts.dns_name.as_deref())
                            .map(|d| d.trim().trim_end_matches('.').to_lowercase())
                            .filter(|d| !d.is_empty())
                    } else {
                        None
                    };
                    node_dns.unwrap_or_else(|| "tailscale".to_string())
                };
                let is_tcp = body.tailscale_protocol == TailscaleProtocol::Tcp;
                // Always include :port for TCP so multiple TCP routes on different ports
                // never collide with UNIQUE (host, path_prefix) or an HTTPS :443 '/' route.
                let host = if !is_tcp && listen_port == 443 {
                    base_host
                } else {
                    format!("{base_host}:{listen_port}")
                };
                (host, !is_tcp, Some(listen_port), body.tailscale_funnel)
            }
        };

    let resolved_path_prefix = if exposure_mode == RouteExposureMode::Tailscale
        && body.tailscale_protocol == TailscaleProtocol::Tcp
    {
        "/".to_string()
    } else {
        body.path_prefix.clone()
    };

    if exposure_mode == RouteExposureMode::Tailscale {
        validate_tailscale_route_conflicts(
            &state,
            sess.workspace.id,
            &app,
            TailscaleConflictCheck {
                listen_port: resolved_listen_port.unwrap_or(443),
                path_prefix: &resolved_path_prefix,
                tailscale_funnel: resolved_tailscale_funnel,
                tailscale_protocol: body.tailscale_protocol,
                exclude_route_id: None,
            },
        )
        .await?;
        if let (Some(node_id), Some(lp)) = (app.node_id, resolved_listen_port) {
            let bind_ip = state
                .nodes
                .read()
                .await
                .get(&node_id)
                .and_then(|n| n.metrics.as_ref())
                .and_then(|m| m.tailscale.as_ref())
                .and_then(|ts| ts.tailscale_ip.clone())
                .unwrap_or_else(|| "tailscale".into());
            crate::ports::enforce_port_candidates(
                &state,
                &sess,
                node_id,
                &[crate::ports::NodePortCandidate {
                    port: lp,
                    protocol: "tcp".into(),
                    host_ip: bind_ip,
                    label: Some(format!("Tailscale route for {}", app.name)),
                }],
                &crate::ports::PortExclusion {
                    skip_tailscale_routes: true,
                    ..Default::default()
                },
                body.force_override,
                body.override_reason.as_deref(),
                "create_tailscale_route",
            )
            .await?;
        }
    }

    let target_port = body.target_port.unwrap_or(app.container_port).max(1);
    if exposure_mode == RouteExposureMode::Domain
        && state.ops.list_service_domains(sess.workspace.id).await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .iter().any(|domain| domain.host == resolved_host)
    {
        return Err(err_json(StatusCode::CONFLICT, "This domain is assigned to a managed service"));
    }
    if app.build_strategy == BuildStrategy::Compose {
        let service = body
            .compose_service
            .as_deref()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Select a Compose service"))?;
        if !matches!(body.target_port, Some(1..=65535)) {
            return Err(err_json(StatusCode::BAD_REQUEST, "Enter an internal port from 1 to 65535"));
        }
        let Json(services) = crate::compose::detect_services(
            AuthUser(sess.clone()), Path(app_id), State(state.clone()),
            Query(crate::compose::ComposeServiceOptions::default()),
        ).await?;
        if !services.iter().any(|item| item.name == service) {
            return Err(err_json(StatusCode::BAD_REQUEST, "The selected Compose service was not detected"));
        }
    } else if body.compose_service.is_some() {
        return Err(err_json(StatusCode::BAD_REQUEST, "A service can only be selected for a Compose application"));
    }
    let resolved_ts_protocol = if exposure_mode == RouteExposureMode::Tailscale {
        body.tailscale_protocol
    } else {
        TailscaleProtocol::Https
    };
    let mut route = state
        .repo
        .create_route(
            sess.workspace.id,
            app_id,
            &resolved_host,
            &resolved_path_prefix,
            target_port,
            resolved_auto_https,
            body.compose_service,
            exposure_mode,
            resolved_listen_port,
            resolved_tailscale_funnel,
            resolved_ts_protocol,
        )
        .await
        .map_err(|e| err_json(StatusCode::CONFLICT, e))?;

    if let Some(node_id) = app.node_id {
        if let Err(err) = reconcile_app_routes_with_feedback(&state, &app, node_id, route.id).await
        {
            if route.reconcile_status.is_none() {
                route.reconcile_status = Some("error".into());
                route.reconcile_error = Some(err);
            }
        }
    }
    let node_dns = get_node_tailscale_dns(&state, app.node_id).await;
    enrich_route_record(&state, &mut route, node_dns.as_deref()).await;

    Ok((StatusCode::CREATED, Json(route)))
}

pub async fn update_route(
    AuthUser(sess): AuthUser,
    Path((app_id, route_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
    Json(body): Json<UpdateRouteRequest>,
) -> Result<Json<RouteRecord>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let existing = state
        .repo
        .get_route(sess.workspace.id, app_id, route_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Route not found"))?;

    let next_protocol = body.tailscale_protocol.unwrap_or(existing.tailscale_protocol);
    let next_funnel = body.tailscale_funnel.unwrap_or(existing.tailscale_funnel);
    let next_listen_port = match existing.exposure_mode {
        RouteExposureMode::Tailscale => Some(body.listen_port.or(existing.listen_port).unwrap_or(443)),
        RouteExposureMode::LocalPort => body.listen_port.or(existing.listen_port),
        _ => body.listen_port.or(existing.listen_port),
    };
    let next_path = if existing.exposure_mode == RouteExposureMode::Tailscale
        && next_protocol == TailscaleProtocol::Tcp
    {
        "/".to_string()
    } else {
        body.path_prefix
            .unwrap_or_else(|| existing.path_prefix.clone())
    };
    let next_target_port = body.target_port.unwrap_or(existing.target_port).max(1);
    let next_compose_service = body.compose_service.or(existing.compose_service.clone());
    let mut next_auto_https = body.auto_https.unwrap_or(existing.auto_https);
    let mut next_host = existing.host.clone();

    if existing.exposure_mode == RouteExposureMode::LocalPort {
        if let Some(lp) = next_listen_port {
            if !(1024..=65535).contains(&lp) {
                return Err(err_json(
                    StatusCode::BAD_REQUEST,
                    "listen_port must be between 1024 and 65535",
                ));
            }
            if let Some(node_id) = app.node_id {
                crate::ports::enforce_port_candidates(
                    &state,
                    &sess,
                    node_id,
                    &[crate::ports::NodePortCandidate {
                        port: lp,
                        protocol: "tcp".into(),
                        host_ip: "0.0.0.0".into(),
                        label: Some(format!("LAN route for {}", app.name)),
                    }],
                    &crate::ports::PortExclusion {
                        route_id: Some(route_id),
                        ..Default::default()
                    },
                    body.force_override,
                    body.override_reason.as_deref(),
                    "update_lan_route",
                )
                .await?;
            }
            next_host = format!("local:{lp}");
        }
    }

    if existing.exposure_mode == RouteExposureMode::Tailscale {
        let listen_port = next_listen_port.unwrap_or(443);
        if listen_port == 0 {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "listen_port must be between 1 and 65535",
            ));
        }
        if next_funnel && !matches!(listen_port, 443 | 8443 | 10000) {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "Tailscale Funnel only supports ports 443, 8443, or 10000",
            ));
        }
        validate_tailscale_route_conflicts(
            &state,
            sess.workspace.id,
            &app,
            TailscaleConflictCheck {
                listen_port,
                path_prefix: &next_path,
                tailscale_funnel: next_funnel,
                tailscale_protocol: next_protocol,
                exclude_route_id: Some(route_id),
            },
        )
        .await?;
        if let Some(node_id) = app.node_id {
            let bind_ip = state
                .nodes
                .read()
                .await
                .get(&node_id)
                .and_then(|n| n.metrics.as_ref())
                .and_then(|m| m.tailscale.as_ref())
                .and_then(|ts| ts.tailscale_ip.clone())
                .unwrap_or_else(|| "tailscale".into());
            crate::ports::enforce_port_candidates(
                &state,
                &sess,
                node_id,
                &[crate::ports::NodePortCandidate {
                    port: listen_port,
                    protocol: "tcp".into(),
                    host_ip: bind_ip,
                    label: Some(format!("Tailscale route for {}", app.name)),
                }],
                &crate::ports::PortExclusion {
                    route_id: Some(route_id),
                    skip_tailscale_routes: true,
                    ..Default::default()
                },
                body.force_override,
                body.override_reason.as_deref(),
                "update_tailscale_route",
            )
            .await?;
        }

        let node_dns = get_node_tailscale_dns(&state, app.node_id).await;
        let stored_base = existing
            .host
            .split(':')
            .next()
            .unwrap_or("tailscale")
            .trim()
            .trim_end_matches('.');
        let base_host = if stored_base.is_empty() || stored_base == "tailscale" {
            node_dns.unwrap_or_else(|| "tailscale".to_string())
        } else {
            stored_base.to_lowercase()
        };
        let is_tcp = next_protocol == TailscaleProtocol::Tcp;
        next_host = if !is_tcp && listen_port == 443 {
            base_host
        } else {
            format!("{base_host}:{listen_port}")
        };
        next_auto_https = !is_tcp;
    }

    let mut route = state
        .repo
        .update_route(
            sess.workspace.id,
            app_id,
            route_id,
            &next_host,
            &next_path,
            next_target_port,
            next_auto_https,
            next_compose_service,
            next_listen_port,
            next_funnel,
            next_protocol,
        )
        .await
        .map_err(|e| err_json(StatusCode::CONFLICT, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Route not found"))?;

    if let Some(node_id) = app.node_id {
        if let Err(err) = reconcile_app_routes_with_feedback(&state, &app, node_id, route.id).await
        {
            if route.reconcile_status.is_none() {
                route.reconcile_status = Some("error".into());
                route.reconcile_error = Some(err);
            }
        }
    }
    let node_dns = get_node_tailscale_dns(&state, app.node_id).await;
    enrich_route_record(&state, &mut route, node_dns.as_deref()).await;

    Ok(Json(route))
}

pub async fn delete_route(
    AuthUser(sess): AuthUser,
    Path((app_id, route_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let deleted = state
        .repo
        .delete_route(sess.workspace.id, app_id, route_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Route not found"));
    }
    state.clear_route_reconcile_state(route_id).await;

    if let Some(node_id) = app.node_id {
        let _ = reconcile_app_routes(&state, &app, node_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, Default)]
pub struct TriggerDeployRequest {
    pub commit_sha: Option<String>,
    pub commit_message: Option<String>,
    #[serde(default)]
    pub no_cache: bool,
}

#[derive(Debug, Serialize)]
pub struct DeploymentsResponse {
    pub deployments: Vec<DeploymentRecord>,
}

pub async fn trigger_deploy(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    body: Option<Json<TriggerDeployRequest>>,
) -> Result<(StatusCode, Json<DeploymentRecord>), ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let req = body.map(|b| b.0).unwrap_or_default();
    let deployment = dispatch_application_deploy(
        &state,
        &app,
        DeployDispatchOptions {
            triggered_by: Some(sess.user.id),
            commit_sha: req.commit_sha,
            commit_message: req.commit_message,
            rollback_from_id: None,
            preview_pr_number: None,
            preview_branch: None,
            preview_domain: None,
            no_cache: req.no_cache,
        },
    )
    .await?;

    Ok((StatusCode::ACCEPTED, Json(deployment)))
}

#[derive(Debug, Deserialize)]
pub struct ListDeploymentsQuery {
    pub limit: Option<i64>,
}

pub async fn list_workspace_deployments(
    AuthUser(sess): AuthUser,
    Query(query): Query<ListDeploymentsQuery>,
    State(state): State<AppState>,
) -> Result<Json<DeploymentsResponse>, ApiErr> {
    let limit = query.limit.unwrap_or(10);
    let deployments = state
        .repo
        .list_recent_deployments(sess.workspace.id, limit)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(DeploymentsResponse { deployments }))
}

pub async fn list_deployments(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<DeploymentsResponse>, ApiErr> {
    let deployments = state
        .repo
        .list_deployments(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(DeploymentsResponse { deployments }))
}

#[derive(Debug, Deserialize)]
pub struct DeploymentHistoryQuery {
    limit: Option<i64>,
    cursor: Option<String>,
    project_id: Option<Uuid>,
    application_id: Option<Uuid>,
    environment_id: Option<Uuid>,
    status: Option<DeploymentPhase>,
    from: Option<DateTime<Utc>>,
    until: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct DeploymentHistoryResponse {
    deployments: Vec<DeploymentRecord>,
    next_cursor: Option<String>,
}

fn public_release(mut release: DeploymentRecord) -> DeploymentRecord {
    release.config_snapshot = None;
    release.env_keys.clear();
    release
}

pub async fn deployment_history(
    AuthUser(sess): AuthUser,
    Query(query): Query<DeploymentHistoryQuery>,
    State(state): State<AppState>,
) -> Result<Json<DeploymentHistoryResponse>, ApiErr> {
    let before = query.cursor.as_deref().map(|cursor| {
        let (time, id) = cursor.split_once('/').ok_or(())?;
        Ok::<_, ()>((
            time.parse::<DateTime<Utc>>().map_err(|_| ())?,
            id.parse::<Uuid>().map_err(|_| ())?,
        ))
    }).transpose().map_err(|()| err_json(StatusCode::BAD_REQUEST, "Invalid deployment cursor"))?;
    let limit = query.limit.unwrap_or(25).clamp(1, 50);
    let mut deployments = state.repo.list_deployment_history(sess.workspace.id, &DeploymentHistoryFilter {
        limit,
        before,
        project_id: query.project_id,
        application_id: query.application_id,
        environment_id: query.environment_id,
        status: query.status,
        from: query.from,
        until: query.until,
    }).await.map_err(|error| err_json(StatusCode::INTERNAL_SERVER_ERROR, error))?;
    let has_more = deployments.len() > limit as usize;
    deployments.truncate(limit as usize);
    let next_cursor = deployments.last().filter(|_| has_more)
        .map(|dep| format!("{}/{}", dep.created_at.to_rfc3339(), dep.id));
    Ok(Json(DeploymentHistoryResponse {
        deployments: deployments.into_iter().map(public_release).collect(),
        next_cursor,
    }))
}

pub async fn deployment_detail(
    AuthUser(sess): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<DeploymentRecord>, ApiErr> {
    let release = state.repo.get_deployment(sess.workspace.id, id).await
        .map_err(|error| err_json(StatusCode::INTERNAL_SERVER_ERROR, error))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Deployment not found"))?;
    Ok(Json(public_release(release)))
}

#[derive(Debug, Serialize)]
pub struct DeploymentLogsResponse {
    pub logs: Vec<DeploymentLogRecord>,
}

pub async fn get_deployment_logs(
    AuthUser(sess): AuthUser,
    Path(deployment_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<DeploymentLogsResponse>, ApiErr> {
    let _dep = state
        .repo
        .get_deployment(sess.workspace.id, deployment_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Deployment not found"))?;

    let logs = state
        .repo
        .list_deployment_logs(deployment_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(DeploymentLogsResponse { logs }))
}

pub async fn stream_deployment_logs(
    AuthUser(sess): AuthUser,
    Path(deployment_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiErr> {
    let _dep = state
        .repo
        .get_deployment(sess.workspace.id, deployment_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Deployment not found"))?;

    let rx = state.subscribe_deploy_logs(deployment_id).await;
    let history = state
        .repo
        .list_deployment_logs(deployment_id)
        .await
        .unwrap_or_default();

    let history_sequences: HashSet<_> = history.iter().map(|entry| entry.sequence).collect();
    let history_stream = stream::iter(history.into_iter().map(|entry| {
        let payload = serde_json::to_string(&entry).unwrap_or_default();
        Ok(Event::default().event("log").data(payload))
    }));

    let live_stream = BroadcastStream::new(rx).filter_map(move |item| {
        ready(match item {
            Ok(chunk) if !history_sequences.contains(&chunk.sequence) => {
                let payload = serde_json::to_string(&chunk).unwrap_or_default();
                Some(Ok(Event::default().event("log").data(payload)))
            }
            _ => None,
        })
    });

    Ok(Sse::new(history_stream.chain(live_stream)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    ))
}

pub async fn stream_events(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let workspace_id = sess.workspace.id;
    let rx = state.subscribe_events();
    let live_stream = BroadcastStream::new(rx).filter_map(move |item| {
        ready(match item {
            Ok(ev) if ev.workspace_id.is_none() || ev.workspace_id == Some(workspace_id) => {
                let payload = serde_json::to_string(&ev).unwrap_or_default();
                Some(Ok(Event::default().event("state_changed").data(payload)))
            }
            Ok(_) => None,
            Err(tokio_stream::wrappers::errors::BroadcastStreamRecvError::Lagged(_)) => {
                let ev = crate::state::LiveEvent {
                    topic: "all".into(),
                    workspace_id: Some(workspace_id),
                    node_id: None,
                    resource_id: None,
                    at: Utc::now(),
                };
                let payload = serde_json::to_string(&ev).unwrap_or_default();
                Some(Ok(Event::default().event("state_changed").data(payload)))
            }
        })
    });

    let initial_comment = stream::once(ready(Ok(Event::default().comment("connected"))));

    Sse::new(initial_comment.chain(live_stream)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    )
}

#[derive(Debug, Deserialize)]
struct GithubPushPayload {
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    after: Option<String>,
    head_commit: Option<GithubCommit>,
    #[serde(default)]
    commits: Vec<GithubPushCommitFiles>,
}

#[derive(Debug, Deserialize)]
struct GithubPushCommitFiles {
    #[serde(default)]
    added: Vec<String>,
    #[serde(default)]
    modified: Vec<String>,
    #[serde(default)]
    removed: Vec<String>,
}

/// Returns `true` when at least one changed file matches any configured monorepo watch path.
/// Fails open (returns `true`) when `watch_paths` is empty or the webhook omitted commit file lists.
pub(crate) fn matches_watch_paths(watch_paths: &[String], changed_files: &[String]) -> bool {
    if watch_paths.is_empty() || changed_files.is_empty() {
        return true;
    }
    for file in changed_files {
        let norm_file = file.trim().trim_start_matches("./").trim_start_matches('/');
        for raw_pat in watch_paths {
            let pat = raw_pat
                .trim()
                .trim_start_matches("./")
                .trim_start_matches('/');
            if pat.is_empty() {
                continue;
            }
            if let Some(prefix) = pat.strip_suffix("/**") {
                if norm_file == prefix || norm_file.starts_with(&format!("{prefix}/")) {
                    return true;
                }
            } else if let Some(prefix) = pat.strip_suffix("/*") {
                if norm_file
                    .strip_prefix(&format!("{prefix}/"))
                    .is_some_and(|rest| !rest.contains('/'))
                {
                    return true;
                }
            } else if let Some(suffix) = pat.strip_prefix('*') {
                if norm_file.ends_with(suffix) {
                    return true;
                }
            } else if norm_file == pat
                || norm_file.starts_with(&format!("{}/", pat.trim_end_matches('/')))
            {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Deserialize)]
struct GithubCommit {
    id: Option<String>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GithubPrPayload {
    action: Option<String>,
    number: Option<i32>,
    pull_request: Option<GithubPullRequest>,
}

#[derive(Debug, Deserialize)]
struct GithubPullRequest {
    title: Option<String>,
    head: Option<GithubPrHead>,
}

#[derive(Debug, Deserialize)]
struct GithubPrHead {
    #[serde(rename = "ref")]
    branch: Option<String>,
    sha: Option<String>,
}

pub struct DeployDispatchOptions {
    pub triggered_by: Option<Uuid>,
    pub commit_sha: Option<String>,
    pub commit_message: Option<String>,
    pub rollback_from_id: Option<Uuid>,
    pub preview_pr_number: Option<i32>,
    pub preview_branch: Option<String>,
    pub preview_domain: Option<String>,
    pub no_cache: bool,
}

pub async fn github_webhook(
    Path(app_id): Path<Uuid>,
    headers: HeaderMap,
    State(state): State<AppState>,
    body: Bytes,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiErr> {
    let Some((app, encrypted_secret)) = state
        .repo
        .get_application_for_webhook(app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    else {
        return Err(err_json(StatusCode::NOT_FOUND, "Application not found"));
    };

    let Some(secret_rec) = encrypted_secret else {
        return Err(err_json(
            StatusCode::PRECONDITION_FAILED,
            "Webhook secret is not configured for this application",
        ));
    };

    let aad = format!("{}:{}:webhook_secret", app.workspace_id, app.id);
    let secret = state
        .secrets
        .decrypt(&secret_rec.ciphertext, &secret_rec.nonce, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let sig = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !verify_github_signature(&secret, &body, sig) {
        return Err(err_json(
            StatusCode::UNAUTHORIZED,
            "Invalid GitHub webhook signature",
        ));
    }

    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("push");
    if event == "ping" {
        return Ok((StatusCode::OK, Json(serde_json::json!({ "ok": true, "event": "ping" }))));
    }

    if matches!(event, "push" | "pull_request") {
        if let Some(connection_id) = app
            .github_connection_id
            .filter(|_| app.github_repo_full_name.is_some())
        {
            let connection = state
                .github
                .get(app.workspace_id, connection_id)
                .await
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            if connection.is_some_and(|connection| connection.automatic_webhook()) {
                return Ok((
                    StatusCode::ACCEPTED,
                    Json(serde_json::json!({ "ignored": true, "reason": "managed_by_github_app" })),
                ));
            }
        }
    }

    if event == "pull_request" {
        return handle_github_pull_request(&state, &app, &body).await;
    }

    if event != "push" {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "ignored": true, "event": event })),
        ));
    }

    let payload: GithubPushPayload = serde_json::from_slice(&body)
        .map_err(|_| err_json(StatusCode::BAD_REQUEST, "Invalid GitHub push JSON"))?;

    let tracked_branch = app.git_branch.as_deref().unwrap_or("main");
    let expected_ref = format!("refs/heads/{tracked_branch}");
    if payload.git_ref.as_deref() != Some(expected_ref.as_str()) {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({
                "ignored": true,
                "reason": "branch_mismatch",
                "expected": expected_ref
            })),
        ));
    }

    let changed_files: Vec<String> = payload
        .commits
        .into_iter()
        .flat_map(|c| c.added.into_iter().chain(c.modified).chain(c.removed))
        .collect();
    if !matches_watch_paths(&app.watch_paths, &changed_files) {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({
                "ignored": true,
                "reason": "watch_paths_not_matched",
                "watch_paths": app.watch_paths,
            })),
        ));
    }

    let commit_sha = payload
        .head_commit
        .as_ref()
        .and_then(|c| c.id.clone())
        .or(payload.after);
    let commit_message = payload.head_commit.and_then(|c| c.message);

    let deployment = dispatch_application_deploy(
        &state,
        &app,
        DeployDispatchOptions {
            triggered_by: None,
            commit_sha,
            commit_message,
            rollback_from_id: None,
            preview_pr_number: None,
            preview_branch: None,
            preview_domain: None,
            no_cache: false,
        },
    )
    .await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "deployment_id": deployment.id,
            "status": deployment.status,
        })),
    ))
}

pub(crate) async fn handle_github_pull_request(
    state: &AppState,
    app: &ApplicationRecord,
    body: &[u8],
) -> Result<(StatusCode, Json<serde_json::Value>), ApiErr> {
    if !app.pr_previews_enabled {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "ignored": true, "reason": "pr_previews_disabled" })),
        ));
    }
    let pr: GithubPrPayload = serde_json::from_slice(body)
        .map_err(|_| err_json(StatusCode::BAD_REQUEST, "Invalid GitHub pull_request JSON"))?;
    let action = pr.action.as_deref().unwrap_or("");
    let Some(pr_number) = pr.number else {
        return Err(err_json(StatusCode::BAD_REQUEST, "Missing PR number"));
    };

    if action == "closed" {
        if let Ok(Some(closed)) = state.repo.close_preview_deployment(app.id, pr_number).await {
            if let (Some(node_id), Some(container_name)) = (app.node_id, closed.container_name) {
                let _ = state
                    .send_to_node(
                        node_id,
                        ServerMessage::ContainerAction(ContainerActionCommand {
                            request_id: Uuid::new_v4(),
                            container_name,
                            action: ContainerActionKind::Stop,
                        }),
                    )
                    .await;
            }
        }
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "preview_closed": true, "pr_number": pr_number })),
        ));
    }

    if !matches!(action, "opened" | "synchronize" | "reopened") {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "ignored": true, "action": action })),
        ));
    }

    let head = pr.pull_request.as_ref().and_then(|p| p.head.as_ref());
    let branch = head
        .and_then(|h| h.branch.clone())
        .unwrap_or_else(|| format!("pr-{pr_number}"));
    let commit_sha = head.and_then(|h| h.sha.clone());
    let title = pr
        .pull_request
        .and_then(|p| p.title)
        .unwrap_or_else(|| format!("PR #{pr_number}"));
    let base_domain = app
        .preview_base_domain
        .as_deref()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or("preview.local");
    let domain = format!("pr-{pr_number}.{}.{base_domain}", app.slug);

    let deployment = dispatch_application_deploy(
        state,
        app,
        DeployDispatchOptions {
            triggered_by: None,
            commit_sha,
            commit_message: Some(format!("PR #{pr_number}: {title}")),
            rollback_from_id: None,
            preview_pr_number: Some(pr_number),
            preview_branch: Some(branch.clone()),
            preview_domain: Some(domain.clone()),
            no_cache: false,
        },
    )
    .await?;

    let _ = state
        .repo
        .upsert_preview_deployment(
            app.workspace_id,
            app.id,
            pr_number,
            &branch,
            &domain,
            deployment.id,
        )
        .await;

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "deployment_id": deployment.id,
            "preview_domain": domain,
            "pr_number": pr_number,
        })),
    ))
}

pub async fn dispatch_application_deploy(
    state: &AppState,
    app: &ApplicationRecord,
    opts: DeployDispatchOptions,
) -> Result<DeploymentRecord, ApiErr> {
    let (config_snapshot, env_keys) = crate::phase2::build_config_snapshot(state, app)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let previous_container_name = if opts.preview_pr_number.is_none() {
        match app.active_deployment_id {
            Some(prev_id) => state
                .repo
                .get_deployment(app.workspace_id, prev_id)
                .await
                .ok()
                .flatten()
                .and_then(|d| d.container_name),
            None => None,
        }
    } else {
        None
    };

    let deployment = state
        .repo
        .create_deployment(
            app.workspace_id,
            app.id,
            app.node_id,
            opts.triggered_by,
            opts.commit_sha,
            opts.commit_message,
            Some(config_snapshot),
            env_keys,
            opts.rollback_from_id,
            opts.preview_pr_number,
            opts.preview_domain.clone(),
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let mut build_env = BTreeMap::new();
    let mut runtime_env = BTreeMap::new();

    // 1. Project-wide shared env (lowest precedence)
    // 2. Environment-scoped shared env (overrides project-wide)
    let shared_rows = state
        .repo
        .list_shared_env_vars(app.workspace_id, app.project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    for pass_env in [None, Some(app.environment_id)] {
        for row in shared_rows.iter().filter(|r| r.environment_id == pass_env) {
            let aad = crate::registries::shared_env_aad(
                app.workspace_id,
                app.project_id,
                row.environment_id,
                &row.key,
            );
            let value = state
                .secrets
                .decrypt(&row.ciphertext, &row.nonce, &aad)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            if row.is_build_time {
                build_env.insert(row.key.clone(), value.clone());
            }
            runtime_env.insert(row.key.clone(), value);
        }
    }

    // 3. Application-level env (overrides shared env)
    let env_rows = state
        .repo
        .list_env_vars(app.workspace_id, app.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    for row in env_rows {
        let aad = format!("{}:{}:{}", app.workspace_id, app.id, row.key);
        let value = state
            .secrets
            .decrypt(&row.ciphertext, &row.nonce, &aad)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        if row.is_build_time {
            build_env.insert(row.key.clone(), value.clone());
        }
        runtime_env.insert(row.key, value);
    }

    let primary_network = docker_network_name(app.workspace_id, Some(app.project_id));
    let mut extra_networks: Vec<String> = Vec::new();
    let service_links = state
        .ops
        .list_service_links(app.workspace_id, app.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    for link in service_links {
        let svc_net = docker_network_name(app.workspace_id, link.service_project_id);
        if svc_net != primary_network && !extra_networks.contains(&svc_net) {
            extra_networks.push(svc_net);
        }
        if runtime_env.contains_key(&link.env_var_key) {
            continue;
        }
        if let Ok(Some(svc)) = state
            .ops
            .get_service_with_secrets(app.workspace_id, link.service_id)
            .await
        {
            let cred_aad = format!("{}:{}:svc_cred", app.workspace_id, svc.record.id);
            if let Ok(password) = state.secrets.decrypt(
                &svc.credentials.ciphertext,
                &svc.credentials.nonce,
                &cred_aad,
            ) {
                let (_, internal_uri) = crate::phase3::build_service_uris(
                    svc.record.kind,
                    &svc.record.username,
                    &password,
                    svc.record.host_port,
                    &svc.record.database_name,
                    &svc.record.container_name,
                );
                runtime_env.insert(link.env_var_key, internal_uri);
            }
        }
    }

    let volumes: Vec<VolumeMountSpec> = state
        .repo
        .list_application_volumes(app.workspace_id, app.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .into_iter()
        .map(|v| VolumeMountSpec {
            id: v.id,
            kind: v.kind,
            name: v.name,
            host_path: v.host_path,
            mount_path: v.mount_path,
            file_content: v.file_content,
            read_only: v.read_only,
        })
        .collect();

    let resource_limits = {
        let limits = ResourceLimits {
            memory_limit_mb: app.memory_limit_mb.and_then(|v| u64::try_from(v).ok()),
            cpu_limit: app.cpu_limit,
            pids_limit: app.pids_limit.and_then(|v| u32::try_from(v).ok()),
        };
        if limits.is_empty() {
            None
        } else {
            Some(limits)
        }
    };

    let compose_project = if app.build_strategy == BuildStrategy::Compose {
        let mut project = if opts.preview_pr_number.is_none() {
            crate::compose::active_project(state, app).await
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
                .filter(|(node, _)| Some(*node) == app.node_id)
                .map(|(_, project)| project)
        } else {
            None
        }.unwrap_or_else(|| upberth_protocol::ComposeProject {
            name: crate::compose::default_project_name(app, opts.preview_pr_number),
            legacy_deployments: None,
        });
        if let Some(ids) = &mut project.legacy_deployments {
            ids.push(deployment.id);
        }
        Some(project)
    } else {
        None
    };
    let preview_pr_number = opts.preview_pr_number.and_then(|number| u32::try_from(number).ok());
    let container_name = deployment_container_name(&app.slug, deployment.id, preview_pr_number);
    let mut routes = if let Some(node) = app.node_id {
        let deploying = opts.preview_pr_number.is_none().then(|| {
            let runtime = match &compose_project {
                Some(project) => DeployingRuntime::Compose(project),
                None => DeployingRuntime::Container(&container_name),
            };
            (app.id, runtime)
        });
        build_node_caddy_routes_for_deploy(state, app.workspace_id, node, deploying)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    } else {
        Vec::new()
    };
    if let Some(preview_host) = opts.preview_domain.clone() {
        routes.push(CaddyRouteSpec {
            route_id: deployment.id,
            host: preview_host,
            path_prefix: "/".into(),
            upstream: format!("127.0.0.1:{}", app.container_port),
            auto_https: true,
            compose_target: None,
            container_target: compose_project.is_none().then(|| ContainerRouteTarget {
                application_id: app.id,
                container_name: container_name.clone(),
                port: app.container_port,
            }),
            service_bucket: None,
            exposure_mode: RouteExposureMode::Domain,
            listen_port: None,
            tailscale_funnel: false,
            tailscale_protocol: TailscaleProtocol::Https,
        });
    }

    let Some(node_id) = app.node_id else {
        let _ = state
            .repo
            .update_deployment_status(deployment.id, DeploymentPhase::Failed, None, None)
            .await;
        state
            .publish_deploy_log(DeployLogChunk {
                deployment_id: deployment.id,
                sequence: 1,
                stream: LogStream::System,
                line: "Deployment failed: no target node is assigned to this application.".into(),
                timestamp: Utc::now(),
            })
            .await;
        let updated = state
            .repo
            .get_deployment(app.workspace_id, deployment.id)
            .await
            .ok()
            .flatten()
            .unwrap_or(deployment);
        return Ok(updated);
    };

    let is_inline_compose = app.inline_compose_yaml.is_some();
    let git_token = if app.build_strategy != BuildStrategy::PrebuiltImage && !is_inline_compose {
        if let Some(conn_id) = app.github_connection_id {
            match crate::github::resolve_github_access_token(state, app.workspace_id, conn_id).await
            {
                Ok((_conn, token)) => Some(token),
                Err(err) => {
                    state
                        .publish_deploy_log(DeployLogChunk {
                            deployment_id: deployment.id,
                            sequence: 1,
                            stream: LogStream::System,
                            line: format!(
                                "Warning: could not mint GitHub token for private clone ({err}); falling back to unauthenticated clone."
                            ),
                            timestamp: Utc::now(),
                        })
                        .await;
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    let registry_auth = if app.build_strategy == BuildStrategy::PrebuiltImage {
        if let Some(reg_id) = app.registry_id {
            match state
                .repo
                .get_registry_with_secret(app.workspace_id, reg_id)
                .await
            {
                Ok(Some(reg)) => {
                    let aad = format!("{}:{}:registry_secret", app.workspace_id, reg.public.id);
                    match state
                        .secrets
                        .decrypt(&reg.secret.ciphertext, &reg.secret.nonce, &aad)
                    {
                        Ok(password) => Some(upberth_protocol::RegistryAuthSpec {
                            server: reg.public.server,
                            username: reg.public.username,
                            password,
                        }),
                        Err(_) => None,
                    }
                }
                _ => None,
            }
        } else {
            None
        }
    } else {
        None
    };

    let ssh_private_key = if app.build_strategy != BuildStrategy::PrebuiltImage && !is_inline_compose {
        if let Some(key_id) = app.git_deploy_key_id {
            crate::phase5_git::decrypt_deploy_key(state, app.workspace_id, key_id).await
        } else {
            None
        }
    } else {
        None
    };

    let inline_compose_files: Vec<upberth_protocol::InlineComposeFile> = app
        .inline_compose_files_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();

    let compose_overrides =
        crate::ports::parse_saved_compose_overrides(app.compose_port_overrides_json.as_deref());
    let mut effective_inline_compose = app.inline_compose_yaml.clone();
    let mut compose_override_yaml: Option<String> = None;

    if app.build_strategy == BuildStrategy::Compose {
        let env_map = crate::ports::load_app_env_map(state, app.workspace_id, app.id).await;
        if let Some(ref inline_yaml) = app.inline_compose_yaml {
            let parsed = crate::ports::parse_compose_published_ports(
                inline_yaml,
                &env_map,
                &compose_overrides,
            )
            .unwrap_or_default();
            let candidates: Vec<crate::ports::NodePortCandidate> = parsed
                .into_iter()
                .filter_map(|p| {
                    p.effective_host_port.map(|hp| crate::ports::NodePortCandidate {
                        port: hp,
                        protocol: p.protocol,
                        host_ip: p.host_ip.unwrap_or_else(|| "0.0.0.0".into()),
                        label: Some(p.service),
                    })
                })
                .collect();
            if !candidates.is_empty() {
                let reg = crate::ports::build_node_port_registry(
                    state,
                    app.workspace_id,
                    node_id,
                    "owner",
                )
                .await
                .ok();
                if let Some(r) = reg {
                    let exclude = if opts.preview_pr_number.is_some() {
                        crate::ports::PortExclusion {
                            compose_project: compose_project.as_ref().map(|p| p.name.clone()),
                            ..Default::default()
                        }
                    } else {
                        crate::ports::PortExclusion {
                            application_id: Some(app.id),
                            compose_project: compose_project.as_ref().map(|p| p.name.clone()),
                            ..Default::default()
                        }
                    };
                    let (conflicts, suggestions) = crate::ports::check_candidates_against_registry(
                        &r.response.entries,
                        &candidates,
                        &exclude,
                    );
                    if !conflicts.is_empty() {
                        let extra_hint = if opts.preview_pr_number.is_some() {
                            " (PR previews with fixed host ports conflict with production; consider using a domain route instead.)"
                        } else {
                            ""
                        };
                        let msg = format!("{}{extra_hint}", conflicts[0].message);
                        let _ = state
                            .repo
                            .update_deployment_status(
                                deployment.id,
                                DeploymentPhase::Failed,
                                None,
                                None,
                            )
                            .await;
                        state
                            .publish_deploy_log(DeployLogChunk {
                                deployment_id: deployment.id,
                                sequence: 1,
                                stream: LogStream::Stderr,
                                line: format!("Deployment blocked: {msg}"),
                                timestamp: Utc::now(),
                            })
                            .await;
                        return Err((
                            StatusCode::CONFLICT,
                            Json(serde_json::json!({
                                "error": msg,
                                "code": "port_conflict",
                                "conflicts": conflicts,
                                "suggestions": suggestions,
                            })),
                        ));
                    }
                }
            }
            if !compose_overrides.is_empty() {
                if let Ok(rewritten) = crate::ports::apply_compose_port_overrides_to_yaml(
                    inline_yaml,
                    &env_map,
                    &compose_overrides,
                ) {
                    effective_inline_compose = Some(rewritten);
                }
            }
        } else if !compose_overrides.is_empty() {
            let mut by_svc: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for ov in &compose_overrides {
                let proto_suffix = if ov.protocol.eq_ignore_ascii_case("udp") { "/udp" } else { "" };
                let spec = match ov.host_ip.as_deref().filter(|s| !s.is_empty() && *s != "0.0.0.0") {
                    Some(ip) if ip.contains(':') => format!("[{ip}]:{}:{}{proto_suffix}", ov.host_port, ov.container_port),
                    Some(ip) => format!("{ip}:{}:{}{proto_suffix}", ov.host_port, ov.container_port),
                    None => format!("{}:{}{proto_suffix}", ov.host_port, ov.container_port),
                };
                by_svc.entry(ov.service.clone()).or_default().push(spec);
            }
            let mut yaml_out = String::from("services:\n");
            for (svc, ports) in by_svc {
                yaml_out.push_str(&format!("  {svc}:\n    ports: !override\n"));
                for p in ports {
                    yaml_out.push_str(&format!("      - \"{p}\"\n"));
                }
            }
            compose_override_yaml = Some(yaml_out);
        }
    }

    let cmd = ServerMessage::Deploy(Box::new(DeployCommand {
        deployment_id: deployment.id,
        application_id: app.id,
        app_slug: app.slug.clone(),
        strategy: app.build_strategy,
        git_url: app.git_repository.clone(),
        git_ref: opts.preview_branch.or_else(|| app.git_branch.clone()),
        git_token,
        image: app.image.clone(),
        dockerfile_path: app.dockerfile_path.clone(),
        compose_path: app.compose_path.clone(),
        inline_compose: effective_inline_compose,
        inline_compose_files,
        compose_override_yaml,
        base_dir: app.base_dir.clone(),
        compose_project,
        healthcheck_path: app.healthcheck_path.clone(),
        container_port: app.container_port,
        build_env,
        runtime_env,
        routes,
        tls_certs: crate::domains::build_workspace_tls_certs(state, app.workspace_id).await,
        previous_container_name,
        preview_pr_number,
        no_cache: opts.no_cache,
        volumes,
        resource_limits,
        docker_network: Some(primary_network),
        extra_networks,
        registry_auth,
        ssh_private_key,
        gpu_passthrough: app.gpu_passthrough,
        gpu_device_path: app.gpu_device_path.clone(),
    }));

    state
        .publish_deploy_log(DeployLogChunk {
            deployment_id: deployment.id,
            sequence: 1,
            stream: LogStream::System,
            line: format!(
                "Dispatching deployment {} ({}) to node {}",
                deployment.id,
                app.build_strategy.as_str(),
                node_id
            ),
            timestamp: Utc::now(),
        })
        .await;

    if let Err(err) = state.send_to_node(node_id, cmd).await {
        let _ = state
            .repo
            .update_deployment_status(deployment.id, DeploymentPhase::Failed, None, None)
            .await;
        state
            .publish_deploy_log(DeployLogChunk {
                deployment_id: deployment.id,
                sequence: 2,
                stream: LogStream::System,
                line: format!("Dispatch failed: {err}"),
                timestamp: Utc::now(),
            })
            .await;
        let updated = state
            .repo
            .get_deployment(app.workspace_id, deployment.id)
            .await
            .ok()
            .flatten()
            .unwrap_or(deployment);
        return Ok(updated);
    }

    Ok(deployment)
}

#[derive(Debug, Serialize)]
pub struct NodeRouteItem {
    pub id: Uuid,
    pub application_id: Uuid,
    pub application_name: String,
    pub project_id: Uuid,
    pub host: String,
    pub path_prefix: String,
    pub target_port: u16,
    pub auto_https: bool,
    pub exposure_mode: RouteExposureMode,
    pub listen_port: Option<u16>,
    pub tailscale_funnel: bool,
    pub tailscale_protocol: TailscaleProtocol,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconcile_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconcile_error: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct NodeRoutesResponse {
    pub routes: Vec<NodeRouteItem>,
}

pub async fn list_node_routes(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<NodeRoutesResponse>, ApiErr> {
    let apps = state
        .repo
        .list_applications(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let node_dns = get_node_tailscale_dns(&state, Some(node_id)).await;

    let mut routes = Vec::new();
    for app in apps.into_iter().filter(|a| a.node_id == Some(node_id)) {
        let app_routes = state
            .repo
            .list_routes(sess.workspace.id, app.id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        for mut r in app_routes {
            enrich_route_record(&state, &mut r, node_dns.as_deref()).await;
            routes.push(NodeRouteItem {
                id: r.id,
                application_id: app.id,
                application_name: app.name.clone(),
                project_id: app.project_id,
                host: r.host,
                path_prefix: r.path_prefix,
                target_port: r.target_port,
                auto_https: r.auto_https,
                exposure_mode: r.exposure_mode,
                listen_port: r.listen_port,
                tailscale_funnel: r.tailscale_funnel,
                tailscale_protocol: r.tailscale_protocol,
                reconcile_status: r.reconcile_status,
                reconcile_error: r.reconcile_error,
                created_at: r.created_at,
            });
        }
    }

    routes.sort_by(|a, b| a.host.cmp(&b.host).then(a.path_prefix.cmp(&b.path_prefix)));
    Ok(Json(NodeRoutesResponse { routes }))
}

#[derive(Debug, Deserialize, Default)]
pub struct TailscaleControlBody {
    pub auth_key: Option<String>,
}

pub async fn control_node_tailscale(
    AuthUser(sess): AuthUser,
    Path((node_id, action)): Path<(Uuid, String)>,
    State(state): State<AppState>,
    body: Option<Json<TailscaleControlBody>>,
) -> Result<Json<TailscaleControlResponse>, ApiErr> {
    let ts_action = match action.as_str() {
        "status" => TailscaleControlAction::Status,
        "up" => TailscaleControlAction::Up {
            auth_key: body.and_then(|b| b.0.auth_key),
        },
        "down" => TailscaleControlAction::Down,
        _ => {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "action must be status, up, or down",
            ));
        }
    };

    let request_id = Uuid::new_v4();
    let rx = state.register_pending_tailscale_control(request_id).await;

    state
        .send_to_node(
            node_id,
            ServerMessage::TailscaleControl(TailscaleControlCommand {
                request_id,
                action: ts_action,
            }),
        )
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    let resp = match tokio::time::timeout(Duration::from_secs(25), rx).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => return Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => {
            return Err(err_json(
                StatusCode::GATEWAY_TIMEOUT,
                "Timed out waiting for Tailscale response from node",
            ))
        }
    };

    if action == "up" || action == "down" {
        // Intentionally never log auth_key.
        state
            .record_audit(
                sess.workspace.id,
                Some(sess.user.id),
                &format!("node.tailscale.{action}"),
                "node",
                node_id.to_string(),
                serde_json::json!({ "success": resp.success }),
            )
            .await;
    }

    Ok(Json(resp))
}

#[derive(Debug, Serialize)]
pub struct ReconcileNodeProxyResponse {
    pub reconciled_routes: usize,
    pub success: bool,
    pub error: Option<String>,
}

pub async fn control_node_proxy(
    AuthUser(sess): AuthUser,
    Path((node_id, action)): Path<(Uuid, String)>,
    State(state): State<AppState>,
) -> Result<Json<ProxyControlResponse>, ApiErr> {
    let proxy_action = match action.as_str() {
        "start" => ProxyAction::Start,
        "restart" => ProxyAction::Restart,
        "stop" => ProxyAction::Stop,
        "status" => ProxyAction::Status,
        _ => {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "action must be start, restart, stop, or status",
            ));
        }
    };

    let request_id = Uuid::new_v4();
    let rx = state.register_pending_proxy_control(request_id).await;

    state
        .send_to_node(
            node_id,
            ServerMessage::ProxyControl(ProxyControlCommand {
                request_id,
                action: proxy_action,
            }),
        )
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    let timeout_secs = if matches!(proxy_action, ProxyAction::Start) {
        60
    } else {
        20
    };

    match tokio::time::timeout(Duration::from_secs(timeout_secs), rx).await {
        Ok(Ok(resp)) => {
            state
                .set_node_caddy_capability(node_id, resp.admin_reachable)
                .await;
            if !matches!(proxy_action, ProxyAction::Status) {
                state
                    .record_audit(
                        sess.workspace.id,
                        Some(sess.user.id),
                        &format!("node.proxy.{action}"),
                        "node",
                        node_id.to_string(),
                        serde_json::json!({
                            "success": resp.success,
                            "running": resp.running,
                            "admin_reachable": resp.admin_reachable,
                        }),
                    )
                    .await;
            }
            Ok(Json(resp))
        }
        Ok(Err(_)) => Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => Err(err_json(
            StatusCode::GATEWAY_TIMEOUT,
            "Proxy control request timed out",
        )),
    }
}

pub async fn get_node_fans(
    AuthUser(_sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<FanControlResponse>, ApiErr> {
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_fan_control(request_id).await;

    state
        .send_to_node(
            node_id,
            ServerMessage::FanControl(FanControlCommand {
                request_id,
                action: FanControlAction::Status,
            }),
        )
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    match tokio::time::timeout(Duration::from_secs(15), rx).await {
        Ok(Ok(resp)) => Ok(Json(resp)),
        Ok(Err(_)) => Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => Err(err_json(
            StatusCode::GATEWAY_TIMEOUT,
            "Fan status request timed out",
        )),
    }
}

pub async fn control_node_fans(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(action): Json<FanControlAction>,
) -> Result<Json<FanControlResponse>, ApiErr> {
    let is_status = matches!(action, FanControlAction::Status);
    if !is_status {
        crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    }
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_fan_control(request_id).await;

    state
        .send_to_node(
            node_id,
            ServerMessage::FanControl(FanControlCommand {
                request_id,
                action: action.clone(),
            }),
        )
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    match tokio::time::timeout(Duration::from_secs(15), rx).await {
        Ok(Ok(resp)) => {
            if !is_status {
                state
                    .record_audit(
                        sess.workspace.id,
                        Some(sess.user.id),
                        "node.fans.control",
                        "node",
                        node_id.to_string(),
                        serde_json::json!({
                            "action": action,
                            "success": resp.success,
                        }),
                    )
                    .await;
            }
            Ok(Json(resp))
        }
        Ok(Err(_)) => Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => Err(err_json(
            StatusCode::GATEWAY_TIMEOUT,
            "Fan control request timed out",
        )),
    }
}

pub async fn build_node_caddy_routes(
    state: &AppState,
    workspace_id: Uuid,
    node_id: Uuid,
) -> Result<Vec<CaddyRouteSpec>, String> {
    build_node_caddy_routes_for_deploy(state, workspace_id, node_id, None).await
}

#[derive(Clone, Copy)]
enum DeployingRuntime<'a> {
    Compose(&'a upberth_protocol::ComposeProject),
    Container(&'a str),
}

fn is_domain_route(mode: RouteExposureMode) -> bool {
    matches!(
        mode,
        RouteExposureMode::Domain | RouteExposureMode::LocalDomain
    )
}

async fn build_node_caddy_routes_for_deploy(
    state: &AppState,
    workspace_id: Uuid,
    node_id: Uuid,
    deploying: Option<(Uuid, DeployingRuntime<'_>)>,
) -> Result<Vec<CaddyRouteSpec>, String> {
    let mut specs = Vec::new();

    // Include Upberth Control Plane / Dashboard domain routes when configured
    if let Ok(domain_cfg) = state.domains.get(workspace_id).await {
        if let Some(panel_host) = domain_cfg.panel_domain.as_deref() {
            let api_upstream = format!("host.docker.internal:{}", domain_cfg.panel_api_port);
            let web_upstream = format!("host.docker.internal:{}", domain_cfg.panel_web_port);
            specs.push(CaddyRouteSpec {
                route_id: Uuid::from_u128(0x70616e656c5f6170695f726f75746531),
                host: panel_host.to_string(),
                path_prefix: "/api/v1/".into(),
                upstream: api_upstream.clone(),
                auto_https: domain_cfg.panel_auto_https,
                compose_target: None,
                container_target: None,
                service_bucket: None,
                exposure_mode: RouteExposureMode::Domain,
                listen_port: None,
                tailscale_funnel: false,
                tailscale_protocol: TailscaleProtocol::Https,
            });
            specs.push(CaddyRouteSpec {
                route_id: Uuid::from_u128(0x70616e656c5f77735f726f7574653232),
                host: panel_host.to_string(),
                path_prefix: "/agent/ws".into(),
                upstream: api_upstream,
                auto_https: domain_cfg.panel_auto_https,
                compose_target: None,
                container_target: None,
                service_bucket: None,
                exposure_mode: RouteExposureMode::Domain,
                listen_port: None,
                tailscale_funnel: false,
                tailscale_protocol: TailscaleProtocol::Https,
            });
            specs.push(CaddyRouteSpec {
                route_id: Uuid::from_u128(0x70616e656c5f7765625f726f75746533),
                host: panel_host.to_string(),
                path_prefix: "/".into(),
                upstream: web_upstream,
                auto_https: domain_cfg.panel_auto_https,
                compose_target: None,
                container_target: None,
                service_bucket: None,
                exposure_mode: RouteExposureMode::Domain,
                listen_port: None,
                tailscale_funnel: false,
                tailscale_protocol: TailscaleProtocol::Https,
            });
        }
    }

    let node_dns = get_node_tailscale_dns(state, Some(node_id)).await;
    let apps = state.repo.list_applications(workspace_id).await?;
    for app in apps.into_iter().filter(|a| a.node_id == Some(node_id)) {
        let app_routes = state.repo.list_routes(workspace_id, app.id).await?;
        let deploying = deploying
            .filter(|(id, _)| *id == app.id)
            .map(|(_, runtime)| runtime);
        let project = if let Some(DeployingRuntime::Compose(project)) = deploying {
            Some(project.clone())
        } else if app_routes.iter().any(|route| route.compose_service.is_some()) {
            crate::compose::active_project(state, &app).await?
                .filter(|(node, _)| *node == node_id)
                .map(|(_, project)| project)
        } else {
            None
        };
        let uses_container = |route: &RouteRecord| {
            app.build_strategy != BuildStrategy::Compose
                && route.compose_service.is_none()
                && route.target_port == app.container_port
                && is_domain_route(route.exposure_mode)
        };
        let container_name = if let Some(DeployingRuntime::Container(name)) = deploying {
            Some(name.to_owned())
        } else if let Some(id) = app
            .active_deployment_id
            .filter(|_| app_routes.iter().any(uses_container))
        {
            state
                .repo
                .get_deployment(workspace_id, id)
                .await?
                .filter(|deployment| deployment.node_id.or(app.node_id) == Some(node_id))
                .and_then(|deployment| deployment.container_name)
        } else {
            None
        };
        for mut r in app_routes {
            resolve_live_tailscale_host(&mut r, node_dns.as_deref());
            let container_target = container_name
                .as_ref()
                .filter(|_| uses_container(&r))
                .map(|name| ContainerRouteTarget {
                    application_id: app.id,
                    container_name: name.clone(),
                    port: r.target_port,
                });
            let upstream_host = if matches!(deploying, Some(DeployingRuntime::Container(_)))
                && !is_domain_route(r.exposure_mode)
            {
                "127.0.0.1"
            } else {
                "host.docker.internal"
            };
            let compose_target = match r.compose_service {
                Some(service) => {
                    let Some(project) = project.clone() else { continue };
                    Some(upberth_protocol::ComposeRouteTarget {
                        application_id: app.id,
                        project,
                        service,
                        port: r.target_port,
                    })
                }
                None => None,
            };
            specs.push(CaddyRouteSpec {
                route_id: r.id,
                host: r.host,
                path_prefix: r.path_prefix,
                upstream: format!("{upstream_host}:{}", r.target_port),
                compose_target,
                container_target,
                service_bucket: None,
                auto_https: r.auto_https,
                exposure_mode: r.exposure_mode,
                listen_port: r.listen_port,
                tailscale_funnel: r.tailscale_funnel,
                tailscale_protocol: r.tailscale_protocol,
            });
        }
    }

    specs.extend(crate::service_domains::route_specs(state, workspace_id, node_id).await?);
    Ok(specs)
}

pub async fn reconcile_workspace_node_proxy(
    state: &AppState,
    workspace_id: Uuid,
    node_id: Uuid,
) -> Result<usize, String> {
    let specs = build_node_caddy_routes(state, workspace_id, node_id).await?;
    let tls_certs = crate::domains::build_workspace_tls_certs(state, workspace_id).await;
    let route_ids: Vec<Uuid> = specs.iter().map(|r| r.route_id).collect();
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_reconcile(request_id).await;

    state
        .send_to_node(
            node_id,
            ServerMessage::ReconcileRoutes(ReconcileRoutesCommand {
                request_id: Some(request_id),
                routes: specs,
                tls_certs,
            }),
        )
        .await?;

    let res = match tokio::time::timeout(Duration::from_secs(15), rx).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => return Err("Agent channel closed".into()),
        Err(_) => return Err("Caddy reconcile timed out".into()),
    };

    state.set_node_caddy_capability(node_id, res.success).await;
    state.record_reconcile_outcome(&route_ids, &res).await;

    if !res.success {
        return Err(res
            .error
            .unwrap_or_else(|| "Caddy Admin API failed to apply routes".into()));
    }

    Ok(res.applied_routes)
}

pub async fn reconcile_node_proxy(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ReconcileNodeProxyResponse>, ApiErr> {
    let applied = reconcile_workspace_node_proxy(&state, sess.workspace.id, node_id)
        .await
        .map_err(|e| {
            let status = if e.contains("timed out") {
                StatusCode::GATEWAY_TIMEOUT
            } else if e.contains("offline") || e.contains("not connected") {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::BAD_GATEWAY
            };
            err_json(status, e)
        })?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "node.proxy.reconciled",
            "node",
            node_id.to_string(),
            serde_json::json!({ "reconciled_routes": applied }),
        )
        .await;

    Ok(Json(ReconcileNodeProxyResponse {
        reconciled_routes: applied,
        success: true,
        error: None,
    }))
}

async fn reconcile_app_routes(
    state: &AppState,
    app: &ApplicationRecord,
    node_id: Uuid,
) -> Result<(), String> {
    let routes = build_node_caddy_routes(state, app.workspace_id, node_id).await?;
    let tls_certs = crate::domains::build_workspace_tls_certs(state, app.workspace_id).await;
    state
        .send_to_node(
            node_id,
            ServerMessage::ReconcileRoutes(ReconcileRoutesCommand {
                request_id: None,
                routes,
                tls_certs,
            }),
        )
        .await
}

async fn reconcile_app_routes_with_feedback(
    state: &AppState,
    app: &ApplicationRecord,
    node_id: Uuid,
    target_route_id: Uuid,
) -> Result<(), String> {
    let specs = build_node_caddy_routes(state, app.workspace_id, node_id).await?;
    let tls_certs = crate::domains::build_workspace_tls_certs(state, app.workspace_id).await;
    let route_ids: Vec<Uuid> = specs.iter().map(|r| r.route_id).collect();
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_reconcile(request_id).await;

    state
        .send_to_node(
            node_id,
            ServerMessage::ReconcileRoutes(ReconcileRoutesCommand {
                request_id: Some(request_id),
                routes: specs,
                tls_certs,
            }),
        )
        .await?;

    let res = match tokio::time::timeout(Duration::from_secs(8), rx).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => return Err("Agent channel closed while applying route".into()),
        Err(_) => return Err("Timed out waiting for node to apply route".into()),
    };

    state.set_node_caddy_capability(node_id, res.success).await;
    state.record_reconcile_outcome(&route_ids, &res).await;

    if let Some(err) = res.route_errors.get(&target_route_id) {
        return Err(err.clone());
    }
    if !res.success && res.route_errors.is_empty() {
        return Err(res
            .error
            .unwrap_or_else(|| "Failed to apply route on node".into()));
    }
    Ok(())
}

pub async fn sync_node_routes_on_connect(state: &AppState, node_id: Uuid) {
    let Ok(workspace_ids) = state.repo.list_node_workspace_ids(node_id).await else {
        return;
    };
    for workspace_id in workspace_ids {
        let _ = reconcile_workspace_node_proxy(state, workspace_id, node_id).await;
    }
}

#[cfg(test)]
mod tests {
    use axum::{
        body::Body,
        http::{header, Method, Request, StatusCode},
    };
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    use tower::ServiceExt;

    use crate::{build_router, config::ServerConfig, repo::Repository, state::AppState};

    fn test_state() -> AppState {
        AppState::new(
            ServerConfig {
                bind_addr: "127.0.0.1:0".parse().unwrap(),
                public_url: "http://127.0.0.1:8080".into(),
                database_url: None,
                master_key: "test-master-key-for-unit-tests-only".into(),
                agent_token: "test-token".into(),
                heartbeat_interval_secs: 5,
                secure_cookies: false,
                ..ServerConfig::test_default()
            },
            Repository::in_memory(),
        )
    }

    #[tokio::test]
    async fn caddy_reconcile_targets_the_active_container_and_preserves_explicit_host_ports() {
        let state = test_state();
        let session = state
            .repo
            .bootstrap_admin_and_workspace("owner@upberth.dev", "Owner", "unused", "Main")
            .await
            .unwrap();
        let workspace_id = session.workspace.id;
        let project = state
            .repo
            .create_project(workspace_id, "Example", "")
            .await
            .unwrap();
        let node_id = uuid::Uuid::new_v4();
        let app = state
            .repo
            .create_application(crate::repo::CreateApplicationInput {
                workspace_id,
                project_id: project.id,
                environment_id: project.default_environment_id,
                node_id: Some(node_id),
                slug: "example".into(),
                name: "Example".into(),
                build_strategy: upberth_protocol::BuildStrategy::Dockerfile,
                git_repository: None,
                git_branch: None,
                github_connection_id: None,
                github_repo_full_name: None,
                image: None,
                dockerfile_path: None,
                compose_path: None,
                inline_compose_yaml: None,
                inline_compose_files_json: None,
                compose_port_overrides_json: None,
                healthcheck_path: Some("/".into()),
                container_port: 3000,
                webhook_secret: None,
            })
            .await
            .unwrap();
        for (host, port) in [("app.example.com", 3000), ("relay.example.com", 43005)] {
            state
                .repo
                .create_route(
                    workspace_id,
                    app.id,
                    host,
                    "/",
                    port,
                    true,
                    None,
                    upberth_protocol::RouteExposureMode::Domain,
                    None,
                    false,
                    upberth_protocol::TailscaleProtocol::Https,
                )
                .await
                .unwrap();
        }

        for container in ["example-11111111", "example-22222222"] {
            let deployment = state
                .repo
                .create_deployment(
                    workspace_id,
                    app.id,
                    Some(node_id),
                    None,
                    None,
                    None,
                    None,
                    vec![],
                    None,
                    None,
                    None,
                )
                .await
                .unwrap();
            let cutover_routes = super::build_node_caddy_routes_for_deploy(
                &state,
                workspace_id,
                node_id,
                Some((app.id, super::DeployingRuntime::Container(container))),
            )
            .await
            .unwrap();
            let candidate = cutover_routes
                .iter()
                .find(|route| route.host == "app.example.com")
                .unwrap();
            assert_eq!(
                candidate.container_target.as_ref().unwrap().container_name,
                container
            );

            state
                .repo
                .update_deployment_status(
                    deployment.id,
                    upberth_protocol::DeploymentPhase::Running,
                    Some("upberth/example:test"),
                    Some(container),
                )
                .await
                .unwrap();

            let routes = super::build_node_caddy_routes(&state, workspace_id, node_id)
                .await
                .unwrap();
            let managed = routes
                .iter()
                .find(|route| route.host == "app.example.com")
                .unwrap();
            let target = managed.container_target.as_ref().unwrap();
            assert_eq!(target.container_name, container);
            assert_eq!(target.port, 3000);
            let relay = routes
                .iter()
                .find(|route| route.host == "relay.example.com")
                .unwrap();
            assert_eq!(relay.upstream, "host.docker.internal:43005");
            assert!(relay.container_target.is_none());
        }
    }

    #[tokio::test]
    async fn health_and_public_nodes_return_ok() {
        let app = build_router(test_state());
        let res = app
            .clone()
            .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/nodes")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn full_auth_project_app_env_webhook_flow() {
        let state = test_state();
        let app = build_router(state);

        // 1. Setup first admin user
        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"admin@upberth.dev","display_name":"Admin","password":"password123","workspace_name":"Core"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(setup_res.status(), StatusCode::OK);
        let cookie = setup_res
            .headers()
            .get(header::SET_COOKIE)
            .expect("session cookie")
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // 2. Create project
        let proj_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/projects")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"Platform","description":"Main apps"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(proj_res.status(), StatusCode::CREATED);
        let proj_bytes = axum::body::to_bytes(proj_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let proj: serde_json::Value = serde_json::from_slice(&proj_bytes).unwrap();
        let project_id = proj["id"].as_str().unwrap();

        // 3. Create application
        let app_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/applications")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"project_id":"{project_id}","name":"API","build_strategy":"dockerfile","git_repository":"https://github.com/Nxdus/api.git","git_branch":"main","container_port":4000}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(app_res.status(), StatusCode::CREATED);
        let app_bytes = axum::body::to_bytes(app_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let created_app: serde_json::Value = serde_json::from_slice(&app_bytes).unwrap();
        let app_id = created_app["id"].as_str().unwrap();

        // 4. Save encrypted env variable & verify masked by default, decrypted with reveal=true
        let env_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/applications/{app_id}/env"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"key":"DATABASE_URL","value":"postgres://secret","is_build_time":false,"is_secret":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(env_res.status(), StatusCode::OK);

        let reveal_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/applications/{app_id}/env?reveal=true"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(reveal_res.status(), StatusCode::OK);
        let reveal_bytes = axum::body::to_bytes(reveal_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let revealed: serde_json::Value = serde_json::from_slice(&reveal_bytes).unwrap();
        assert_eq!(revealed["env_vars"][0]["value"], "postgres://secret");

        // 4b. Bulk upsert saves atomically, masks secrets, rejects duplicates & invalid keys
        let bulk_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/applications/{app_id}/env/bulk"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"items":[
                            {"key":"NODE_ENV","value":"production","is_build_time":false,"is_secret":false},
                            {"key":"JWT_SECRET","value":"super-random-token","is_build_time":false,"is_secret":true}
                        ]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bulk_res.status(), StatusCode::OK);
        let bulk_bytes = axum::body::to_bytes(bulk_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let bulk_json: serde_json::Value = serde_json::from_slice(&bulk_bytes).unwrap();
        let bulk_vars = bulk_json["env_vars"].as_array().unwrap();
        assert_eq!(bulk_vars.len(), 2);
        let node_env = bulk_vars.iter().find(|v| v["key"] == "NODE_ENV").unwrap();
        let jwt_secret = bulk_vars.iter().find(|v| v["key"] == "JWT_SECRET").unwrap();
        assert_eq!(node_env["value"], "production");
        assert!(jwt_secret["value"].is_null());

        let dup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/applications/{app_id}/env/bulk"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"items":[
                            {"key":"DUP_KEY","value":"a","is_build_time":false,"is_secret":false},
                            {"key":"DUP_KEY","value":"b","is_build_time":false,"is_secret":false}
                        ]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup_res.status(), StatusCode::BAD_REQUEST);

        let bad_key_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/applications/{app_id}/env/bulk"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"items":[
                            {"key":"BAD-KEY","value":"a","is_build_time":false,"is_secret":false}
                        ]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_key_res.status(), StatusCode::BAD_REQUEST);

        // 5. Rotate webhook secret and trigger signed GitHub push webhook
        let wh_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app_id}/webhook-secret"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wh_res.status(), StatusCode::OK);
        let wh_bytes = axum::body::to_bytes(wh_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let wh: serde_json::Value = serde_json::from_slice(&wh_bytes).unwrap();
        let secret = wh["secret"].as_str().unwrap();

        let payload = br#"{"ref":"refs/heads/main","after":"abc1234","head_commit":{"id":"abc1234","message":"feat: ship"}}"#;
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(payload);
        let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));

        let hook_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/webhooks/github/{app_id}"))
                    .header("x-github-event", "push")
                    .header("x-hub-signature-256", sig)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(payload.as_slice()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(hook_res.status(), StatusCode::ACCEPTED);

        let recent_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/api/v1/deployments?limit=10")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(recent_res.status(), StatusCode::OK);
        let recent_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(recent_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(recent_json["deployments"].as_array().unwrap().len(), 1);
        let release_id = recent_json["deployments"][0]["id"].as_str().unwrap();
        for uri in [
            format!("/api/v1/deployments/history?application_id={app_id}&limit=1"),
            format!("/api/v1/deployments/{release_id}"),
        ] {
            let response = app.clone().oneshot(
                Request::builder().uri(uri).header(header::COOKIE, &cookie)
                    .body(Body::empty()).unwrap(),
            ).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let body: serde_json::Value = serde_json::from_slice(
                &axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap()
            ).unwrap();
            let release = body["deployments"].as_array().map(|rows| &rows[0]).unwrap_or(&body);
            assert_eq!(release["id"], release_id);
            assert!(release["env_keys"].as_array().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn project_crud_lifecycle_and_delete_guard() {
        let app = build_router(test_state());

        // Setup owner
        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"crud@upberth.dev","password":"strongpassword123","display_name":"Admin"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(setup_res.status(), StatusCode::OK);
        let cookie = setup_res
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // Create project
        let create_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/projects")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"Alpha","description":"Initial"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::CREATED);
        let project: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(create_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let project_id = project["id"].as_str().unwrap();

        // Read single project
        let get_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/api/v1/projects/{project_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_res.status(), StatusCode::OK);

        // Update project
        let patch_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PATCH)
                    .uri(format!("/api/v1/projects/{project_id}"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"name":"Alpha Renamed","description":"Updated desc"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patch_res.status(), StatusCode::OK);
        let updated: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(patch_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(updated["name"], "Alpha Renamed");
        assert_eq!(updated["description"], "Updated desc");

        // Attach an application -> delete should fail with 409 Conflict
        let app_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/applications")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"project_id":"{project_id}","name":"svc","build_strategy":"prebuilt_image","image":"nginx:alpine"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(app_res.status(), StatusCode::CREATED);
        let created_app: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(app_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let app_id = created_app["id"].as_str().unwrap();

        let blocked_del = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!("/api/v1/projects/{project_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(blocked_del.status(), StatusCode::CONFLICT);

        // Delete application first, then project deletion succeeds
        let del_app = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!("/api/v1/applications/{app_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_app.status(), StatusCode::NO_CONTENT);

        let del_proj = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!("/api/v1/projects/{project_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_proj.status(), StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn node_routes_and_proxy_reconcile() {
        let state = test_state();
        let node_id = uuid::Uuid::new_v4();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        state
            .register_node(
                upberth_protocol::AgentHello {
                    protocol_version: upberth_protocol::PROTOCOL_VERSION,
                    node_id,
                    node_name: "edge-1".into(),
                    hostname: "edge-1.internal".into(),
                    agent_version: "0.1.0".into(),
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    runtime_mode: None,
                    capabilities: upberth_protocol::NodeCapabilities {
                        docker: true,
                        compose: true,
                        caddy: true,
                        tailscale: false,
                        service_domains: false,
                    },
                },
                tx,
            )
            .await;

        let app = crate::build_router(state.clone());

        // Bootstrap owner
        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"ops@example.com","password":"password123","display_name":"Ops"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(setup_res.status(), StatusCode::OK);
        let cookie = setup_res
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // Create project + app assigned to node_id
        let proj_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/projects")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"Edge","description":""}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let proj: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(proj_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let project_id = proj["id"].as_str().unwrap();

        let app_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/applications")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"project_id":"{project_id}","node_id":"{node_id}","name":"web","build_strategy":"prebuilt_image","image":"nginx:alpine","container_port":8080}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(app_res.status(), StatusCode::CREATED);
        let created_app: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(app_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let app_id = created_app["id"].as_str().unwrap();

        // Add domain route
        let route_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"host":"app.example.com","path_prefix":"/","auto_https":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(route_res.status(), StatusCode::CREATED);
        let _ = rx.try_recv(); // drain automatic reconcile from create_route

        // List node routes
        let list_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/api/v1/nodes/{node_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(list_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body["routes"].as_array().unwrap().len(), 1);
        assert_eq!(body["routes"][0]["host"], "app.example.com");
        assert_eq!(body["routes"][0]["application_name"], "web");

        // Reconcile proxy on node (simulate agent echoing ack)
        let st_for_agent = state.clone();
        let agent_task = tokio::spawn(async move {
            if let Some(upberth_protocol::ServerMessage::ReconcileRoutes(cmd)) = rx.recv().await {
                assert_eq!(cmd.routes.len(), 1);
                st_for_agent
                    .resolve_pending_reconcile(upberth_protocol::ReconcileRoutesResult {
                        request_id: cmd.request_id,
                        success: true,
                        applied_routes: cmd.routes.len(),
                        error: None,
                        route_errors: std::collections::BTreeMap::new(),
                    })
                    .await;
            }
            if let Some(upberth_protocol::ServerMessage::ProxyControl(cmd)) = rx.recv().await {
                assert_eq!(cmd.action, upberth_protocol::ProxyAction::Start);
                st_for_agent
                    .resolve_pending_proxy_control(upberth_protocol::ProxyControlResponse {
                        request_id: cmd.request_id,
                        success: true,
                        running: true,
                        admin_reachable: true,
                        output: "Started upberth-proxy".into(),
                        error: None,
                    })
                    .await;
            }
        });

        let rec_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/nodes/{node_id}/proxy/reconcile"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rec_res.status(), StatusCode::OK);
        let rec_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(rec_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(rec_body["reconciled_routes"], 1);

        // Start proxy container control
        let start_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/nodes/{node_id}/proxy/start"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(start_res.status(), StatusCode::OK);
        let start_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(start_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(start_body["running"], true);
        assert_eq!(start_body["admin_reachable"], true);
        agent_task.await.unwrap();
    }

    #[tokio::test]
    async fn exposure_modes_local_port_local_domain_and_tailscale_validation() {
        let state = test_state();
        let node_id = uuid::Uuid::new_v4();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        state
            .register_node(
                upberth_protocol::AgentHello {
                    protocol_version: upberth_protocol::PROTOCOL_VERSION,
                    node_id,
                    node_name: "homelab-1".into(),
                    hostname: "homelab-1.local".into(),
                    agent_version: "0.1.0".into(),
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    runtime_mode: None,
                    capabilities: upberth_protocol::NodeCapabilities {
                        docker: true,
                        compose: true,
                        caddy: false,
                        tailscale: true,
                        service_domains: false,
                    },
                },
                tx,
            )
            .await;

        let app = crate::build_router(state);

        // Bootstrap owner
        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"lab@example.com","password":"password123","display_name":"Lab"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(setup_res.status(), StatusCode::OK);
        let cookie = setup_res
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // Create project + two applications on the same node
        let proj_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/projects")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"Homelab","description":""}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let proj: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(proj_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let project_id = proj["id"].as_str().unwrap();

        let create_app = |name: &str| {
            let app = app.clone();
            let cookie = cookie.clone();
            let body = format!(
                r#"{{"project_id":"{project_id}","node_id":"{node_id}","name":"{name}","build_strategy":"prebuilt_image","image":"nginx:alpine","container_port":8080}}"#
            );
            async move {
                let res = app
                    .oneshot(
                        Request::builder()
                            .method(Method::POST)
                            .uri("/api/v1/applications")
                            .header(header::COOKIE, &cookie)
                            .header(header::CONTENT_TYPE, "application/json")
                            .body(Body::from(body))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                assert_eq!(res.status(), StatusCode::CREATED);
                let json: serde_json::Value = serde_json::from_slice(
                    &axum::body::to_bytes(res.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                json["id"].as_str().unwrap().to_string()
            }
        };

        let app1_id = create_app("grafana").await;
        let app2_id = create_app("prometheus").await;

        // 1. LocalPort succeeds and assigns canonical local:<port> host
        let lp_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app1_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"local_port","listen_port":9090}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(lp_res.status(), StatusCode::CREATED);
        let lp_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(lp_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(lp_body["host"], "local:9090");
        assert_eq!(lp_body["listen_port"], 9090);
        assert_eq!(lp_body["auto_https"], false);

        // 2. Duplicate LocalPort on same node (different app) returns 409 Conflict with clear message
        let dup_lp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app2_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"local_port","listen_port":9090,"host":"custom-label"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup_lp.status(), StatusCode::CONFLICT);
        let dup_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(dup_lp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(dup_body["code"], "port_conflict");
        assert!(dup_body["error"]
            .as_str()
            .unwrap()
            .contains("9090"));
        assert!(dup_body["error"]
            .as_str()
            .unwrap()
            .contains("already used"));

        // 3. LocalDomain succeeds with HTTP-only default
        let ld_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app1_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"local_domain","host":"grafana.home.lan"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ld_res.status(), StatusCode::CREATED);
        let ld_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ld_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(ld_body["host"], "grafana.home.lan");
        assert_eq!(ld_body["auto_https"], false);

        // 4. Tailscale Funnel with invalid port returns 400 Bad Request
        let bad_funnel = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app1_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"tailscale","listen_port":3000,"tailscale_funnel":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_funnel.status(), StatusCode::BAD_REQUEST);
        let bad_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(bad_funnel.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(bad_body["error"]
            .as_str()
            .unwrap()
            .contains("443, 8443, or 10000"));

        // 5. Tailscale Funnel with valid port (8443) and Serve with custom port (3000) succeed
        let ok_funnel = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app1_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"tailscale","host":"homelab.tail123.ts.net","path_prefix":"/grafana","listen_port":8443,"tailscale_funnel":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_funnel.status(), StatusCode::CREATED);
        let ok_funnel_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ok_funnel.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(ok_funnel_body["listen_port"], 8443);
        assert_eq!(ok_funnel_body["tailscale_funnel"], true);

        let ok_serve = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app2_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"tailscale","host":"homelab.tail123.ts.net","path_prefix":"/prom","listen_port":3000,"tailscale_funnel":false}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_serve.status(), StatusCode::CREATED);
        let ok_serve_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ok_serve.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let serve_route_id = ok_serve_body["id"].as_str().unwrap();

        // 6. Reject mixing Tailnet Private and Public Funnel on the same port (:8443)
        let mixed_conflict = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app2_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"tailscale","host":"homelab.tail123.ts.net","path_prefix":"/admin","listen_port":8443,"tailscale_funnel":false}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(mixed_conflict.status(), StatusCode::CONFLICT);

        // 7. Reject duplicate (port, path) on same node
        let dup_path = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app2_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"tailscale","host":"homelab.tail123.ts.net","path_prefix":"/grafana","listen_port":8443,"tailscale_funnel":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dup_path.status(), StatusCode::CONFLICT);

        // 8. PATCH route to switch port, path, and protocol (TCP)
        let patched = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PATCH)
                    .uri(format!("/api/v1/applications/{app2_id}/routes/{serve_route_id}"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"listen_port":5432,"tailscale_protocol":"tcp","tailscale_funnel":false}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(patched.status(), StatusCode::OK);
        let patched_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(patched.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(patched_body["listen_port"], 5432);
        assert_eq!(patched_body["tailscale_protocol"], "tcp");
        assert_eq!(patched_body["path_prefix"], "/");
        assert_eq!(patched_body["auto_https"], false);
        assert_eq!(patched_body["host"], "homelab.tail123.ts.net:5432");

        // 9. Second TCP route on a different port (:6379) and HTTPS :443 '/' must NOT collide
        let tcp2 = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app1_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"tailscale","host":"homelab.tail123.ts.net","listen_port":6379,"tailscale_protocol":"tcp","tailscale_funnel":false}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tcp2.status(), StatusCode::CREATED);

        let https_root = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app1_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"exposure_mode":"tailscale","host":"homelab.tail123.ts.net","path_prefix":"/","listen_port":443,"tailscale_protocol":"https","tailscale_funnel":false}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(https_root.status(), StatusCode::CREATED);
    }

    #[tokio::test]
    async fn delete_application_reconciles_caddy_routes() {
        let state = test_state();
        let node_id = uuid::Uuid::new_v4();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        state
            .register_node(
                upberth_protocol::AgentHello {
                    protocol_version: upberth_protocol::PROTOCOL_VERSION,
                    node_id,
                    node_name: "edge-del".into(),
                    hostname: "edge-del.internal".into(),
                    agent_version: "0.1.0".into(),
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    runtime_mode: None,
                    capabilities: upberth_protocol::NodeCapabilities {
                        docker: true,
                        compose: true,
                        caddy: true,
                        tailscale: false,
                        service_domains: false,
                    },
                },
                tx,
            )
            .await;
        let app = crate::build_router(state.clone());

        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"del@example.com","password":"password123","display_name":"Del"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let cookie = setup_res
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        let proj_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/projects")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"Cleanup","description":""}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let proj: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(proj_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let project_id = proj["id"].as_str().unwrap();

        let app_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/applications")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"project_id":"{project_id}","node_id":"{node_id}","name":"temp-app","build_strategy":"prebuilt_image","image":"nginx:alpine","container_port":80}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        let created: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(app_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let app_id = created["id"].as_str().unwrap();

        let route_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app_id}/routes"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"host":"temp.example.com","path_prefix":"/","auto_https":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(route_res.status(), StatusCode::CREATED);
        while rx.try_recv().is_ok() {}

        let del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!("/api/v1/applications/{app_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::NO_CONTENT);

        let mut saw_empty_reconcile = false;
        while let Ok(msg) = rx.try_recv() {
            if let upberth_protocol::ServerMessage::ReconcileRoutes(cmd) = msg {
                assert!(cmd.routes.is_empty(), "expected deleted app route to be gone");
                saw_empty_reconcile = true;
            }
        }
        assert!(saw_empty_reconcile, "expected ReconcileRoutes after delete_application");
    }
}
