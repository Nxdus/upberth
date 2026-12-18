use std::time::Duration;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use upberth_protocol::{
    BackupRestoreCommand, BackupRunCommand, DockerPruneCommand, DockerPruneResponse, HostMetrics,
    ManagedServiceKind, ProvisionServiceCommand, ServerMessage,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::generate_token,
    models::EncryptedSecret,
    notifier::send_notification,
    ops_store::{
        AlertEventRecord, AlertRuleRecord, BackupPolicyRecord, BackupRunRecord,
        ManagedServiceRecord, MetricSampleRecord, NotificationChannelPublic,
        NotificationChannelRow,
    },
    repo::slugify,
    state::AppState,
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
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
    if body.name.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Service name is required"));
    }

    let id = Uuid::new_v4();
    let slug = format!("{}-{}", slugify(&body.name), &id.to_string()[..6]);
    let host_port = body
        .host_port
        .unwrap_or_else(|| body.kind.default_port())
        .max(1);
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
        ManagedServiceKind::Redis => format!("redis://:{password}@127.0.0.1:{host_port}"),
        ManagedServiceKind::Seaweedfs => format!("http://127.0.0.1:{host_port}"),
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
        }));
        if state.send_to_node(node_id, cmd).await.is_err() {
            let _ = state.ops.update_service_status(id, "failed").await;
        }
    }

    Ok((StatusCode::CREATED, Json(created)))
}

#[derive(Debug, Serialize)]
pub struct ServiceConnectionResponse {
    pub service_id: Uuid,
    pub connection_uri: String,
}

pub async fn get_service_connection(
    AuthUser(sess): AuthUser,
    Path(service_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ServiceConnectionResponse>, ApiErr> {
    let svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Managed service not found"))?;

    let aad = format!("{}:{}:svc_uri", sess.workspace.id, service_id);
    let uri = state
        .secrets
        .decrypt(&svc.connection_uri.ciphertext, &svc.connection_uri.nonce, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(ServiceConnectionResponse {
        service_id,
        connection_uri: uri,
    }))
}

pub async fn delete_service(
    AuthUser(sess): AuthUser,
    Path(service_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    let deleted = state
        .ops
        .delete_service(sess.workspace.id, service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Managed service not found"));
    }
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
    if body.name.trim().is_empty() || body.s3_bucket.trim().is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Policy name and S3 bucket are required",
        ));
    }

    let _svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, body.service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Target managed service not found"))?;

    let id = Uuid::new_v4();
    let encrypted_creds = match body.s3_secret.filter(|s| !s.trim().is_empty()) {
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
        schedule_cron: body
            .schedule_cron
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "0 2 * * *".into()),
        retention_count: body.retention_count.unwrap_or(7).clamp(1, 365),
        s3_endpoint: body.s3_endpoint.filter(|s| !s.trim().is_empty()),
        s3_bucket: body.s3_bucket.trim().into(),
        s3_prefix: body
            .s3_prefix
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "upberth-backups/".into()),
        enabled: true,
        created_at: Utc::now(),
    };

    let created = state
        .ops
        .create_backup_policy(policy, encrypted_creds)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_backup_policy(
    AuthUser(sess): AuthUser,
    Path(policy_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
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

pub async fn trigger_backup_policy(
    AuthUser(sess): AuthUser,
    Path(policy_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<BackupRunRecord>), ApiErr> {
    let policy = state
        .ops
        .get_backup_policy(sess.workspace.id, policy_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Backup policy not found"))?;

    let svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, policy.service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Target service not found"))?;

    let run_id = Uuid::new_v4();
    let object_key = format!(
        "{}{}/{}.dump",
        policy.s3_prefix,
        svc.record.slug,
        Utc::now().format("%Y%m%dT%H%M%SZ")
    );
    let run = state
        .ops
        .create_backup_run(BackupRunRecord {
            id: run_id,
            workspace_id: sess.workspace.id,
            policy_id,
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
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Some(node_id) = svc.record.node_id {
        let cmd = ServerMessage::RunBackup(Box::new(BackupRunCommand {
            run_id,
            service_kind: svc.record.kind,
            container_name: svc.record.container_name,
            username: svc.record.username,
            database_name: svc.record.database_name,
            object_key,
            upload_url: None,
        }));
        if let Err(err) = state.send_to_node(node_id, cmd).await {
            let _ = state
                .ops
                .finish_backup_run(run_id, false, 0, None, None, Some(&err))
                .await;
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
    }

    let fresh = state
        .ops
        .get_backup_run(sess.workspace.id, run_id)
        .await
        .ok()
        .flatten()
        .unwrap_or(run);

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
    let run = state
        .ops
        .get_backup_run(sess.workspace.id, run_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Backup run not found"))?;

    let svc = state
        .ops
        .get_service_with_secrets(sess.workspace.id, run.service_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Target service not found"))?;

    let Some(node_id) = svc.record.node_id else {
        return Err(err_json(StatusCode::BAD_REQUEST, "Service has no target node"));
    };

    let request_id = Uuid::new_v4();
    let cmd = ServerMessage::RestoreBackup(Box::new(BackupRestoreCommand {
        request_id,
        run_id,
        service_kind: svc.record.kind,
        container_name: svc.record.container_name,
        username: svc.record.username,
        database_name: svc.record.database_name,
        local_path: run.local_path,
        download_url: None,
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
}

fn default_true() -> bool {
    true
}

pub async fn prune_node_docker(
    AuthUser(_sess): AuthUser,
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
            }),
        )
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(resp)) => Ok(Json(resp)),
        Ok(Err(_)) => Err(err_json(StatusCode::BAD_GATEWAY, "Agent channel closed")),
        Err(_) => Err(err_json(StatusCode::GATEWAY_TIMEOUT, "Docker prune timed out")),
    }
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
    if !matches!(body.metric.as_str(), "cpu_percent" | "memory_percent") {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Metric must be cpu_percent or memory_percent",
        ));
    }
    if !(1.0..=100.0).contains(&body.threshold) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Threshold must be between 1 and 100",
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
    let events = state
        .ops
        .list_alert_events(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(AlertEventsResponse { events }))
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
    let Ok(rules) = state.ops.list_all_enabled_alert_rules().await else {
        return;
    };
    let mem_pct = if metrics.memory_total_bytes > 0 {
        (metrics.memory_used_bytes as f32 / metrics.memory_total_bytes as f32) * 100.0
    } else {
        0.0
    };

    for rule in rules {
        let value = match rule.metric.as_str() {
            "cpu_percent" => metrics.cpu_usage_percent,
            "memory_percent" => mem_pct,
            _ => continue,
        };
        if value >= rule.threshold {
            let message = format!(
                "Node {node_name}: {} reached {:.1}% (threshold {:.1}%)",
                rule.metric, value, rule.threshold
            );
            let _ = state
                .ops
                .record_alert_event(AlertEventRecord {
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
                })
                .await;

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
        build_router, config::ServerConfig, phase3::evaluate_metrics_alerts, repo::Repository,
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

        let node_id = Uuid::new_v4();
        let metrics = HostMetrics {
            cpu_usage_percent: 91.4,
            memory_used_bytes: 8_000_000_000,
            memory_total_bytes: 16_000_000_000,
            uptime_secs: 1000,
            running_containers: 3,
        };
        state.ops.record_metric_sample(node_id, &metrics).await.unwrap();
        evaluate_metrics_alerts(&state, node_id, "prod-01", &metrics).await;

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
}
