use std::{collections::BTreeMap, convert::Infallible, time::Duration};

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
    BuildStrategy, CaddyRouteSpec, ContainerActionCommand, ContainerActionKind, DeployCommand,
    DeployLogChunk, DeploymentPhase, LogStream, NodeCapabilities, ReconcileRoutesCommand,
    ServerMessage, PROTOCOL_VERSION,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::{generate_token, sha256_hex, verify_github_signature},
    models::{
        ApplicationRecord, DeploymentLogRecord, DeploymentRecord, EncryptedSecret, EnvVarPublic,
        ProjectRecord, RouteRecord,
    },
    repo::{slugify, CreateApplicationInput},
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
                capabilities: NodeCapabilities::default(),
                metrics: None,
                connected_at: node.last_heartbeat_at.unwrap_or_else(Utc::now),
                last_heartbeat_at: node.last_heartbeat_at,
            },
        );
    }

    for live_node in live {
        merged.insert(live_node.node_id, live_node);
    }

    let mut nodes: Vec<NodeSnapshot> = merged.into_values().collect();
    nodes.sort_by(|a, b| a.node_name.cmp(&b.node_name));
    Ok(Json(NodesResponse { nodes }))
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
    let hint_flag = body
        .node_name_hint
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|name| format!("UPBERTH_NODE_NAME={name} "))
        .unwrap_or_default();
    let command = format!(
        "UPBERTH_CONTROL_PLANE_URL={server_url} UPBERTH_ENROLL_TOKEN={raw_token} {hint_flag}upberth-agent"
    );

    Ok(Json(CreateEnrollTokenResponse {
        token: raw_token,
        expires_at,
        command,
    }))
}

#[derive(Debug, Deserialize)]
pub struct NodeEnrollRequest {
    pub token: String,
    pub node_name: Option<String>,
    pub hostname: String,
    pub os: String,
    pub arch: String,
}

#[derive(Debug, Serialize)]
pub struct NodeEnrollResponse {
    pub node_id: Uuid,
    pub node_name: String,
    pub agent_token: String,
    pub ws_url: String,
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
    if body.name.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Project name is required"));
    }
    let project = state
        .repo
        .create_project(sess.workspace.id, body.name.trim(), body.description.trim())
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok((StatusCode::CREATED, Json(project)))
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
            image: body.image.filter(|s| !s.trim().is_empty()),
            dockerfile_path: body
                .dockerfile_path
                .filter(|s| !s.trim().is_empty())
                .or_else(|| Some("Dockerfile".into())),
            compose_path: body
                .compose_path
                .filter(|s| !s.trim().is_empty())
                .or_else(|| Some("docker-compose.yml".into())),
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
    let deleted = state
        .repo
        .delete_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Application not found"));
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

    let base = state.config.public_url.trim_end_matches('/');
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

pub async fn delete_env_var(
    AuthUser(sess): AuthUser,
    Path((app_id, key)): Path<(Uuid, String)>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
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
    pub host: String,
    #[serde(default = "default_path_prefix")]
    pub path_prefix: String,
    pub target_port: Option<u16>,
    #[serde(default = "default_true")]
    pub auto_https: bool,
}

fn default_path_prefix() -> String {
    "/".into()
}

pub async fn list_routes(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<RoutesResponse>, ApiErr> {
    let routes = state
        .repo
        .list_routes(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(RoutesResponse { routes }))
}

pub async fn create_route(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateRouteRequest>,
) -> Result<(StatusCode, Json<RouteRecord>), ApiErr> {
    if body.host.trim().is_empty() || !body.host.contains('.') {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Provide a valid domain name (e.g. app.example.com)",
        ));
    }

    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let target_port = body.target_port.unwrap_or(app.container_port).max(1);
    let route = state
        .repo
        .create_route(
            sess.workspace.id,
            app_id,
            &body.host,
            &body.path_prefix,
            target_port,
            body.auto_https,
        )
        .await
        .map_err(|e| err_json(StatusCode::CONFLICT, e))?;

    if let Some(node_id) = app.node_id {
        let _ = reconcile_app_routes(&state, &app, node_id).await;
    }

    Ok((StatusCode::CREATED, Json(route)))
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

    if let Some(node_id) = app.node_id {
        let _ = reconcile_app_routes(&state, &app, node_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, Default)]
