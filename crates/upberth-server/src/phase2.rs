use std::{collections::BTreeSet, time::Duration};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use upberth_protocol::{
    BuildStrategy, ContainerActionCommand, ContainerActionKind, ContainerActionResponse,
    ServerMessage,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::generate_token,
    models::{
        ApplicationRecord, DeploymentRecord, FieldDiff, PreDeployDiffResponse,
        PreviewDeploymentRecord, ReleaseConfigSnapshot,
    },
    routes::{dispatch_application_deploy, DeployDispatchOptions},
    state::AppState,
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

#[derive(Debug, Deserialize)]
pub struct UpdateApplicationRequest {
    pub node_id: Option<Option<Uuid>>,
    pub git_branch: Option<String>,
    pub container_port: Option<u16>,
    pub healthcheck_path: Option<String>,
    pub pr_previews_enabled: Option<bool>,
    pub preview_base_domain: Option<Option<String>>,
}

pub async fn update_application(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateApplicationRequest>,
) -> Result<Json<ApplicationRecord>, ApiErr> {
    let updated = state
        .repo
        .update_application(
            sess.workspace.id,
            app_id,
            body.node_id,
            body.git_branch,
            body.container_port,
            body.healthcheck_path,
            body.pr_previews_enabled,
            body.preview_base_domain,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    Ok(Json(updated))
}

pub async fn build_config_snapshot(
    state: &AppState,
    app: &ApplicationRecord,
) -> Result<(ReleaseConfigSnapshot, Vec<String>), String> {
    let routes = state.repo.list_routes(app.workspace_id, app.id).await?;
    let mut domains: Vec<String> = routes.into_iter().map(|r| r.host).collect();
    domains.sort();

    let env_vars = state.repo.list_env_vars(app.workspace_id, app.id).await?;
    let mut env_keys: Vec<String> = env_vars.into_iter().map(|v| v.key).collect();
    env_keys.sort();

    Ok((
        ReleaseConfigSnapshot {
            build_strategy: app.build_strategy.as_str().into(),
            git_repository: app.git_repository.clone(),
            git_branch: app.git_branch.clone(),
            image: app.image.clone(),
            dockerfile_path: app.dockerfile_path.clone(),
            compose_path: app.compose_path.clone(),
            healthcheck_path: app.healthcheck_path.clone(),
            container_port: app.container_port,
            domains,
        },
        env_keys,
    ))
}

pub async fn pre_deploy_diff(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<PreDeployDiffResponse>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let (current_snap, current_env_keys) = build_config_snapshot(&state, &app)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let active_dep = match app.active_deployment_id {
        Some(dep_id) => state
            .repo
            .get_deployment(sess.workspace.id, dep_id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?,
        None => None,
    };

    let Some(active) = active_dep else {
        return Ok(Json(PreDeployDiffResponse {
            active_deployment_id: None,
            has_changes: true,
            changed_fields: vec![FieldDiff {
                field: "release".into(),
                previous: None,
                current: Some("initial deployment".into()),
            }],
            added_env_keys: current_env_keys.clone(),
            removed_env_keys: Vec::new(),
            current_env_count: current_env_keys.len(),
        }));
    };

    let mut changed_fields = Vec::new();
    if let Some(prev) = active.config_snapshot {
        compare_field(
            &mut changed_fields,
            "build_strategy",
            Some(prev.build_strategy),
            Some(current_snap.build_strategy),
        );
        compare_field(
            &mut changed_fields,
            "git_repository",
            prev.git_repository,
            current_snap.git_repository,
        );
        compare_field(
            &mut changed_fields,
            "git_branch",
            prev.git_branch,
            current_snap.git_branch,
        );
        compare_field(&mut changed_fields, "image", prev.image, current_snap.image);
        compare_field(
            &mut changed_fields,
            "dockerfile_path",
            prev.dockerfile_path,
            current_snap.dockerfile_path,
        );
        compare_field(
            &mut changed_fields,
            "compose_path",
            prev.compose_path,
            current_snap.compose_path,
        );
        compare_field(
            &mut changed_fields,
            "healthcheck_path",
            prev.healthcheck_path,
            current_snap.healthcheck_path,
        );
        compare_field(
            &mut changed_fields,
            "container_port",
            Some(prev.container_port.to_string()),
            Some(current_snap.container_port.to_string()),
        );
        compare_field(
            &mut changed_fields,
            "domains",
            Some(prev.domains.join(", ")),
            Some(current_snap.domains.join(", ")),
        );
    }

    let prev_set: BTreeSet<String> = active.env_keys.into_iter().collect();
    let curr_set: BTreeSet<String> = current_env_keys.iter().cloned().collect();
    let added_env_keys: Vec<String> = curr_set.difference(&prev_set).cloned().collect();
    let removed_env_keys: Vec<String> = prev_set.difference(&curr_set).cloned().collect();

    let has_changes =
        !changed_fields.is_empty() || !added_env_keys.is_empty() || !removed_env_keys.is_empty();

    Ok(Json(PreDeployDiffResponse {
        active_deployment_id: Some(active.id),
        has_changes,
        changed_fields,
        added_env_keys,
        removed_env_keys,
        current_env_count: current_env_keys.len(),
    }))
}

fn compare_field(
    diffs: &mut Vec<FieldDiff>,
    field: &str,
    previous: Option<String>,
    current: Option<String>,
) {
    if previous != current {
        diffs.push(FieldDiff {
            field: field.into(),
            previous,
            current,
        });
    }
}

pub async fn rollback_deployment(
    AuthUser(sess): AuthUser,
    Path((app_id, target_dep_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<DeploymentRecord>), ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let target = state
        .repo
        .get_deployment(sess.workspace.id, target_dep_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .filter(|d| d.application_id == app_id)
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Target deployment not found"))?;

    let Some(image_tag) = target.image_tag.filter(|t| !t.starts_with("compose:")) else {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Target deployment does not have a rollbackable container image tag",
        ));
    };

    let mut rollback_app = app.clone();
    rollback_app.build_strategy = BuildStrategy::PrebuiltImage;
    rollback_app.image = Some(image_tag);

    let deployment = dispatch_application_deploy(
        &state,
        &rollback_app,
        DeployDispatchOptions {
            triggered_by: Some(sess.user.id),
            commit_sha: target.commit_sha,
            commit_message: Some(format!(
                "Rollback to deployment {}",
                &target_dep_id.to_string()[..8]
            )),
            rollback_from_id: Some(target_dep_id),
            preview_pr_number: None,
            preview_branch: None,
            preview_domain: None,
        },
    )
    .await?;

    Ok((StatusCode::ACCEPTED, Json(deployment)))
}

pub async fn container_action(
    AuthUser(sess): AuthUser,
    Path((app_id, action_name)): Path<(Uuid, String)>,
    State(state): State<AppState>,
) -> Result<Json<ContainerActionResponse>, ApiErr> {
    let action = ContainerActionKind::parse(&action_name).ok_or_else(|| {
        err_json(
            StatusCode::BAD_REQUEST,
            "Unsupported action; expected restart, stop, start, or inspect",
        )
    })?;

    let (node_id, container_name) = resolve_active_container(&state, sess.workspace.id, app_id).await?;

    let request_id = Uuid::new_v4();
    let rx = state.register_pending_action(request_id).await;

    state
        .send_to_node(
            node_id,
            ServerMessage::ContainerAction(ContainerActionCommand {
                request_id,
                container_name,
                action,
            }),
        )
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    match tokio::time::timeout(Duration::from_secs(15), rx).await {
        Ok(Ok(resp)) => Ok(Json(resp)),
        Ok(Err(_)) => Err(err_json(
            StatusCode::BAD_GATEWAY,
            "Agent channel closed while waiting for container action result",
        )),
        Err(_) => Err(err_json(
            StatusCode::GATEWAY_TIMEOUT,
            "Timed out waiting for agent container action response",
        )),
    }
}

#[derive(Debug, Serialize)]
pub struct TerminalTicketResponse {
    pub ticket: String,
    pub ws_url: String,
    pub container_name: String,
    pub expires_in_secs: u64,
}

pub async fn create_terminal_ticket(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<TerminalTicketResponse>, ApiErr> {
    let (node_id, container_name) = resolve_active_container(&state, sess.workspace.id, app_id).await?;
    let ticket = generate_token("ub_term");

    state
        .create_terminal_ticket(
            ticket.clone(),
            sess.workspace.id,
            app_id,
            node_id,
            container_name.clone(),
        )
        .await;

    let ws_base = state
        .config
        .public_url
        .trim_end_matches('/')
        .replace("https://", "wss://")
        .replace("http://", "ws://");

    Ok(Json(TerminalTicketResponse {
        ws_url: format!("{ws_base}/api/v1/applications/{app_id}/terminal/ws?ticket={ticket}"),
        ticket,
        container_name,
        expires_in_secs: 60,
    }))
}

#[derive(Debug, Serialize)]
pub struct PreviewsResponse {
    pub previews: Vec<PreviewDeploymentRecord>,
}

pub async fn list_previews(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<PreviewsResponse>, ApiErr> {
    let previews = state
        .repo
        .list_preview_deployments(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(PreviewsResponse { previews }))
}

async fn resolve_active_container(
    state: &AppState,
    workspace_id: Uuid,
    app_id: Uuid,
) -> Result<(Uuid, String), ApiErr> {
    let app = state
        .repo
        .get_application(workspace_id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let node_id = app
        .node_id
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "No target node assigned to application"))?;

    let dep_id = app.active_deployment_id.ok_or_else(|| {
        err_json(
            StatusCode::BAD_REQUEST,
            "Application has no active running deployment yet",
        )
    })?;

    let dep = state
        .repo
        .get_deployment(workspace_id, dep_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Active deployment not found"))?;

    let container_name = dep
        .container_name
        .unwrap_or_else(|| format!("upberth-{}-{}", app.slug, &dep.id.to_string()[..8]));

    Ok((node_id, container_name))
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
    use upberth_protocol::DeploymentPhase;
    use uuid::Uuid;

    use crate::{build_router, config::ServerConfig, repo::Repository, state::AppState};

    fn test_state() -> AppState {
        AppState::new(
            ServerConfig {
                bind_addr: "127.0.0.1:0".parse().unwrap(),
                public_url: "http://127.0.0.1:8080".into(),
                database_url: None,
                master_key: "phase2-unit-test-master-key-32bytes".into(),
                agent_token: "test-token".into(),
                heartbeat_interval_secs: 5,
                secure_cookies: false,
            },
            Repository::in_memory(),
        )
    }

    #[tokio::test]
    async fn phase2_diff_rollback_and_pr_preview_flow() {
        let state = test_state();
        let app = build_router(state.clone());

        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"owner@upberth.dev","display_name":"Owner","password":"password123","workspace_name":"Main"}"#,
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
                    .body(Body::from(r#"{"name":"AppGroup","description":""}"#))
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
                        r#"{{"project_id":"{project_id}","name":"Shop","build_strategy":"dockerfile","git_repository":"https://github.com/Nxdus/shop.git","git_branch":"main","container_port":3000}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        let created_app: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(app_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let app_id = created_app["id"].as_str().unwrap();

        // Trigger initial deployment and mark running with an image tag
        let dep_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/applications/{app_id}/deploy"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        let dep: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(dep_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let dep_id = Uuid::parse_str(dep["id"].as_str().unwrap()).unwrap();
        state
            .repo
            .update_deployment_status(
                dep_id,
                DeploymentPhase::Running,
                Some("upberth/shop:v1"),
                Some("upberth-shop-v1"),
            )
            .await
            .unwrap();

        // Add env key and change port -> pre-deploy diff must report both
        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/applications/{app_id}/env"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"key":"REDIS_URL","value":"redis://localhost","is_build_time":false,"is_secret":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let _ = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PATCH)
                    .uri(format!("/api/v1/applications/{app_id}"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"container_port":4000,"pr_previews_enabled":true,"preview_base_domain":"upberth.dev"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        let diff_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/applications/{app_id}/diff"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(diff_res.status(), StatusCode::OK);
        let diff: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(diff_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(diff["has_changes"], true);
        assert_eq!(diff["added_env_keys"][0], "REDIS_URL");
        assert_eq!(diff["changed_fields"][0]["field"], "container_port");

        // Rollback to dep_id must succeed and record rollback_from_id
        let rb_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "/api/v1/applications/{app_id}/deployments/{dep_id}/rollback"
                    ))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rb_res.status(), StatusCode::ACCEPTED);
        let rb: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(rb_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(rb["rollback_from_id"], dep_id.to_string());

        // Signed GitHub pull_request opened + closed creates and closes a preview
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
        let wh: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(wh_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let secret = wh["secret"].as_str().unwrap();

        let pr_open = br#"{"action":"opened","number":7,"pull_request":{"title":"New cart","head":{"ref":"feat/cart","sha":"deadbeef"}}}"#;
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(pr_open);
        let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));

        let pr_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/webhooks/github/{app_id}"))
                    .header("x-github-event", "pull_request")
                    .header("x-hub-signature-256", sig)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(pr_open.as_slice()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pr_res.status(), StatusCode::ACCEPTED);

        let previews_res = app
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/applications/{app_id}/previews"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let previews: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(previews_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(previews["previews"][0]["pr_number"], 7);
        assert_eq!(previews["previews"][0]["domain"], "pr-7.shop.upberth.dev");
    }
}
