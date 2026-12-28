use std::time::Duration;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Datelike, Timelike, Utc};
use serde::{Deserialize, Serialize};
use upberth_protocol::{
    BackupRestoreCommand, BackupRunCommand, ContainerActionCommand, ContainerActionKind,
    ContainerActionResponse, DockerPruneCommand, DockerPruneResponse, HostMetrics,
    ManagedServiceKind, ProvisionServiceCommand, ServerMessage,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::generate_token,
    models::EncryptedSecret,
    notifier::send_notification,
    ops_store::{
        AlertDetail, AlertEventRecord, AlertRuleRecord, BackupPolicyRecord, BackupPolicyWithSecrets,
        BackupRunRecord, DockerCleanupPolicyRecord, ManagedServiceRecord, MetricSampleRecord,
        NotificationChannelPublic, NotificationChannelRow, ServiceConfigUpdate,
    },
    repo::slugify,
    s3::{self, S3Credentials, S3Target},
    state::AppState,
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

pub(crate) fn require_infrastructure_editor(role: &str) -> Result<(), ApiErr> {
    if crate::team_store::role_rank(role) < crate::team_store::role_rank("developer") {
        return Err(err_json(StatusCode::FORBIDDEN, "This action requires a developer role or higher"));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn infrastructure_actions_require_an_editor() {
    for role in ["viewer", "unknown"] {
        assert_eq!(require_infrastructure_editor(role).unwrap_err().0, StatusCode::FORBIDDEN);
    }
    for role in ["developer", "admin", "owner"] {
        assert!(require_infrastructure_editor(role).is_ok());
    }
}

#[derive(Debug, Serialize)]
pub struct ServicesResponse {
    pub services: Vec<ManagedServiceRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateServiceRequest {
    pub name: String,
    pub kind: ManagedServiceKind,
    pub project_id: Option<Uuid>,
    pub node_id: Option<Uuid>,
    pub host_port: Option<u16>,
    pub image: Option<String>,
    pub database_name: Option<String>,
    #[serde(default)]
    pub force_override: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
}

pub async fn list_services(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<ServicesResponse>, ApiErr> {
    let services = state
        .ops
        .list_services(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(ServicesResponse { services }))
}

pub async fn create_service(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateServiceRequest>,
) -> Result<(StatusCode, Json<ManagedServiceRecord>), ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    if body.name.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Service name is required"));
    }

    if let Some(node_id) = body.node_id.filter(|_| state.repo.is_postgres()) {
        let nodes = state
            .repo
            .list_workspace_nodes(sess.workspace.id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        if !nodes.iter().any(|node| node.id == node_id) {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "Select a node enrolled in this workspace.",
            ));
        }
    }

    let id = Uuid::new_v4();
    let slug = format!("{}-{}", slugify(&body.name), &id.to_string()[..6]);
    let host_port = body
        .host_port
        .unwrap_or_else(|| body.kind.default_port())
        .max(1);
    if let Some(node_id) = body.node_id {
        crate::ports::enforce_port_candidates(
            &state,
            &sess,
            node_id,
            &[crate::ports::NodePortCandidate {
                port: host_port,
                protocol: "tcp".into(),
                host_ip: "127.0.0.1".into(),
                label: Some(body.name.clone()),
            }],
            &crate::ports::PortExclusion::default(),
            body.force_override,
            body.override_reason.as_deref(),
            "create_service",
        )
        .await?;
    }
    let image = body
        .image
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| body.kind.default_image().into());
    let username = "upberth".to_string();
    let password = generate_token("ub_svc");
    let database_name = body
        .database_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "app".into());
    let container_name = format!("upberth-svc-{slug}");

    let connection_uri = match body.kind {
        ManagedServiceKind::Postgres => {
            format!("postgresql://{username}:{password}@127.0.0.1:{host_port}/{database_name}")
        }
        ManagedServiceKind::Redis | ManagedServiceKind::Valkey => {
            format!("redis://:{password}@127.0.0.1:{host_port}")
        }
        ManagedServiceKind::Seaweedfs | ManagedServiceKind::Meilisearch => {
            format!("http://127.0.0.1:{host_port}")
        }
        ManagedServiceKind::Mysql | ManagedServiceKind::Mariadb => {
            format!("mysql://{username}:{password}@127.0.0.1:{host_port}/{database_name}")
        }
        ManagedServiceKind::Mongodb => {
            format!("mongodb://{username}:{password}@127.0.0.1:{host_port}/{database_name}?authSource=admin")
        }
    };

    let cred_aad = format!("{}:{}:svc_cred", sess.workspace.id, id);
    let (cred_ct, cred_nonce) = state
        .secrets
        .encrypt(&password, &cred_aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let uri_aad = format!("{}:{}:svc_uri", sess.workspace.id, id);
    let (uri_ct, uri_nonce) = state
        .secrets
        .encrypt(&connection_uri, &uri_aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let initial_status = if body.node_id.is_some() {
        "provisioning"
    } else {
        "stopped"
    };

    let record = ManagedServiceRecord {
        id,
        workspace_id: sess.workspace.id,
        project_id: body.project_id,
        node_id: body.node_id,
        kind: body.kind,
        slug: slug.clone(),
        name: body.name.trim().into(),
        image: image.clone(),
        container_name,
        host_port,
        status: initial_status.into(),
        username: username.clone(),
        database_name: database_name.clone(),
        created_at: Utc::now(),
    };

    let created = state
        .ops
        .create_service(
            record,
            EncryptedSecret {
                ciphertext: cred_ct,
                nonce: cred_nonce,
            },
            EncryptedSecret {
                ciphertext: uri_ct,
                nonce: uri_nonce,
            },
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Some(node_id) = body.node_id {
        let cmd = ServerMessage::ProvisionService(Box::new(ProvisionServiceCommand {
            request_id: Uuid::new_v4(),
            service_id: id,
            kind: body.kind,
            slug,
            image,
            host_port,
            username,
            password,
            database_name,
            docker_network: Some(upberth_protocol::docker_network_name(
                sess.workspace.id,
                body.project_id,
            )),
        }));
        if state.send_to_node(node_id, cmd).await.is_err() {
            let _ = state.ops.update_service_status(id, "failed").await;
        }
    }
    state.emit_event("services", Some(sess.workspace.id), body.node_id, Some(id));

    Ok((StatusCode::CREATED, Json(created)))
}

#[derive(Debug, Serialize)]
pub struct ServiceConnectionResponse {
    pub service_id: Uuid,
    pub connection_uri: String,
    pub internal_uri: String,
    pub username: String,
    pub password: String,
    pub database_name: String,
    pub host_port: u16,
}

pub(crate) fn build_service_uris(
    kind: ManagedServiceKind,
    username: &str,
    password: &str,
    host_port: u16,
    database_name: &str,
    container_name: &str,
) -> (String, String) {
    match kind {
        ManagedServiceKind::Postgres => (
            format!("postgresql://{username}:{password}@127.0.0.1:{host_port}/{database_name}"),
            format!("postgresql://{username}:{password}@{container_name}:5432/{database_name}"),
        ),
        ManagedServiceKind::Redis | ManagedServiceKind::Valkey => (
            format!("redis://:{password}@127.0.0.1:{host_port}"),
            format!("redis://:{password}@{container_name}:6379"),
        ),
        ManagedServiceKind::Seaweedfs => (
            format!("http://127.0.0.1:{host_port}"),
            format!("http://{container_name}:8333"),
        ),
        ManagedServiceKind::Mysql | ManagedServiceKind::Mariadb => (
            format!("mysql://{username}:{password}@127.0.0.1:{host_port}/{database_name}"),
            format!("mysql://{username}:{password}@{container_name}:3306/{database_name}"),
        ),
        ManagedServiceKind::Mongodb => (
            format!("mongodb://{username}:{password}@127.0.0.1:{host_port}/{database_name}?authSource=admin"),
            format!("mongodb://{username}:{password}@{container_name}:27017/{database_name}?authSource=admin"),
        ),
        ManagedServiceKind::Meilisearch => (
            format!("http://127.0.0.1:{host_port}"),
            format!("http://{container_name}:7700"),
        ),
    }
}

pub async fn get_service(
    AuthUser(sess): AuthUser,
    Path(service_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ManagedServiceRecord>, ApiErr> {
    let svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Managed service not found"))?;
    Ok(Json(svc.record))
}

#[derive(Debug, Deserialize)]
pub struct UpdateServiceRequest {
    pub name: Option<String>,
    pub image: Option<String>,
    pub host_port: Option<u16>,
    pub database_name: Option<String>,
    pub node_id: Option<Option<Uuid>>,
    #[serde(default)]
    pub force_override: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
}

pub async fn update_service(
    AuthUser(sess): AuthUser,
    Path(service_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateServiceRequest>,
) -> Result<Json<ManagedServiceRecord>, ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    let _domain_write = if body.node_id.is_some() {
        Some(crate::service_domains::DOMAIN_WRITES.lock().await)
    } else {
        None
    };
    let existing = state
        .ops
        .get_service_with_secrets(sess.workspace.id, service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Managed service not found"))?;

    let name = match body.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err(err_json(StatusCode::BAD_REQUEST, "Service name cannot be empty"));
            }
            trimmed
        }
        None => existing.record.name.clone(),
    };
    let image = match body.image {
        Some(img) => {
            let trimmed = img.trim().to_string();
            if trimmed.is_empty() {
                return Err(err_json(StatusCode::BAD_REQUEST, "Image cannot be empty"));
            }
            trimmed
        }
        None => existing.record.image.clone(),
    };
    let host_port = body.host_port.unwrap_or(existing.record.host_port);
    if host_port == 0 {
        return Err(err_json(StatusCode::BAD_REQUEST, "Host port must be 1-65535"));
    }
    let database_name = match body.database_name {
        Some(db) => {
            let trimmed = db.trim().to_string();
            if trimmed.is_empty() {
                existing.record.database_name.clone()
            } else {
                trimmed
            }
        }
        None => existing.record.database_name.clone(),
    };
    let node_id = body.node_id.unwrap_or(existing.record.node_id);
    if node_id != existing.record.node_id
        && state.ops.list_service_domains(sess.workspace.id).await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .iter().any(|domain| domain.service_id == service_id)
    {
        return Err(err_json(StatusCode::CONFLICT, "Remove the service domain before moving to another node"));
    }
    if let Some(nid) = node_id {
        if host_port != existing.record.host_port || node_id != existing.record.node_id {
            crate::ports::enforce_port_candidates(
                &state,
                &sess,
                nid,
                &[crate::ports::NodePortCandidate {
                    port: host_port,
                    protocol: "tcp".into(),
                    host_ip: "127.0.0.1".into(),
                    label: Some(name.clone()),
                }],
                &crate::ports::PortExclusion {
                    service_id: Some(service_id),
                    container_names: vec![existing.record.container_name.clone()],
                    ..Default::default()
                },
                body.force_override,
                body.override_reason.as_deref(),
                "update_service",
            )
            .await?;
        }
    }

    let cred_aad = format!("{}:{}:svc_cred", sess.workspace.id, service_id);
    let password = state
        .secrets
        .decrypt(
            &existing.credentials.ciphertext,
            &existing.credentials.nonce,
            &cred_aad,
        )
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (connection_uri, _) = build_service_uris(
        existing.record.kind,
        &existing.record.username,
        &password,
        host_port,
        &database_name,
        &existing.record.container_name,
    );
    let uri_aad = format!("{}:{}:svc_uri", sess.workspace.id, service_id);
    let (uri_ct, uri_nonce) = state
        .secrets
        .encrypt(&connection_uri, &uri_aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let encrypted_uri = EncryptedSecret {
        ciphertext: uri_ct,
        nonce: uri_nonce,
    };
    let updated = state
        .ops
        .update_service(
            sess.workspace.id,
            service_id,
            ServiceConfigUpdate {
                name: &name,
                image: &image,
                host_port,
                database_name: &database_name,
                node_id,
                connection_uri: &encrypted_uri,
            },
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Managed service not found"))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "service.updated",
            "service",
            service_id.to_string(),
            serde_json::json!({
                "name": updated.name,
                "image": updated.image,
                "host_port": updated.host_port,
            }),
        )
        .await;
    state.emit_event("services", Some(sess.workspace.id), updated.node_id, Some(service_id));

    Ok(Json(updated))
}

pub async fn service_container_action(
    AuthUser(sess): AuthUser,
    Path((service_id, action)): Path<(Uuid, String)>,
    State(state): State<AppState>,
) -> Result<Json<ContainerActionResponse>, ApiErr> {
    if !matches!(action.as_str(), "logs" | "stats") {
        require_infrastructure_editor(&sess.workspace.role)?;
    }
    let svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Managed service not found"))?;

    let Some(node_id) = svc.record.node_id else {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Service is not assigned to a node",
        ));
    };

    if action == "redeploy" || action == "start" {
        crate::ports::enforce_port_candidates(
            &state,
            &sess,
            node_id,
            &[crate::ports::NodePortCandidate {
                port: svc.record.host_port,
                protocol: "tcp".into(),
                host_ip: "127.0.0.1".into(),
                label: Some(svc.record.name.clone()),
            }],
            &crate::ports::PortExclusion {
                service_id: Some(service_id),
                container_names: vec![svc.record.container_name.clone()],
                ..Default::default()
            },
            false,
            None,
            if action == "redeploy" { "service_redeploy" } else { "service_start" },
        )
        .await?;
    }

    if action == "redeploy" {
        let cred_aad = format!("{}:{}:svc_cred", sess.workspace.id, service_id);
        let password = state
            .secrets
            .decrypt(&svc.credentials.ciphertext, &svc.credentials.nonce, &cred_aad)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

        let request_id = Uuid::new_v4();
        let _ = state.ops.update_service_status(service_id, "provisioning").await;
        state.emit_event("services", Some(sess.workspace.id), Some(node_id), Some(service_id));
        let cmd = ServerMessage::ProvisionService(Box::new(ProvisionServiceCommand {
            request_id,
            service_id,
            kind: svc.record.kind,
            slug: svc.record.slug.clone(),
            image: svc.record.image.clone(),
            host_port: svc.record.host_port,
            username: svc.record.username.clone(),
            password,
            database_name: svc.record.database_name.clone(),
            docker_network: Some(upberth_protocol::docker_network_name(
                sess.workspace.id,
                svc.record.project_id,
            )),
        }));
        state
            .send_to_node(node_id, cmd)
            .await
            .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

        state
            .record_audit(
                sess.workspace.id,
                Some(sess.user.id),
                "service.redeployed",
                "service",
                service_id.to_string(),
                serde_json::json!({ "image": svc.record.image, "host_port": svc.record.host_port }),
            )
            .await;

        return Ok(Json(ContainerActionResponse {
            request_id,
            success: true,
            output: format!("Dispatched redeploy for {}", svc.record.container_name),
            error: None,
        }));
    }

    let kind = match action.as_str() {
        "start" => ContainerActionKind::Start,
        "stop" => ContainerActionKind::Stop,
        "restart" => ContainerActionKind::Restart,
        "inspect" => ContainerActionKind::Inspect,
        "logs" => ContainerActionKind::Logs,
        _ => {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "action must be start, stop, restart, inspect, logs, or redeploy",
            ));
        }
    };

    let request_id = Uuid::new_v4();
    let rx = state.register_pending_action(request_id).await;
    state
        .send_to_node(
            node_id,
            ServerMessage::ContainerAction(ContainerActionCommand {
                request_id,
                container_name: svc.record.container_name.clone(),
                action: kind,
            }),
        )
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    let resp = match tokio::time::timeout(Duration::from_secs(20), rx).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => return Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => {
            return Err(err_json(
                StatusCode::GATEWAY_TIMEOUT,
                "Service container action timed out",
            ))
        }
    };

    if resp.success {
        let next_status = match kind {
            ContainerActionKind::Start | ContainerActionKind::Restart => Some("running"),
            ContainerActionKind::Stop => Some("stopped"),
            ContainerActionKind::Inspect | ContainerActionKind::Logs | ContainerActionKind::Stats => None,
        };
        if let Some(status) = next_status {
            let _ = state.ops.update_service_status(service_id, status).await;
            state.emit_event("services", Some(sess.workspace.id), Some(node_id), Some(service_id));
            if status == "running" && svc.record.kind == ManagedServiceKind::Seaweedfs {
                crate::service_domains::sync_provisioned_service(&state, node_id, service_id).await;
            }
        }
    }

    if !matches!(kind, ContainerActionKind::Inspect | ContainerActionKind::Logs) {
        state
            .record_audit(
                sess.workspace.id,
                Some(sess.user.id),
                &format!("service.container.{action}"),
                "service",
                service_id.to_string(),
                serde_json::json!({ "success": resp.success }),
            )
            .await;
    }

    Ok(Json(resp))
}