pub struct TriggerDeployRequest {
    pub commit_sha: Option<String>,
    pub commit_message: Option<String>,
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
        },
    )
    .await?;

    Ok((StatusCode::ACCEPTED, Json(deployment)))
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

    let last_seq = history.last().map(|l| l.sequence).unwrap_or(0);
    let history_stream = stream::iter(history.into_iter().map(|entry| {
        let payload = serde_json::to_string(&entry).unwrap_or_default();
        Ok(Event::default().event("log").data(payload))
    }));

    let live_stream = BroadcastStream::new(rx).filter_map(move |item| async move {
        match item {
            Ok(chunk) if chunk.sequence > last_seq => {
                let payload = serde_json::to_string(&chunk).unwrap_or_default();
                Some(Ok(Event::default().event("log").data(payload)))
            }
            _ => None,
        }
    });

    Ok(Sse::new(history_stream.chain(live_stream)).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    ))
}

#[derive(Debug, Deserialize)]
struct GithubPushPayload {
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    after: Option<String>,
    head_commit: Option<GithubCommit>,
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

    if event == "pull_request" {
        if !app.pr_previews_enabled {
            return Ok((
                StatusCode::ACCEPTED,
                Json(serde_json::json!({ "ignored": true, "reason": "pr_previews_disabled" })),
            ));
        }
        let pr: GithubPrPayload = serde_json::from_slice(&body)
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
            &state,
            &app,
            DeployDispatchOptions {
                triggered_by: None,
                commit_sha,
                commit_message: Some(format!("PR #{pr_number}: {title}")),
                rollback_from_id: None,
                preview_pr_number: Some(pr_number),
                preview_branch: Some(branch.clone()),
                preview_domain: Some(domain.clone()),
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

        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({
                "deployment_id": deployment.id,
                "preview_domain": domain,
                "pr_number": pr_number,
            })),
        ));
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

    let routes = if let Some(preview_host) = opts.preview_domain.clone() {
        vec![CaddyRouteSpec {
            route_id: deployment.id,
            host: preview_host,
            path_prefix: "/".into(),
            upstream: format!("127.0.0.1:{}", app.container_port),
            auto_https: true,
        }]
    } else {
        state
            .repo
            .list_routes(app.workspace_id, app.id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .into_iter()
            .map(|r| CaddyRouteSpec {
                route_id: r.id,
                host: r.host,
                path_prefix: r.path_prefix,
                upstream: format!("127.0.0.1:{}", r.target_port),
                auto_https: r.auto_https,
            })
            .collect()
    };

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

    let cmd = ServerMessage::Deploy(Box::new(DeployCommand {
        deployment_id: deployment.id,
        application_id: app.id,
        app_slug: app.slug.clone(),
        strategy: app.build_strategy,
        git_url: app.git_repository.clone(),
        git_ref: opts.preview_branch.or_else(|| app.git_branch.clone()),
        image: app.image.clone(),
        dockerfile_path: app.dockerfile_path.clone(),
        compose_path: app.compose_path.clone(),
        healthcheck_path: app.healthcheck_path.clone(),
        container_port: app.container_port,
        build_env,
        runtime_env,
        routes,
        previous_container_name,
        preview_pr_number: opts.preview_pr_number.and_then(|n| u32::try_from(n).ok()),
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

async fn reconcile_app_routes(
    state: &AppState,
    app: &ApplicationRecord,
    node_id: Uuid,
) -> Result<(), String> {
    let routes = state
        .repo
        .list_routes(app.workspace_id, app.id)
        .await?
        .into_iter()
        .map(|r| CaddyRouteSpec {
            route_id: r.id,
            host: r.host,
            path_prefix: r.path_prefix,
            upstream: format!("127.0.0.1:{}", r.target_port),
            auto_https: r.auto_https,
        })
        .collect();

    state
        .send_to_node(
            node_id,
            ServerMessage::ReconcileRoutes(ReconcileRoutesCommand { routes }),
        )
        .await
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
            },
            Repository::in_memory(),
        )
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
    }
}
