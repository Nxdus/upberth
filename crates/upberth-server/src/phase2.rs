use std::{collections::BTreeSet, time::Duration};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use upberth_protocol::{
    BuildStrategy, ContainerActionCommand, ContainerActionKind, ContainerActionResponse,
    ExecTaskCommand, ExecTaskResponse, ManagedServiceKind, ServerMessage, VolumeMountKind,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::generate_token,
    models::{
        ApplicationRecord, ApplicationServiceLinkRecord, ApplicationVolumeRecord,
        DeploymentRecord, FieldDiff, PreDeployDiffResponse, PreviewDeploymentRecord,
        ReleaseConfigSnapshot,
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
    pub memory_limit_mb: Option<Option<i32>>,
    pub cpu_limit: Option<Option<f32>>,
    pub pids_limit: Option<Option<i32>>,
    pub base_dir: Option<Option<String>>,
    pub watch_paths: Option<Vec<String>>,
    pub registry_id: Option<Option<Uuid>>,
    pub environment_id: Option<Uuid>,
    pub git_provider: Option<String>,
    pub git_deploy_key_id: Option<Option<Uuid>>,
    pub gpu_passthrough: Option<bool>,
    pub gpu_device_path: Option<Option<String>>,
    #[serde(default)]
    pub force_override: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
}

pub async fn update_application(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateApplicationRequest>,
) -> Result<Json<ApplicationRecord>, ApiErr> {
    if let Some(Some(mem)) = body.memory_limit_mb {
        if mem <= 0 {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "memory_limit_mb must be greater than 0",
            ));
        }
    }
    if let Some(Some(cpu)) = body.cpu_limit {
        if !cpu.is_finite() || cpu <= 0.0 {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "cpu_limit must be a positive number",
            ));
        }
    }
    if let Some(Some(pids)) = body.pids_limit {
        if pids <= 0 {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "pids_limit must be greater than 0",
            ));
        }
    }

    let base_dir = match body.base_dir {
        Some(Some(raw)) => {
            let trimmed = raw.trim().trim_matches('/').replace('\\', "/");
            if trimmed.is_empty() {
                Some(None)
            } else if raw.trim().starts_with('/')
                || trimmed.split('/').any(|seg| seg == "..")
                || trimmed.contains(':')
            {
                return Err(err_json(
                    StatusCode::BAD_REQUEST,
                    "base_dir must be a relative directory inside the repository without '..'",
                ));
            } else {
                Some(Some(trimmed))
            }
        }
        Some(None) => Some(None),
        None => None,
    };
    let watch_paths = body.watch_paths.map(|paths| {
        let mut out: Vec<String> = Vec::new();
        for p in paths {
            let cleaned = p
                .trim()
                .trim_start_matches("./")
                .trim_start_matches('/')
                .replace('\\', "/");
            if !cleaned.is_empty() && !out.contains(&cleaned) {
                out.push(cleaned);
            }
        }
        out
    });

    if let Some(Some(rid)) = body.registry_id {
        let reg = state
            .repo
            .get_registry_with_secret(sess.workspace.id, rid)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        if reg.is_none() {
            return Err(err_json(StatusCode::BAD_REQUEST, "Container registry not found"));
        }
    }
    if let Some(eid) = body.environment_id {
        let app = state
            .repo
            .get_application(sess.workspace.id, app_id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
        let envs = state
            .repo
            .list_environments(sess.workspace.id, app.project_id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        if !envs.iter().any(|e| e.id == eid) {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "Environment does not belong to this application's project",
            ));
        }
    }

    let gpu_device_path = body.gpu_device_path.map(|opt| {
        opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    });

    if let Some(Some(target_node_id)) = body.node_id {
        if let Ok(Some(current_app)) = state.repo.get_application(sess.workspace.id, app_id).await {
            if current_app.node_id != Some(target_node_id)
                && current_app.build_strategy == BuildStrategy::Compose
            {
                let env_map = crate::ports::load_app_env_map(&state, sess.workspace.id, app_id).await;
                let overrides = crate::ports::parse_saved_compose_overrides(
                    current_app.compose_port_overrides_json.as_deref(),
                );
                let mut candidates = Vec::new();
                if let Some(inline) = current_app.inline_compose_yaml.as_deref() {
                    if let Ok(parsed) = crate::ports::parse_compose_published_ports(inline, &env_map, &overrides) {
                        for p in parsed {
                            if let Some(hp) = p.effective_host_port {
                                candidates.push(crate::ports::NodePortCandidate {
                                    port: hp,
                                    protocol: p.protocol,
                                    host_ip: p.host_ip.unwrap_or_else(|| "0.0.0.0".into()),
                                    label: Some(p.service),
                                });
                            }
                        }
                    }
                } else {
                    for ov in overrides {
                        candidates.push(crate::ports::NodePortCandidate {
                            port: ov.host_port,
                            protocol: crate::ports::normalize_proto(&ov.protocol),
                            host_ip: crate::ports::normalize_host_ip(ov.host_ip.as_deref()),
                            label: Some(ov.service),
                        });
                    }
                }
                if !candidates.is_empty() {
                    crate::ports::enforce_port_candidates(
                        &state,
                        &sess,
                        target_node_id,
                        &candidates,
                        &crate::ports::PortExclusion {
                            application_id: Some(app_id),
                            ..Default::default()
                        },
                        body.force_override,
                        body.override_reason.as_deref(),
                        "app_node_switch",
                    )
                    .await?;
                }
            }
        }
    }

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
            body.memory_limit_mb,
            body.cpu_limit,
            body.pids_limit,
            base_dir,
            watch_paths,
            body.registry_id,
            body.environment_id,
            body.git_provider,
            body.git_deploy_key_id,
            body.gpu_passthrough,
            gpu_device_path,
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

    let mut volumes: Vec<String> = state
        .repo
        .list_application_volumes(app.workspace_id, app.id)
        .await?
        .into_iter()
        .map(|v| format!("{}:{}", v.kind.as_str(), v.mount_path))
        .collect();
    volumes.sort();

    Ok((
        ReleaseConfigSnapshot {
            build_strategy: app.build_strategy.as_str().into(),
            git_repository: app.git_repository.clone(),
            git_branch: app.git_branch.clone(),
            image: app.image.clone(),
            dockerfile_path: app.dockerfile_path.clone(),
            compose_path: app.compose_path.clone(),
            inline_compose_sha256: app
                .inline_compose_yaml
                .as_deref()
                .map(crate::crypto::sha256_hex),
            healthcheck_path: app.healthcheck_path.clone(),
            container_port: app.container_port,
            domains,
            memory_limit_mb: app.memory_limit_mb,
            cpu_limit: app.cpu_limit,
            pids_limit: app.pids_limit,
            volumes,
            base_dir: app.base_dir.clone(),
            watch_paths: app.watch_paths.clone(),
            registry_id: app.registry_id,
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
            "inline_compose_sha256",
            prev.inline_compose_sha256,
            current_snap.inline_compose_sha256,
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
        compare_field(
            &mut changed_fields,
            "memory_limit_mb",
            prev.memory_limit_mb.map(|v| v.to_string()),
            current_snap.memory_limit_mb.map(|v| v.to_string()),
        );
        compare_field(
            &mut changed_fields,
            "cpu_limit",
            prev.cpu_limit.map(|v| v.to_string()),
            current_snap.cpu_limit.map(|v| v.to_string()),
        );
        compare_field(
            &mut changed_fields,
            "pids_limit",
            prev.pids_limit.map(|v| v.to_string()),
            current_snap.pids_limit.map(|v| v.to_string()),
        );
        compare_field(
            &mut changed_fields,
            "volumes",
            Some(prev.volumes.join(", ")),
            Some(current_snap.volumes.join(", ")),
        );
        compare_field(
            &mut changed_fields,
            "base_dir",
            prev.base_dir,
            current_snap.base_dir,
        );
        compare_field(
            &mut changed_fields,
            "watch_paths",
            Some(prev.watch_paths.join(", ")),
            Some(current_snap.watch_paths.join(", ")),
        );
        compare_field(
            &mut changed_fields,
            "registry_id",
            prev.registry_id.map(|id| id.to_string()),
            current_snap.registry_id.map(|id| id.to_string()),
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

#[derive(Debug, Serialize)]
pub struct ApplicationVolumesResponse {
    pub volumes: Vec<ApplicationVolumeRecord>,
}

#[derive(Debug, Deserialize)]
pub struct UpsertVolumeRequest {
    pub kind: VolumeMountKind,
    pub name: String,
    pub host_path: Option<String>,
    pub mount_path: String,
    pub file_content: Option<String>,
    #[serde(default)]
    pub read_only: bool,
}

pub async fn list_volumes(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ApplicationVolumesResponse>, ApiErr> {
    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    let volumes = state
        .repo
        .list_application_volumes(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(ApplicationVolumesResponse { volumes }))
}

pub async fn upsert_volume(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpsertVolumeRequest>,
) -> Result<Json<ApplicationVolumeRecord>, ApiErr> {
    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Volume name is required"));
    }
    let mount_path = body.mount_path.trim().to_string();
    if !mount_path.starts_with('/') || mount_path.contains("..") {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "mount_path must be an absolute path inside the container without '..'",
        ));
    }

    let host_path = match body.kind {
        VolumeMountKind::Bind => {
            let hp = body
                .host_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    err_json(
                        StatusCode::BAD_REQUEST,
                        "host_path is required for bind mounts",
                    )
                })?;
            if !hp.starts_with('/') && !hp.contains(':') {
                return Err(err_json(
                    StatusCode::BAD_REQUEST,
                    "host_path must be an absolute path on the host",
                ));
            }
            Some(hp.to_string())
        }
        _ => None,
    };

    let file_content = match body.kind {
        VolumeMountKind::File => Some(body.file_content.unwrap_or_default()),
        _ => None,
    };

    let saved = state
        .repo
        .upsert_application_volume(
            sess.workspace.id,
            app_id,
            body.kind,
            name,
            host_path,
            mount_path,
            file_content,
            body.read_only,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(saved))
}