pub async fn get_service_connection(
    AuthUser(sess): AuthUser,
    Path(service_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ServiceConnectionResponse>, ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    let svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Managed service not found"))?;

    let cred_aad = format!("{}:{}:svc_cred", sess.workspace.id, service_id);
    let password = state
        .secrets
        .decrypt(&svc.credentials.ciphertext, &svc.credentials.nonce, &cred_aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (connection_uri, internal_uri) = build_service_uris(
        svc.record.kind,
        &svc.record.username,
        &password,
        svc.record.host_port,
        &svc.record.database_name,
        &svc.record.container_name,
    );

    Ok(Json(ServiceConnectionResponse {
        service_id,
        connection_uri,
        internal_uri,
        username: svc.record.username,
        password,
        database_name: svc.record.database_name,
        host_port: svc.record.host_port,
    }))
}

pub async fn delete_service(
    AuthUser(sess): AuthUser,
    Path(service_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    let _domain_write = crate::service_domains::DOMAIN_WRITES.lock().await;
    if state.ops.list_service_domains(sess.workspace.id).await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .iter().any(|domain| domain.service_id == service_id)
    {
        return Err(err_json(StatusCode::CONFLICT, "Remove the service domain before deleting the service"));
    }
    let deleted = state
        .ops
        .delete_service(sess.workspace.id, service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Managed service not found"));
    }
    state.emit_event("services", Some(sess.workspace.id), None, Some(service_id));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
pub struct BackupPoliciesResponse {
    pub policies: Vec<BackupPolicyRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateBackupPolicyRequest {
    pub service_id: Uuid,
    pub name: String,
    pub schedule_cron: Option<String>,
    pub retention_count: Option<i32>,
    pub s3_endpoint: Option<String>,
    pub s3_bucket: String,
    pub s3_prefix: Option<String>,
    pub s3_region: Option<String>,
    pub s3_access_key: Option<String>,
    pub s3_secret_key: Option<String>,
    pub s3_secret: Option<String>,
}

pub async fn list_backup_policies(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<BackupPoliciesResponse>, ApiErr> {
    let policies = state
        .ops
        .list_backup_policies(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(BackupPoliciesResponse { policies }))
}

pub async fn create_backup_policy(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateBackupPolicyRequest>,
) -> Result<(StatusCode, Json<BackupPolicyRecord>), ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    if body.name.trim().is_empty() || body.s3_bucket.trim().is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Policy name and S3 bucket are required",
        ));
    }

    let schedule_cron = body
        .schedule_cron
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "0 2 * * *".into());
    if let Err(err) = validate_cron_expr(&schedule_cron) {
        return Err(err_json(StatusCode::BAD_REQUEST, err));
    }

    let s3_prefix = {
        let mut p = body
            .s3_prefix
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "upberth-backups/".into());
        if !p.ends_with('/') {
            p.push('/');
        }
        p
    };

    let _svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, body.service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Target managed service not found"))?;

    let id = Uuid::new_v4();
    let has_ak = body
        .s3_access_key
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let has_sk = body
        .s3_secret_key
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    let secret_payload = if has_ak || has_sk {
        let creds = S3Credentials::from_parts(
            body.s3_access_key.unwrap_or_default(),
            body.s3_secret_key.unwrap_or_default(),
            body.s3_region,
        )
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
        Some(serde_json::to_string(&creds).map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?)
    } else {
        body.s3_secret.filter(|s| !s.trim().is_empty())
    };

    let encrypted_creds = match secret_payload {
        Some(secret) => {
            let aad = format!("{}:{}:s3_creds", sess.workspace.id, id);
            let (ciphertext, nonce) = state
                .secrets
                .encrypt(&secret, &aad)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            Some(EncryptedSecret { ciphertext, nonce })
        }
        None => None,
    };

    let policy = BackupPolicyRecord {
        id,
        workspace_id: sess.workspace.id,
        service_id: body.service_id,
        name: body.name.trim().into(),
        schedule_cron,
        retention_count: body.retention_count.unwrap_or(7).clamp(1, 365),
        s3_endpoint: body
            .s3_endpoint
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        s3_bucket: body.s3_bucket.trim().into(),
        s3_prefix,
        enabled: true,
        created_at: Utc::now(),
    };

    let created = state
        .ops
        .create_backup_policy(policy, encrypted_creds)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state.emit_event("alerts", Some(sess.workspace.id), None, Some(created.id));
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_backup_policy(
    AuthUser(sess): AuthUser,
    Path(policy_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    let deleted = state
        .ops
        .delete_backup_policy(sess.workspace.id, policy_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Backup policy not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

fn decrypt_policy_s3_creds(
    state: &AppState,
    pws: &BackupPolicyWithSecrets,
) -> Result<Option<S3Credentials>, String> {
    let Some(creds) = &pws.s3_creds else {
        return Ok(None);
    };
    let aad = format!("{}:{}:s3_creds", pws.record.workspace_id, pws.record.id);
    let raw = state
        .secrets
        .decrypt(&creds.ciphertext, &creds.nonce, &aad)?;
    Ok(Some(S3Credentials::parse_stored(&raw)?))
}

fn presign_for_policy(
    state: &AppState,
    pws: &BackupPolicyWithSecrets,
    method: &str,
    object_key: &str,
    expires_secs: u32,
) -> Result<Option<String>, String> {
    let Some(creds) = decrypt_policy_s3_creds(state, pws)? else {
        return Ok(None);
    };
    let target = S3Target {
        endpoint: pws.record.s3_endpoint.as_deref(),
        bucket: &pws.record.s3_bucket,
        key: object_key,
        creds: &creds,
    };
    Ok(Some(s3::presign_url(
        method,
        &target,
        expires_secs,
        Utc::now(),
    )?))
}

pub async fn dispatch_backup_policy(
    state: &AppState,
    pws: BackupPolicyWithSecrets,
) -> Result<BackupRunRecord, String> {
    let svc = state
        .ops
        .get_service_with_secrets(pws.record.workspace_id, pws.record.service_id)
        .await?
        .ok_or_else(|| "Target service not found".to_string())?;

    let prefix = if pws.record.s3_prefix.is_empty() || pws.record.s3_prefix.ends_with('/') {
        pws.record.s3_prefix.clone()
    } else {
        format!("{}/", pws.record.s3_prefix)
    };
    let run_id = Uuid::new_v4();
    let object_key = format!(
        "{}{}/{}.dump",
        prefix,
        svc.record.slug,
        Utc::now().format("%Y%m%dT%H%M%SZ")
    );
    let run = state
        .ops
        .create_backup_run(BackupRunRecord {
            id: run_id,
            workspace_id: pws.record.workspace_id,
            policy_id: pws.record.id,
            service_id: svc.record.id,
            status: "running".into(),
            object_key: object_key.clone(),
            local_path: None,
            size_bytes: 0,
            sha256: None,
            error_message: None,
            started_at: Utc::now(),
            finished_at: None,
        })
        .await?;

    let upload_url = match presign_for_policy(state, &pws, "PUT", &object_key, 900) {
        Ok(url) => url,
        Err(err) => {
            let _ = state
                .ops
                .finish_backup_run(run_id, false, 0, None, None, Some(&err))
                .await;
            state.emit_event("backups", Some(pws.record.workspace_id), svc.record.node_id, Some(run_id));
            return Ok(state
                .ops
                .get_backup_run(pws.record.workspace_id, run_id)
                .await
                .ok()
                .flatten()
                .unwrap_or(run));
        }
    };

    if let Some(node_id) = svc.record.node_id {
        let cmd = ServerMessage::RunBackup(Box::new(BackupRunCommand {
            run_id,
            service_kind: svc.record.kind,
            container_name: svc.record.container_name,
            username: svc.record.username,
            database_name: svc.record.database_name,
            object_key,
            upload_url,
        }));
        if let Err(err) = state.send_to_node(node_id, cmd).await {
            let _ = state
                .ops
                .finish_backup_run(run_id, false, 0, None, None, Some(&err))
                .await;
            state.emit_event("backups", Some(pws.record.workspace_id), Some(node_id), Some(run_id));
        }
    } else {
        let _ = state
            .ops
            .finish_backup_run(
                run_id,
                false,
                0,
                None,
                None,
                Some("Service is not assigned to an online node"),
            )
            .await;
        state.emit_event("backups", Some(pws.record.workspace_id), None, Some(run_id));
    }

    Ok(state
        .ops
        .get_backup_run(pws.record.workspace_id, run_id)
        .await
        .ok()
        .flatten()
        .unwrap_or(run))
}

pub async fn trigger_backup_policy(
    AuthUser(sess): AuthUser,
    Path(policy_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<BackupRunRecord>), ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    let pws = state
        .ops
        .get_backup_policy_with_secrets(sess.workspace.id, policy_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Backup policy not found"))?;

    let fresh = dispatch_backup_policy(&state, pws)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok((StatusCode::ACCEPTED, Json(fresh)))
}

#[derive(Debug, Serialize)]
pub struct BackupRunsResponse {
    pub runs: Vec<BackupRunRecord>,
}

pub async fn list_backup_runs(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<BackupRunsResponse>, ApiErr> {
    let runs = state
        .ops
        .list_backup_runs(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(BackupRunsResponse { runs }))
}

pub async fn restore_backup_run(
    AuthUser(sess): AuthUser,
    Path(run_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    require_infrastructure_editor(&sess.workspace.role)?;
    let run = state
        .ops
        .get_backup_run(sess.workspace.id, run_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Backup run not found"))?;
    if run.status != "succeeded" {
        return Err(err_json(
            StatusCode::CONFLICT,
            "Only completed backup archives can be restored",
        ));
    }

    let svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, run.service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Target service not found"))?;

    let Some(node_id) = svc.record.node_id else {
        return Err(err_json(StatusCode::BAD_REQUEST, "Service has no target node"));
    };

    let download_url = match state
        .ops
        .get_backup_policy_with_secrets(sess.workspace.id, run.policy_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    {
        Some(pws) => presign_for_policy(&state, &pws, "GET", &run.object_key, 900)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?,
        None => None,
    };

    if run.local_path.is_none() && download_url.is_none() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Backup run has neither a local archive path nor S3 credentials for restore",
        ));
    }

    let request_id = Uuid::new_v4();
    let cmd = ServerMessage::RestoreBackup(Box::new(BackupRestoreCommand {
        request_id,
        run_id,
        service_kind: svc.record.kind,
        container_name: svc.record.container_name,
        username: svc.record.username,
        database_name: svc.record.database_name,
        local_path: run.local_path,
        download_url,
    }));

    state
        .send_to_node(node_id, cmd)
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    Ok(Json(serde_json::json!({
        "dispatched": true,
        "request_id": request_id,
        "run_id": run_id,
    })))
}

#[derive(Debug, Deserialize)]
pub struct MetricsQuery {
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct NodeMetricsResponse {
    pub samples: Vec<MetricSampleRecord>,
}

pub async fn get_node_metrics(
    AuthUser(_sess): AuthUser,
    Path(node_id): Path<Uuid>,
    Query(query): Query<MetricsQuery>,
    State(state): State<AppState>,
) -> Result<Json<NodeMetricsResponse>, ApiErr> {
    let samples = state
        .ops
        .list_metric_samples(node_id, query.limit.unwrap_or(60))
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(NodeMetricsResponse { samples }))
}

#[derive(Debug, Deserialize, Default)]
pub struct PruneNodeRequest {
    #[serde(default = "default_true")]
    pub include_build_cache: bool,
    #[serde(default)]
    pub prune_volumes: bool,
}

fn default_true() -> bool {
    true
}

pub async fn prune_node_docker(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
    body: Option<Json<PruneNodeRequest>>,
) -> Result<Json<DockerPruneResponse>, ApiErr> {
    let req = body.map(|b| b.0).unwrap_or_default();
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_prune(request_id).await;

    state
        .send_to_node(
            node_id,
            ServerMessage::DockerPrune(DockerPruneCommand {
                request_id,
                include_build_cache: req.include_build_cache,
                prune_volumes: req.prune_volumes,
            }),
        )
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(resp)) => {
            let status = if resp.success { "succeeded" } else { "failed" };
            let out = resp
                .error
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&resp.output);
            let _ = state
                .ops
                .record_cleanup_run(sess.workspace.id, node_id, status, Some(out))
                .await;
            state
                .record_audit(
                    sess.workspace.id,
                    Some(sess.user.id),
                    "node.docker.pruned",
                    "node",
                    node_id.to_string(),
                    serde_json::json!({
                        "include_build_cache": req.include_build_cache,
                        "prune_volumes": req.prune_volumes,
                        "success": resp.success,
                    }),
                )
                .await;
            Ok(Json(resp))
        }
        Ok(Err(_)) => Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => Err(err_json(StatusCode::GATEWAY_TIMEOUT, "Docker prune timed out")),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateCleanupPolicyRequest {
    pub enabled: bool,
    pub schedule_cron: String,
    pub threshold_percent: i32,
    pub include_build_cache: bool,
    #[serde(default)]
    pub prune_volumes: bool,
}

pub async fn get_node_cleanup_policy(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<DockerCleanupPolicyRecord>, ApiErr> {
    let policy = state
        .ops
        .get_cleanup_policy(sess.workspace.id, node_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(policy))
}

pub async fn update_node_cleanup_policy(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateCleanupPolicyRequest>,
) -> Result<Json<DockerCleanupPolicyRecord>, ApiErr> {
    let cron = body.schedule_cron.trim().to_string();
    validate_cron_expr(&cron).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    if !(0..=99).contains(&body.threshold_percent) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "threshold_percent must be between 0 and 99",
        ));
    }

    let policy = state
        .ops
        .upsert_cleanup_policy(DockerCleanupPolicyRecord {
            node_id,
            workspace_id: sess.workspace.id,
            enabled: body.enabled,
            schedule_cron: cron,
            threshold_percent: body.threshold_percent,
            include_build_cache: body.include_build_cache,
            prune_volumes: body.prune_volumes,
            last_run_at: None,
            last_run_status: None,
            last_run_output: None,
            updated_at: Utc::now(),
        })
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "node.cleanup_policy.updated",
            "node",
            node_id.to_string(),
            serde_json::json!({
                "enabled": policy.enabled,
                "schedule_cron": policy.schedule_cron,
                "threshold_percent": policy.threshold_percent,
                "include_build_cache": policy.include_build_cache,
                "prune_volumes": policy.prune_volumes,
            }),
        )
        .await;

    Ok(Json(policy))
}

/// Validates a standard 5-field cron expression (`min hour dom month dow`).
pub fn validate_cron_expr(expr: &str) -> Result<(), String> {
    let parts: Vec<&str> = expr.split_whitespace().collect();
    if parts.len() != 5 {
        return Err("Cron expression must have 5 fields (min hour day month weekday)".into());
    }
    let bounds = [(0u32, 59u32), (0, 23), (1, 31), (1, 12), (0, 6)];
    for (part, (min, max)) in parts.iter().zip(bounds.iter()) {
        for segment in part.split(',') {
            if segment.is_empty() {
                return Err(format!("Invalid empty cron segment in '{part}'"));
            }
            let (base, step) = match segment.split_once('/') {
                Some((b, s)) => {
                    let step_val: u32 = s
                        .parse()
                        .map_err(|_| format!("Invalid cron step '{s}'"))?;
                    if step_val == 0 {
                        return Err("Cron step cannot be 0".into());
                    }
                    (b, Some(step_val))
                }
                None => (segment, None),
            };
            if base == "*" {
                continue;
            }
            if let Some((a, b)) = base.split_once('-') {
                let start: u32 = a
                    .parse()
                    .map_err(|_| format!("Invalid cron range start '{a}'"))?;
                let end: u32 = b
                    .parse()
                    .map_err(|_| format!("Invalid cron range end '{b}'"))?;
                if start < *min || end > *max || start > end {
                    return Err(format!(
                        "Cron range '{base}' out of bounds ({min}-{max})"
                    ));
                }
            } else {
                let val: u32 = base
                    .parse()
                    .map_err(|_| format!("Invalid cron value '{base}'"))?;
                if val < *min || val > *max {
                    return Err(format!("Cron value '{val}' out of bounds ({min}-{max})"));
                }
                if step.is_some() {
                    // e.g. 5/15 is accepted as starting at 5 every 15
                }
            }
        }
    }
    Ok(())
}

fn cron_field_matches(part: &str, value: u32, min: u32, max: u32) -> bool {
    for segment in part.split(',') {
        let (base, step) = match segment.split_once('/') {
            Some((b, s)) => match s.parse::<u32>() {
                Ok(n) if n > 0 => (b, n),
                _ => return false,
            },
            None => (segment, 1),
        };
        if base == "*" {
            if (value - min) % step == 0 {
                return true;
            }
        } else if let Some((a, b)) = base.split_once('-') {
            if let (Ok(start), Ok(end)) = (a.parse::<u32>(), b.parse::<u32>()) {
                if value >= start && value <= end && (value - start) % step == 0 {
                    return true;
                }
            }
        } else if let Ok(v) = base.parse::<u32>() {
            if step == 1 {
                if value == v {
                    return true;
                }
            } else if value >= v && value <= max && (value - v) % step == 0 {
                return true;
            }
        }
    }
    false
}

/// Checks whether a validated 5-field cron expression matches the given UTC timestamp.
pub fn cron_matches_utc(expr: &str, dt: DateTime<Utc>) -> bool {
    let parts: Vec<&str> = expr.split_whitespace().collect();
    if parts.len() != 5 {
        return false;
    }
    let dow = dt.weekday().num_days_from_sunday();
    cron_field_matches(parts[0], dt.minute(), 0, 59)
        && cron_field_matches(parts[1], dt.hour(), 0, 23)
        && cron_field_matches(parts[2], dt.day(), 1, 31)
        && cron_field_matches(parts[3], dt.month(), 1, 12)
        && cron_field_matches(parts[4], dow, 0, 6)
}

/// Spawns a background task that evaluates enabled Docker cleanup policies every minute.
pub async fn enforce_backup_retention(state: &AppState, run_id: Uuid) -> usize {
    let Ok(Some(run)) = state.ops.get_backup_run_by_id(run_id).await else {
        return 0;
    };
    let Ok(Some(pws)) = state
        .ops
        .get_backup_policy_with_secrets_by_id(run.policy_id)
        .await
    else {
        return 0;
    };
    let keep = pws.record.retention_count.max(1) as usize;
    let Ok(succeeded) = state
        .ops
        .list_succeeded_backup_runs_for_policy(run.policy_id)
        .await
    else {
        return 0;
    };
    if succeeded.len() <= keep {
        return 0;
    }

    let s3_creds = match decrypt_policy_s3_creds(state, &pws) {
        Ok(c) => c,
        Err(err) => {
            tracing::warn!(policy_id = %pws.record.id, error = %err, "Failed decrypting S3 credentials during retention prune");
            None
        }
    };

    let mut pruned = 0usize;
    for old in succeeded.into_iter().skip(keep) {
        if let Some(creds) = &s3_creds {
            let target = S3Target {
                endpoint: pws.record.s3_endpoint.as_deref(),
                bucket: &pws.record.s3_bucket,
                key: &old.object_key,
                creds,
            };
            if let Err(err) = s3::delete_object(&target).await {
                tracing::warn!(
                    run_id = %old.id,
                    object_key = %old.object_key,
                    error = %err,
                    "Failed deleting expired S3 backup object"
                );
            }
        }
        if state.ops.delete_backup_run(old.id).await.unwrap_or(false) {
            pruned += 1;
        }
    }
    pruned
}

pub fn spawn_backup_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            let now = Utc::now();
            let policies = match state.ops.list_enabled_backup_policies().await {
                Ok(p) => p,
                Err(_) => continue,
            };

            for (pws, last_run_at) in policies {
                if !cron_matches_utc(&pws.record.schedule_cron, now) {
                    continue;
                }
                if let Some(last) = last_run_at {
                    if (now - last).num_seconds() < 55 {
                        continue;
                    }
                }

                let Ok(Some(svc)) = state
                    .ops
                    .get_service_with_secrets(pws.record.workspace_id, pws.record.service_id)
                    .await
                else {
                    continue;
                };
                let Some(node_id) = svc.record.node_id else {
                    continue;
                };
                let is_online = state
                    .nodes
                    .read()
                    .await
                    .get(&node_id)
                    .map(|n| n.status == crate::state::NodeStatus::Online)
                    .unwrap_or(false);
                if !is_online {
                    continue;
                }

                let st = state.clone();
                tokio::spawn(async move {
                    if let Err(err) = dispatch_backup_policy(&st, pws).await {
                        tracing::warn!(error = %err, "Scheduled backup dispatch failed");
                    }
                });
            }
        }
    });
}