pub async fn delete_volume(
    AuthUser(sess): AuthUser,
    Path((app_id, volume_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    let deleted = state
        .repo
        .delete_application_volume(sess.workspace.id, app_id, volume_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Volume mount not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
pub struct ServiceLinksResponse {
    pub links: Vec<ApplicationServiceLinkRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateServiceLinkRequest {
    pub service_id: Uuid,
    pub env_var_key: Option<String>,
}

fn default_env_key_for_service(kind: ManagedServiceKind) -> &'static str {
    match kind {
        ManagedServiceKind::Postgres
        | ManagedServiceKind::Mysql
        | ManagedServiceKind::Mariadb => "DATABASE_URL",
        ManagedServiceKind::Mongodb => "MONGODB_URI",
        ManagedServiceKind::Redis | ManagedServiceKind::Valkey => "REDIS_URL",
        ManagedServiceKind::Seaweedfs => "S3_ENDPOINT",
        ManagedServiceKind::Meilisearch => "MEILISEARCH_URL",
    }
}

pub async fn list_service_links(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ServiceLinksResponse>, ApiErr> {
    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    let links = state
        .ops
        .list_service_links(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(ServiceLinksResponse { links }))
}

pub async fn create_service_link(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateServiceLinkRequest>,
) -> Result<Json<ApplicationServiceLinkRecord>, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, body.service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Managed service not found"))?;

    let env_key = body
        .env_var_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| default_env_key_for_service(svc.record.kind).to_string());

    if !env_key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "env_var_key must contain only ASCII letters, digits, or underscores",
        ));
    }

    let link = state
        .ops
        .upsert_service_link(sess.workspace.id, app_id, body.service_id, env_key)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Managed service not found"))?;

    Ok(Json(link))
}

pub async fn delete_service_link(
    AuthUser(sess): AuthUser,
    Path((app_id, service_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let deleted = state
        .ops
        .delete_service_link(sess.workspace.id, app_id, service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Service link not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn rollback_deployment(
    AuthUser(sess): AuthUser,
    Path((app_id, target_dep_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<DeploymentRecord>), ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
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
            no_cache: false,
        },
    )
    .await?;

    Ok((StatusCode::ACCEPTED, Json(deployment)))
}

pub async fn container_action(
    AuthUser(sess): AuthUser,
    Path((app_id, action_name)): Path<(Uuid, String)>,
    State(state): State<AppState>,
    Query(target): Query<ComposeServiceTarget>,
) -> Result<Json<ContainerActionResponse>, ApiErr> {
    if !matches!(action_name.as_str(), "logs" | "stats") {
        crate::phase4::require_min_role(&sess, "developer")?;
    }
    let action = ContainerActionKind::parse(&action_name).ok_or_else(|| {
        err_json(
            StatusCode::BAD_REQUEST,
            "Unsupported action; expected restart, stop, start, inspect, logs, or stats",
        )
    })?;

    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|err| err_json(StatusCode::INTERNAL_SERVER_ERROR, err))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    if app.build_strategy == BuildStrategy::Compose {
        let include_stopped = !matches!(action, ContainerActionKind::Logs | ContainerActionKind::Stats);
        if matches!(
            action,
            ContainerActionKind::Restart | ContainerActionKind::Stop | ContainerActionKind::Start
        ) {
            let (node_id, containers) =
                resolve_compose_containers(&state, &app, target.service.as_deref(), include_stopped)
                    .await?;
            if action == ContainerActionKind::Start {
                let env_map = crate::ports::load_app_env_map(&state, sess.workspace.id, app.id).await;
                let overrides = crate::ports::parse_saved_compose_overrides(
                    app.compose_port_overrides_json.as_deref(),
                );
                let mut candidates = Vec::new();
                if let Some(inline) = app.inline_compose_yaml.as_deref() {
                    if let Ok(parsed) =
                        crate::ports::parse_compose_published_ports(inline, &env_map, &overrides)
                    {
                        for p in parsed {
                            if target
                                .service
                                .as_deref()
                                .is_some_and(|s| s != p.service)
                            {
                                continue;
                            }
                            if let Some(hp) = p.effective_host_port {
                                candidates.push(crate::ports::NodePortCandidate {
                                    port: hp,
                                    protocol: p.protocol,
                                    host_ip: p.host_ip.unwrap_or_else(|| "0.0.0.0".into()),
                                    label: Some(p.service),
                                });
                            }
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
                            application_id: Some(app.id),
                            container_names: containers.clone(),
                            compose_project: Some(crate::compose::default_project_name(&app, None)),
                            ..Default::default()
                        },
                        false,
                        None,
                        "compose_start",
                    )
                    .await?;
                }
            }
            let mut outputs = Vec::new();
            let mut errors = Vec::new();
            let mut last_request_id = Uuid::new_v4();
            for container_name in containers {
                let resp =
                    send_container_action(&state, node_id, container_name, action).await?;
                last_request_id = resp.request_id;
                if !resp.output.trim().is_empty() {
                    outputs.push(resp.output);
                }
                if !resp.success {
                    if let Some(err) = resp.error {
                        errors.push(err);
                    }
                }
            }
            return Ok(Json(ContainerActionResponse {
                request_id: last_request_id,
                success: errors.is_empty(),
                output: outputs.join("\n"),
                error: if errors.is_empty() {
                    None
                } else {
                    Some(errors.join("\n"))
                },
            }));
        }

        let (node_id, container_name) =
            resolve_compose_container(&state, &app, target.service.as_deref(), include_stopped)
                .await?;
        return Ok(Json(
            send_container_action(&state, node_id, container_name, action).await?,
        ));
    }

    let (node_id, container_name) = resolve_active_container(&state, &app).await?;
    let resp = send_container_action(&state, node_id, container_name, action).await?;
    state.emit_event("containers", Some(sess.workspace.id), Some(node_id), Some(app.id));
    state.emit_event("applications", Some(sess.workspace.id), Some(node_id), Some(app.id));
    Ok(Json(resp))
}

async fn send_container_action(
    state: &AppState,
    node_id: Uuid,
    container_name: String,
    action: ContainerActionKind,
) -> Result<ContainerActionResponse, ApiErr> {
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_action(request_id).await;

    if let Err(err) = state
        .send_to_node(
            node_id,
            ServerMessage::ContainerAction(ContainerActionCommand {
                request_id,
                container_name,
                action,
            }),
        )
        .await
    {
        state.pending_actions.write().await.remove(&request_id);
        return Err(err_json(StatusCode::SERVICE_UNAVAILABLE, err));
    }

    let response = tokio::time::timeout(Duration::from_secs(15), rx).await;
    state.pending_actions.write().await.remove(&request_id);
    match response {
        Ok(Ok(resp)) => Ok(resp),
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

#[derive(Deserialize)]
pub struct ComposeServiceTarget {
    service: Option<String>,
}

pub async fn create_terminal_ticket(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Query(target): Query<ComposeServiceTarget>,
) -> Result<Json<TerminalTicketResponse>, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let app = state.repo.get_application(sess.workspace.id, app_id).await
        .map_err(|err| err_json(StatusCode::INTERNAL_SERVER_ERROR, err))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    let (node_id, container_name) = if app.build_strategy == BuildStrategy::Compose {
        let name = target.service.ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Select a Compose service"))?;
        resolve_compose_container(&state, &app, Some(&name), false).await?
    } else {
        resolve_active_container(&state, &app).await?
    };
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

#[derive(Debug, Deserialize)]
pub struct ExecApplicationRequest {
    pub command: String,
    pub service: Option<String>,
    pub timeout_secs: Option<u64>,
    pub max_output_bytes: Option<usize>,
}

/// Runs a bounded, non-interactive command inside a running application container.
pub async fn exec_application_command(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<ExecApplicationRequest>,
) -> Result<Json<ExecTaskResponse>, ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let command = body.command.trim();
    if command.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "command is required"));
    }
    let timeout_secs = body.timeout_secs.unwrap_or(30).clamp(1, 300);
    let max_output_bytes = body.max_output_bytes.unwrap_or(65_536).clamp(1_024, 65_536);

    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|err| err_json(StatusCode::INTERNAL_SERVER_ERROR, err))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let (node_id, container_name) = if app.build_strategy == BuildStrategy::Compose {
        let name = body
            .service
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Select a Compose service"))?;
        resolve_compose_container(&state, &app, Some(name), false).await?
    } else {
        resolve_active_container(&state, &app).await?
    };

    let run_id = Uuid::new_v4();
    let rx = state.register_pending_exec_task(run_id).await;
    if let Err(err) = state
        .send_to_node(
            node_id,
            ServerMessage::ExecTask(ExecTaskCommand {
                run_id,
                container_name: container_name.clone(),
                command: command.to_string(),
                timeout_secs: Some(timeout_secs),
                max_output_bytes: Some(max_output_bytes),
            }),
        )
        .await
    {
        state.pending_exec_tasks.write().await.remove(&run_id);
        return Err(err_json(StatusCode::SERVICE_UNAVAILABLE, err));
    }

    let resp = match tokio::time::timeout(Duration::from_secs(timeout_secs + 5), rx).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => {
            return Err(err_json(
                StatusCode::BAD_GATEWAY,
                "Node agent disconnected before returning exec output",
            ))
        }
        Err(_) => {
            state.pending_exec_tasks.write().await.remove(&run_id);
            return Err(err_json(
                StatusCode::GATEWAY_TIMEOUT,
                format!("Exec command timed out after {timeout_secs}s"),
            ));
        }
    };

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "application.exec",
            "application",
            app.id.to_string(),
            serde_json::json!({
                "container_name": container_name,
                "service": body.service,
                "timeout_secs": timeout_secs,
                "exit_code": resp.exit_code,
                "timed_out": resp.timed_out,
            }),
        )
        .await;

    Ok(Json(resp))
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