pub fn spawn_cleanup_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            let now = Utc::now();
            let policies = match state.ops.list_enabled_cleanup_policies().await {
                Ok(p) => p,
                Err(_) => continue,
            };

            for policy in policies {
                if !cron_matches_utc(&policy.schedule_cron, now) {
                    continue;
                }
                if let Some(last) = policy.last_run_at {
                    if (now - last).num_seconds() < 55 {
                        continue;
                    }
                }

                let node = state.nodes.read().await.get(&policy.node_id).cloned();
                let Some(node) = node else {
                    continue;
                };
                if node.status != crate::state::NodeStatus::Online {
                    continue;
                }

                if policy.threshold_percent > 0 {
                    let disk_pct = node
                        .metrics
                        .as_ref()
                        .filter(|m| m.disk_total_bytes > 0)
                        .map(|m| {
                            ((m.disk_used_bytes as f64 / m.disk_total_bytes as f64) * 100.0)
                                .round() as i32
                        })
                        .unwrap_or(0);
                    if disk_pct < policy.threshold_percent {
                        continue;
                    }
                }

                let st = state.clone();
                tokio::spawn(async move {
                    let request_id = Uuid::new_v4();
                    let rx = st.register_pending_prune(request_id).await;
                    if st
                        .send_to_node(
                            policy.node_id,
                            ServerMessage::DockerPrune(DockerPruneCommand {
                                request_id,
                                include_build_cache: policy.include_build_cache,
                                prune_volumes: policy.prune_volumes,
                            }),
                        )
                        .await
                        .is_err()
                    {
                        return;
                    }

                    match tokio::time::timeout(Duration::from_secs(60), rx).await {
                        Ok(Ok(resp)) => {
                            let status = if resp.success { "succeeded" } else { "failed" };
                            let out = resp
                                .error
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&resp.output);
                            let _ = st
                                .ops
                                .record_cleanup_run(
                                    policy.workspace_id,
                                    policy.node_id,
                                    status,
                                    Some(out),
                                )
                                .await;
                        }
                        _ => {
                            let _ = st
                                .ops
                                .record_cleanup_run(
                                    policy.workspace_id,
                                    policy.node_id,
                                    "failed",
                                    Some("Scheduled cleanup timed out or agent disconnected"),
                                )
                                .await;
                        }
                    }
                });
            }
        }
    });
}