async fn resolve_compose_containers(
    state: &AppState,
    app: &ApplicationRecord,
    service_name: Option<&str>,
    include_stopped: bool,
) -> Result<(Uuid, Vec<String>), ApiErr> {
    let (node_id, project) = crate::compose::active_project(state, app)
        .await
        .map_err(|err| err_json(StatusCode::INTERNAL_SERVER_ERROR, err))?
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Deploy the Compose application first"))?;
    let containers: Vec<String> =
        crate::compose::project_services(state, node_id, project, include_stopped)
            .await?
            .into_iter()
            .filter(|service| service_name.is_none_or(|name| service.name == name))
            .filter_map(|service| service.container_id)
            .collect();
    if containers.is_empty() {
        return Err(err_json(
            StatusCode::NOT_FOUND,
            if service_name.is_some() {
                "The selected Compose service was not found"
            } else if include_stopped {
                "No Compose service containers were found"
            } else {
                "No Compose services are running"
            },
        ));
    }
    Ok((node_id, containers))
}

async fn resolve_compose_container(
    state: &AppState,
    app: &ApplicationRecord,
    service_name: Option<&str>,
    include_stopped: bool,
) -> Result<(Uuid, String), ApiErr> {
    let (node_id, containers) =
        resolve_compose_containers(state, app, service_name, include_stopped).await?;
    Ok((node_id, containers.into_iter().next().unwrap()))
}

async fn resolve_active_container(
    state: &AppState,
    app: &ApplicationRecord,
) -> Result<(Uuid, String), ApiErr> {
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
        .get_deployment(app.workspace_id, dep_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Active deployment not found"))?;

    let container_name = dep
        .container_name
        .unwrap_or_else(|| format!("{}-{}", app.slug, &dep.id.to_string()[..8]));

    Ok((node_id, container_name))
}

#[cfg(test)]
mod tests {
    use super::ContainerActionKind;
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
                ..ServerConfig::test_default()
            },
            Repository::in_memory(),
        )
    }

    #[tokio::test]
    async fn compose_runtime_logs_and_metrics_target_the_selected_running_container() {
        let state = test_state();
        let session = state
            .repo
            .bootstrap_admin_and_workspace("owner@upberth.dev", "Owner", "unused", "Main")
            .await
            .unwrap();
        let workspace_id = session.workspace.id;
        let project = state
            .repo
            .create_project(workspace_id, "Shop", "")
            .await
            .unwrap();
        let node_id = Uuid::new_v4();
        let app = state
            .repo
            .create_application(crate::repo::CreateApplicationInput {
                workspace_id,
                project_id: project.id,
                environment_id: project.default_environment_id,
                node_id: Some(node_id),
                slug: "shop".into(),
                name: "Shop".into(),
                build_strategy: upberth_protocol::BuildStrategy::Compose,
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
                healthcheck_path: None,
                container_port: 3000,
                webhook_secret: None,
            })
            .await
            .unwrap();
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
        let project_name = format!("upberth-{}", app.id.simple());
        state
            .repo
            .update_deployment_status(
                deployment.id,
                DeploymentPhase::Running,
                Some(&format!("compose:{project_name}")),
                None,
            )
            .await
            .unwrap();

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        state.agent_channels.write().await.insert(node_id, tx);
        let agent_state = state.clone();
        let agent = tokio::spawn(async move {
            for (expected_action, output) in [
                (ContainerActionKind::Logs, "front logs"),
                (ContainerActionKind::Stats, r#"{"CPUPerc":"0.25%"}"#),
            ] {
                let Some(upberth_protocol::ServerMessage::DetectComposeServices {
                    request_id,
                    project,
                    include_stopped: false,
                }) = rx.recv().await
                else {
                    panic!("Expected to resolve containers from the active Compose project");
                };
                assert_eq!(project.name, project_name);
                agent_state.resolve_pending_action(upberth_protocol::ContainerActionResponse {
                    request_id,
                    success: true,
                    output: r#"[{"name":"back","container_id":"back-id","ports":[]},{"name":"front","container_id":"front-id","ports":[]}]"#.into(),
                    error: None,
                }).await;
                let Some(upberth_protocol::ServerMessage::ContainerAction(action)) = rx.recv().await
                else {
                    panic!("Expected a container action request");
                };
                assert_eq!(action.action, expected_action);
                assert_eq!(action.container_name, "front-id");
                agent_state
                    .resolve_pending_action(upberth_protocol::ContainerActionResponse {
                        request_id: action.request_id,
                        success: true,
                        output: output.into(),
                        error: None,
                    })
                    .await;
            }
            let Some(upberth_protocol::ServerMessage::DetectComposeServices {
                request_id,
                project,
                include_stopped: true,
            }) = rx.recv().await
            else {
                panic!("Expected restart to resolve all Compose project containers");
            };
            assert_eq!(project.name, project_name);
            agent_state.resolve_pending_action(upberth_protocol::ContainerActionResponse {
                request_id,
                success: true,
                output: r#"[{"name":"back","container_id":"back-id","ports":[]},{"name":"front","container_id":"front-id","ports":[]}]"#.into(),
                error: None,
            }).await;
            for expected_container in ["back-id", "front-id"] {
                let Some(upberth_protocol::ServerMessage::ContainerAction(action)) = rx.recv().await
                else {
                    panic!("Expected restart container action for {expected_container}");
                };
                assert_eq!(action.action, ContainerActionKind::Restart);
                assert_eq!(action.container_name, expected_container);
                agent_state
                    .resolve_pending_action(upberth_protocol::ContainerActionResponse {
                        request_id: action.request_id,
                        success: true,
                        output: expected_container.into(),
                        error: None,
                    })
                    .await;
            }
        });
        for (action, output) in [("logs", "front logs"), ("stats", r#"{"CPUPerc":"0.25%"}"#)] {
            let axum::Json(response) = super::container_action(
                crate::auth::AuthUser(session.clone()),
                axum::extract::Path((app.id, action.into())),
                axum::extract::State(state.clone()),
                axum::extract::Query(super::ComposeServiceTarget {
                    service: Some("front".into()),
                }),
            )
            .await
            .unwrap();
            assert_eq!(response.output, output);
        }
        let axum::Json(restart_response) = super::container_action(
            crate::auth::AuthUser(session.clone()),
            axum::extract::Path((app.id, "restart".into())),
            axum::extract::State(state.clone()),
            axum::extract::Query(super::ComposeServiceTarget { service: None }),
        )
        .await
        .unwrap();
        assert!(restart_response.success);
        assert_eq!(restart_response.output, "back-id\nfront-id");
        agent.await.unwrap();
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