#[derive(Debug, Serialize)]
pub struct AlertRulesResponse {
    pub rules: Vec<AlertRuleRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateAlertRuleRequest {
    pub name: String,
    pub metric: String,
    pub threshold: f32,
}

pub async fn list_alert_rules(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<AlertRulesResponse>, ApiErr> {
    let rules = state
        .ops
        .list_alert_rules(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(AlertRulesResponse { rules }))
}

pub async fn create_alert_rule(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateAlertRuleRequest>,
) -> Result<(StatusCode, Json<AlertRuleRecord>), ApiErr> {
    if !matches!(
        body.metric.as_str(),
        "cpu_percent" | "memory_percent" | "temperature_celsius"
    ) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Metric must be cpu_percent, memory_percent, or temperature_celsius",
        ));
    }
    let max_threshold = if body.metric == "temperature_celsius" {
        150.0
    } else {
        100.0
    };
    if !(1.0..=max_threshold).contains(&body.threshold) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            format!("Threshold must be between 1 and {max_threshold}"),
        ));
    }

    let rule = state
        .ops
        .create_alert_rule(AlertRuleRecord {
            id: Uuid::new_v4(),
            workspace_id: sess.workspace.id,
            name: body.name.trim().into(),
            metric: body.metric,
            threshold: body.threshold,
            enabled: true,
            created_at: Utc::now(),
        })
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state.emit_event("alerts", Some(sess.workspace.id), None, Some(rule.id));
    Ok((StatusCode::CREATED, Json(rule)))
}

pub async fn delete_alert_rule(
    AuthUser(sess): AuthUser,
    Path(rule_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    let deleted = state
        .ops
        .delete_alert_rule(sess.workspace.id, rule_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Alert rule not found"));
    }
    state.emit_event("alerts", Some(sess.workspace.id), None, Some(rule_id));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
pub struct AlertEventsResponse {
    pub events: Vec<AlertEventRecord>,
}

pub async fn list_alert_events(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<AlertEventsResponse>, ApiErr> {
    let mut events = state
        .ops
        .list_alert_events(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let nodes = state.repo.list_workspace_nodes(sess.workspace.id).await
        .map_err(|error| err_json(StatusCode::INTERNAL_SERVER_ERROR, error))?;
    let node_ids: std::collections::HashSet<_> = nodes.into_iter().map(|node| node.id).collect();
    events.retain(|event| node_ids.contains(&event.node_id));
    Ok(Json(AlertEventsResponse { events }))
}

pub async fn list_alert_incidents(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<AlertDetail>>, ApiErr> {
    let incidents = state.ops.list_alert_incidents(sess.workspace.id).await
        .map_err(|error| err_json(StatusCode::INTERNAL_SERVER_ERROR, error))?;
    Ok(Json(incidents))
}

pub async fn get_alert_detail(
    AuthUser(sess): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<AlertDetail>, ApiErr> {
    let alert = state.ops.get_alert_detail(sess.workspace.id, id).await
        .map_err(|error| err_json(StatusCode::INTERNAL_SERVER_ERROR, error))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Alert not found"))?;
    let node_workspace = state.repo.node_workspace_id(alert.event.node_id).await
        .map_err(|error| err_json(StatusCode::INTERNAL_SERVER_ERROR, error))?;
    if node_workspace != Some(sess.workspace.id) {
        return Err(err_json(StatusCode::NOT_FOUND, "Alert not found"));
    }
    Ok(Json(alert))
}

#[derive(Debug, Serialize)]
pub struct NotificationChannelsResponse {
    pub channels: Vec<NotificationChannelPublic>,
}

#[derive(Debug, Deserialize)]
pub struct CreateNotificationChannelRequest {
    pub name: String,
    pub kind: String,
    pub target_url: String,
    pub signing_secret: Option<String>,
}

pub async fn list_notification_channels(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<NotificationChannelsResponse>, ApiErr> {
    let channels = state
        .ops
        .list_notification_channels(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .into_iter()
        .map(|c| c.public)
        .collect();
    Ok(Json(NotificationChannelsResponse { channels }))
}

pub async fn create_notification_channel(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateNotificationChannelRequest>,
) -> Result<(StatusCode, Json<NotificationChannelPublic>), ApiErr> {
    if !matches!(body.kind.as_str(), "discord" | "slack" | "webhook") {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Kind must be discord, slack, or webhook",
        ));
    }
    if !body.target_url.starts_with("http://") && !body.target_url.starts_with("https://") {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Target URL must start with http:// or https://",
        ));
    }

    let id = Uuid::new_v4();
    let url_aad = format!("{}:{}:notif_url", sess.workspace.id, id);
    let (url_ct, url_nonce) = state
        .secrets
        .encrypt(body.target_url.trim(), &url_aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let signing_secret = match body.signing_secret.filter(|s| !s.trim().is_empty()) {
        Some(secret) => {
            let aad = format!("{}:{}:notif_secret", sess.workspace.id, id);
            let (ciphertext, nonce) = state
                .secrets
                .encrypt(secret.trim(), &aad)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            Some(EncryptedSecret { ciphertext, nonce })
        }
        None => None,
    };

    let created = state
        .ops
        .create_notification_channel(NotificationChannelRow {
            public: NotificationChannelPublic {
                id,
                workspace_id: sess.workspace.id,
                name: body.name.trim().into(),
                kind: body.kind,
                enabled: true,
                has_signing_secret: signing_secret.is_some(),
                created_at: Utc::now(),
            },
            target_url: EncryptedSecret {
                ciphertext: url_ct,
                nonce: url_nonce,
            },
            signing_secret,
        })
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state.emit_event("alerts", Some(sess.workspace.id), None, Some(created.id));
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_notification_channel(
    AuthUser(sess): AuthUser,
    Path(channel_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    let deleted = state
        .ops
        .delete_notification_channel(sess.workspace.id, channel_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Notification channel not found"));
    }
    state.emit_event("alerts", Some(sess.workspace.id), None, Some(channel_id));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn test_notification_channel(
    AuthUser(sess): AuthUser,
    Path(channel_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    let channels = state
        .ops
        .list_notification_channels(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let Some(ch) = channels.into_iter().find(|c| c.public.id == channel_id) else {
        return Err(err_json(StatusCode::NOT_FOUND, "Notification channel not found"));
    };

    let url_aad = format!("{}:{}:notif_url", sess.workspace.id, channel_id);
    let url = state
        .secrets
        .decrypt(&ch.target_url.ciphertext, &ch.target_url.nonce, &url_aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let secret = match ch.signing_secret {
        Some(sec) => {
            let aad = format!("{}:{}:notif_secret", sess.workspace.id, channel_id);
            Some(
                state
                    .secrets
                    .decrypt(&sec.ciphertext, &sec.nonce, &aad)
                    .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?,
            )
        }
        None => None,
    };

    send_notification(
        &ch.public.kind,
        &url,
        secret.as_deref(),
        "Test Notification",
        "Upberth notification channel is configured and reachable.",
    )
    .await
    .map_err(|e| err_json(StatusCode::BAD_GATEWAY, e))?;

    Ok(Json(serde_json::json!({ "ok": true })))
}

/// Evaluates enabled threshold alert rules whenever a node reports telemetry.
pub async fn evaluate_metrics_alerts(
    state: &AppState,
    node_id: Uuid,
    node_name: &str,
    metrics: &HostMetrics,
) {
    let Ok(Some(workspace_id)) = state.repo.node_workspace_id(node_id).await else {
        return;
    };
    let Ok(rules) = state.ops.list_enabled_alert_rules(workspace_id).await else {
        return;
    };
    let mem_pct = if metrics.memory_total_bytes > 0 {
        (metrics.memory_used_bytes as f32 / metrics.memory_total_bytes as f32) * 100.0
    } else {
        0.0
    };

    for rule in rules {
        let (value, unit) = match rule.metric.as_str() {
            "cpu_percent" => (metrics.cpu_usage_percent, "%"),
            "memory_percent" if metrics.memory_total_bytes > 0 => (mem_pct, "%"),
            "temperature_celsius" => match metrics.max_temperature_celsius {
                Some(temp) => (temp, "°C"),
                None => continue,
            },
            _ => continue,
        };
        if !value.is_finite() {
            continue;
        }
        let breached = value >= rule.threshold;
        {
            let message = format!(
                "Node {node_name}: {} reached {:.1}{unit} (threshold {:.1}{unit})",
                rule.metric, value, rule.threshold
            );
            let result = state
                .ops
                .observe_alert(AlertEventRecord {
                    id: Uuid::new_v4(),
                    workspace_id: rule.workspace_id,
                    rule_id: Some(rule.id),
                    node_id,
                    node_name: node_name.into(),
                    metric: rule.metric.clone(),
                    value,
                    threshold: rule.threshold,
                    message: message.clone(),
                    created_at: Utc::now(),
                }, breached)
                .await;
            if !matches!(result, Ok(true)) {
                continue;
            }
            state.emit_event("alerts", Some(rule.workspace_id), Some(node_id), rule.id.into());

            // Fire outbound notifications asynchronously
            let state_clone = state.clone();
            let ws_id = rule.workspace_id;
            let rule_name = rule.name.clone();
            tokio::spawn(async move {
                if let Ok(channels) = state_clone.ops.list_notification_channels(ws_id).await {
                    for ch in channels.into_iter().filter(|c| c.public.enabled) {
                        let url_aad = format!("{}:{}:notif_url", ws_id, ch.public.id);
                        let Ok(url) = state_clone.secrets.decrypt(
                            &ch.target_url.ciphertext,
                            &ch.target_url.nonce,
                            &url_aad,
                        ) else {
                            continue;
                        };
                        let secret = ch.signing_secret.and_then(|s| {
                            let aad = format!("{}:{}:notif_secret", ws_id, ch.public.id);
                            state_clone
                                .secrets
                                .decrypt(&s.ciphertext, &s.nonce, &aad)
                                .ok()
                        });
                        let _ = send_notification(
                            &ch.public.kind,
                            &url,
                            secret.as_deref(),
                            &format!("Alert: {rule_name}"),
                            &message,
                        )
                        .await;
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::{
        body::Body,
        http::{header, Method, Request, StatusCode},
    };
    use tower::ServiceExt;
    use upberth_protocol::HostMetrics;
    use uuid::Uuid;

    use crate::{
        build_router,
        config::ServerConfig,
        phase3::{cron_matches_utc, evaluate_metrics_alerts, validate_cron_expr},
        repo::Repository,
        state::AppState,
    };

    fn test_state() -> AppState {
        AppState::new(
            ServerConfig {
                bind_addr: "127.0.0.1:0".parse().unwrap(),
                public_url: "http://127.0.0.1:8080".into(),
                database_url: None,
                master_key: "phase3-unit-test-master-key-32bytes".into(),
                agent_token: "test-token".into(),
                heartbeat_interval_secs: 5,
                secure_cookies: false,
                ..ServerConfig::test_default()
            },
            Repository::in_memory(),
        )
    }

    #[tokio::test]
    async fn phase3_services_backups_alerts_and_notifications_flow() {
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
                        r#"{"email":"ops@upberth.dev","display_name":"Ops","password":"password123","workspace_name":"Ops"}"#,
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

        // 1. Create Managed PostgreSQL service & fetch decrypted connection URI
        let svc_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/services")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"name":"Primary DB","kind":"postgres","host_port":15432,"database_name":"upberth_app"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(svc_res.status(), StatusCode::CREATED);
        let svc: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(svc_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let svc_id = svc["id"].as_str().unwrap();

        let conn_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/services/{svc_id}/connection"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(conn_res.status(), StatusCode::OK);
        let conn: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(conn_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(conn["connection_uri"]
            .as_str()
            .unwrap()
            .starts_with("postgresql://upberth:"));

        // 2. Create S3 Backup Policy & trigger run
        let pol_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/backups/policies")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"service_id":"{svc_id}","name":"Nightly PG","s3_bucket":"my-backups","schedule_cron":"0 3 * * *"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pol_res.status(), StatusCode::CREATED);
        let pol: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(pol_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let pol_id = pol["id"].as_str().unwrap();

        let run_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/backups/policies/{pol_id}/run"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(run_res.status(), StatusCode::ACCEPTED);

        // 3. Create CPU Alert rule and verify alert event triggers on high CPU sample
        let rule_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/alerts/rules")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"name":"High CPU","metric":"cpu_percent","threshold":80.0}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rule_res.status(), StatusCode::CREATED);

        let workspace_id = svc["workspace_id"].as_str().unwrap().parse::<Uuid>().unwrap();
        state.repo.create_enrollment_token(workspace_id, Uuid::new_v4(), "test-alert-enrollment", None, 15).await.unwrap();
        let node_id = state.repo.enroll_node_with_token("test-alert-enrollment", None, "prod-01", "linux", "amd64", "test-node-token").await.unwrap().id;
        let metrics = HostMetrics {
            cpu_usage_percent: 91.4,
            memory_used_bytes: 8_000_000_000,
            memory_total_bytes: 16_000_000_000,
            disk_used_bytes: 50_000_000_000,
            disk_total_bytes: 200_000_000_000,
            network_rx_bytes_per_sec: 512_000,
            network_tx_bytes_per_sec: 128_000,
            load_avg_1m: 1.5,
            load_avg_5m: 1.1,
            load_avg_15m: 0.9,
            uptime_secs: 1000,
            running_containers: 3,
            max_temperature_celsius: Some(82.5),
            temperatures: vec![],
            fans: vec![],
            gpus: vec![],
            lan_ips: vec![],
            tailscale: None,
        };
        state.ops.record_metric_sample(node_id, &metrics).await.unwrap();
        evaluate_metrics_alerts(&state, node_id, "prod-01", &metrics).await;
        evaluate_metrics_alerts(&state, node_id, "prod-01", &metrics).await;
        let incidents = state.ops.list_alert_incidents(workspace_id).await.unwrap();
        assert_eq!(incidents.len(), 1);
        assert!(incidents[0].resolved_at.is_none());
        let mut recovered = metrics.clone();
        recovered.cpu_usage_percent = 30.0;
        evaluate_metrics_alerts(&state, node_id, "prod-01", &recovered).await;
        assert!(state.ops.list_alert_incidents(workspace_id).await.unwrap()[0].resolved_at.is_some());
        evaluate_metrics_alerts(&state, Uuid::new_v4(), "unregistered", &metrics).await;

        let ev_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/alerts/events")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let evs: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ev_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(evs["events"].as_array().unwrap().len(), 1);

        // 4. Create Notification Channel
        let ch_res = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/notifications/channels")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"name":"Ops Discord","kind":"discord","target_url":"https://discord.com/api/webhooks/123/abc"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ch_res.status(), StatusCode::CREATED);
    }

    #[test]
    fn cron_validator_and_matcher_work() {
        assert!(validate_cron_expr("0 3 * * *").is_ok());
        assert!(validate_cron_expr("*/15 0-6 * * 0").is_ok());
        assert!(validate_cron_expr("bad cron").is_err());
        assert!(validate_cron_expr("60 3 * * *").is_err());

        // 2026-12-20 is a Sunday, 03:00 UTC
        let sunday_3am =
            chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2026, 12, 20, 3, 0, 0).unwrap();
        assert!(cron_matches_utc("0 3 * * *", sunday_3am));
        assert!(cron_matches_utc("0 3 * * 0", sunday_3am));
        assert!(!cron_matches_utc("0 4 * * *", sunday_3am));
        assert!(!cron_matches_utc("0 3 * * 1", sunday_3am));
    }

    #[tokio::test]
    async fn node_cleanup_policy_get_put_and_validation() {
        let state = test_state();
        let app = crate::build_router(state);

        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"clean@example.com","password":"password123","display_name":"Ops"}"#,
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

        let node_id = Uuid::new_v4();
        let get_default = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/api/v1/nodes/{node_id}/cleanup-policy"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_default.status(), StatusCode::OK);
        let def: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(get_default.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(def["enabled"], false);
        assert_eq!(def["schedule_cron"], "0 3 * * *");
        assert_eq!(def["threshold_percent"], 80);

        // Invalid cron should be rejected
        let bad_put = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/nodes/{node_id}/cleanup-policy"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"enabled":true,"schedule_cron":"not-a-cron","threshold_percent":85,"include_build_cache":true,"prune_volumes":false}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_put.status(), StatusCode::BAD_REQUEST);

        // Valid update persists
        let ok_put = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/nodes/{node_id}/cleanup-policy"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"enabled":true,"schedule_cron":"0 */6 * * *","threshold_percent":75,"include_build_cache":true,"prune_volumes":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_put.status(), StatusCode::OK);
        let saved: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ok_put.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(saved["enabled"], true);
        assert_eq!(saved["schedule_cron"], "0 */6 * * *");
        assert_eq!(saved["threshold_percent"], 75);
        assert_eq!(saved["prune_volumes"], true);
    }

    #[tokio::test]
    async fn service_update_rebuilds_connection_uris() {
        let state = test_state();
        let app = build_router(state);

        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"svc@example.com","password":"password123","display_name":"Ops"}"#,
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

        let create_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/services")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"name":"main-db","kind":"postgres","host_port":15432}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::CREATED);
        let svc: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(create_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let svc_id = svc["id"].as_str().unwrap();

        let patch_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PATCH)
                    .uri(format!("/api/v1/services/{svc_id}"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"name":"analytics-db","image":"postgres:17-alpine","host_port":15440,"database_name":"analytics"}"#,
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
        assert_eq!(updated["name"], "analytics-db");
        assert_eq!(updated["host_port"], 15440);
        assert_eq!(updated["database_name"], "analytics");

        let conn_res = app
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("/api/v1/services/{svc_id}/connection"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(conn_res.status(), StatusCode::OK);
        let conn: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(conn_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(conn["connection_uri"]
            .as_str()
            .unwrap()
            .ends_with("@127.0.0.1:15440/analytics"));
        assert!(conn["internal_uri"]
            .as_str()
            .unwrap()
            .ends_with(":5432/analytics"));
        assert!(!conn["password"].as_str().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backup_cron_validation_presign_and_retention_work() {
        use super::{enforce_backup_retention, presign_for_policy, BackupRunRecord, Utc};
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
                        r#"{"email":"bk@example.com","display_name":"BK","password":"password123","workspace_name":"BK"}"#,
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

        let svc_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/services")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"main-pg","kind":"postgres"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let svc: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(svc_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let svc_id = Uuid::parse_str(svc["id"].as_str().unwrap()).unwrap();

        // Invalid cron rejected
        let bad_cron_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/backups/policies")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"service_id":"{svc_id}","name":"Bad","s3_bucket":"bk","schedule_cron":"not-a-cron"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_cron_res.status(), StatusCode::BAD_REQUEST);

        // Policy with S3 creds creates presigned URLs & enforces retention
        let pol_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/backups/policies")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"service_id":"{svc_id}","name":"PG S3","s3_bucket":"my-bk","s3_prefix":"daily","s3_endpoint":"http://127.0.0.1:18333","s3_region":"us-east-1","s3_access_key":"ak","s3_secret_key":"sk","schedule_cron":"0 3 * * *","retention_count":2}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pol_res.status(), StatusCode::CREATED);
        let pol: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(pol_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let pol_id = Uuid::parse_str(pol["id"].as_str().unwrap()).unwrap();
        let ws_id = Uuid::parse_str(pol["workspace_id"].as_str().unwrap()).unwrap();
        assert_eq!(pol["s3_prefix"], "daily/");

        let pws = state
            .ops
            .get_backup_policy_with_secrets(ws_id, pol_id)
            .await
            .unwrap()
            .unwrap();
        let put_url = presign_for_policy(&state, &pws, "PUT", "daily/main-pg/1.dump", 900)
            .unwrap()
            .expect("should presign PUT URL");
        assert!(put_url.starts_with("http://127.0.0.1:18333/my-bk/daily/main-pg/1.dump?"));
        assert!(put_url.contains("X-Amz-Signature="));

        // Seed 3 succeeded runs and verify retention=2 prunes the oldest
        let base = Utc::now();
        let mut ids = Vec::new();
        for i in 0..3 {
            let rid = Uuid::new_v4();
            ids.push(rid);
            state
                .ops
                .create_backup_run(BackupRunRecord {
                    id: rid,
                    workspace_id: ws_id,
                    policy_id: pol_id,
                    service_id: svc_id,
                    status: "running".into(),
                    object_key: format!("daily/main-pg/{i}.dump"),
                    local_path: None,
                    size_bytes: 0,
                    sha256: None,
                    error_message: None,
                    started_at: base + chrono::Duration::seconds(i),
                    finished_at: None,
                })
                .await
                .unwrap();
            state
                .ops
                .finish_backup_run(rid, true, 128, Some("deadbeef"), None, None)
                .await
                .unwrap();
        }
        let pruned = enforce_backup_retention(&state, ids[2]).await;
        assert_eq!(pruned, 1);
        let remaining = state
            .ops
            .list_succeeded_backup_runs_for_policy(pol_id)
            .await
            .unwrap();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().all(|r| r.id != ids[0]));
    }
}
