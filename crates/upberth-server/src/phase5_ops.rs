use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use upberth_protocol::{
    BackupRunResponse, ExecTaskCommand, ExecTaskResponse, FanControlAction, FanControlCommand,
    FanControlMode, ServerMessage, VolumeBackupCommand,
};
use uuid::Uuid;

use crate::{auth::AuthUser, models::EncryptedSecret, s3, state::AppState};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

// ---------------------------------------------------------------------------
// Data Models
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronJobRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub name: String,
    pub schedule_cron: String,
    pub command: String,
    pub enabled: bool,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_status: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CronJobRunRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub job_id: Uuid,
    pub application_id: Uuid,
    pub status: String,
    pub exit_code: Option<i32>,
    pub output: String,
    pub error_message: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UptimeCheckRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Option<Uuid>,
    pub name: String,
    pub url: String,
    pub interval_secs: i32,
    pub timeout_secs: i32,
    pub expected_status: i32,
    pub ssl_alert_days: i32,
    pub enabled: bool,
    pub last_status: String,
    pub last_status_code: Option<i32>,
    pub last_latency_ms: Option<i32>,
    pub last_ssl_days_remaining: Option<i32>,
    pub last_error: Option<String>,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeBackupPolicyRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub volume_id: Uuid,
    pub name: String,
    pub schedule_cron: String,
    pub retention_count: i32,
    pub s3_endpoint: Option<String>,
    pub s3_bucket: String,
    pub s3_prefix: String,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeBackupRunRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub policy_id: Uuid,
    pub application_id: Uuid,
    pub volume_id: Uuid,
    pub status: String,
    pub object_key: String,
    pub local_path: Option<String>,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub error_message: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FanCurvePoint {
    pub temp_c: f32,
    pub duty_percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeFanCurveRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub node_id: Uuid,
    pub fan_id: String,
    pub enabled: bool,
    pub points: Vec<FanCurvePoint>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitDeployKeyPublic {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub provider: String,
    pub public_key_hint: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct GitDeployKeyWithSecret {
    pub public: GitDeployKeyPublic,
    pub private_key: EncryptedSecret,
}

// ---------------------------------------------------------------------------
// Store (PostgreSQL + Memory fallback)
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct Phase5Store {
    pub(crate) pool: Option<PgPool>,
    pub(crate) mem: Arc<RwLock<Phase5Mem>>,
}

#[derive(Default)]
pub(crate) struct Phase5Mem {
    pub cron_jobs: HashMap<Uuid, CronJobRecord>,
    pub cron_runs: Vec<CronJobRunRecord>,
    pub uptime_checks: HashMap<Uuid, UptimeCheckRecord>,
    pub vol_policies: HashMap<Uuid, (VolumeBackupPolicyRecord, Option<EncryptedSecret>)>,
    pub vol_runs: Vec<VolumeBackupRunRecord>,
    pub fan_curves: HashMap<(Uuid, String), NodeFanCurveRecord>,
    pub fan_last_duty: HashMap<(Uuid, String), u8>,
    pub deploy_keys: HashMap<Uuid, GitDeployKeyWithSecret>,
}

impl Phase5Store {
    pub fn from_pool(pool: Option<PgPool>) -> Self {
        Self {
            pool,
            mem: Arc::new(RwLock::new(Phase5Mem::default())),
        }
    }
}

/// Linearly interpolates target fan duty (%) from temperature curve points.
pub fn interpolate_fan_duty(points: &[FanCurvePoint], temp_c: f32) -> Option<u8> {
    if points.is_empty() {
        return None;
    }
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.temp_c.partial_cmp(&b.temp_c).unwrap_or(std::cmp::Ordering::Equal));
    if temp_c <= sorted[0].temp_c {
        return Some(sorted[0].duty_percent.min(100));
    }
    let last = sorted.last()?;
    if temp_c >= last.temp_c {
        return Some(last.duty_percent.min(100));
    }
    for w in sorted.windows(2) {
        let (p0, p1) = (&w[0], &w[1]);
        if temp_c >= p0.temp_c && temp_c <= p1.temp_c {
            let span = (p1.temp_c - p0.temp_c).max(0.001);
            let t = (temp_c - p0.temp_c) / span;
            let duty = p0.duty_percent as f32 + t * (p1.duty_percent as f32 - p0.duty_percent as f32);
            return Some(duty.round().clamp(0.0, 100.0) as u8);
        }
    }
    Some(last.duty_percent.min(100))
}

fn sanitize_volume_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|c| c == '_' || c == '-');
    if trimmed.is_empty() {
        "data".into()
    } else {
        trimmed.to_string()
    }
}

// ---------------------------------------------------------------------------
// #1 Scheduled Cron Jobs & One-Off Tasks
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateCronJobRequest {
    pub name: String,
    pub schedule_cron: String,
    pub command: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize)]
pub struct CronJobsResponse {
    pub jobs: Vec<CronJobRecord>,
    pub runs: Vec<CronJobRunRecord>,
}

pub async fn list_cron_jobs(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<CronJobsResponse>, ApiErr> {
    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    if let Some(pool) = &state.phase5.pool {
        let jrows = sqlx::query(
            "SELECT id, workspace_id, application_id, name, schedule_cron, command, enabled,
                    last_run_at, last_status, created_at
             FROM cron_jobs
             WHERE workspace_id = $1 AND application_id = $2
             ORDER BY created_at DESC",
        )
        .bind(sess.workspace.id)
        .bind(app_id)
        .fetch_all(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let jobs = jrows
            .into_iter()
            .map(|r| CronJobRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                application_id: r.get("application_id"),
                name: r.get("name"),
                schedule_cron: r.get("schedule_cron"),
                command: r.get("command"),
                enabled: r.get("enabled"),
                last_run_at: r.get("last_run_at"),
                last_status: r.get("last_status"),
                created_at: r.get("created_at"),
            })
            .collect();
        let rrows = sqlx::query(
            "SELECT id, workspace_id, job_id, application_id, status, exit_code, output,
                    error_message, started_at, finished_at
             FROM cron_job_runs
             WHERE workspace_id = $1 AND application_id = $2
             ORDER BY started_at DESC
             LIMIT 30",
        )
        .bind(sess.workspace.id)
        .bind(app_id)
        .fetch_all(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let runs = rrows
            .into_iter()
            .map(|r| CronJobRunRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                job_id: r.get("job_id"),
                application_id: r.get("application_id"),
                status: r.get("status"),
                exit_code: r.get("exit_code"),
                output: r.get("output"),
                error_message: r.get("error_message"),
                started_at: r.get("started_at"),
                finished_at: r.get("finished_at"),
            })
            .collect();
        Ok(Json(CronJobsResponse { jobs, runs }))
    } else {
        let guard = state.phase5.mem.read().await;
        let jobs = guard
            .cron_jobs
            .values()
            .filter(|j| j.workspace_id == sess.workspace.id && j.application_id == app_id)
            .cloned()
            .collect();
        let mut runs: Vec<CronJobRunRecord> = guard
            .cron_runs
            .iter()
            .filter(|r| r.workspace_id == sess.workspace.id && r.application_id == app_id)
            .cloned()
            .collect();
        runs.sort_by_key(|r| std::cmp::Reverse(r.started_at));
        runs.truncate(30);
        Ok(Json(CronJobsResponse { jobs, runs }))
    }
}

pub async fn create_cron_job(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateCronJobRequest>,
) -> Result<(StatusCode, Json<CronJobRecord>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    if body.name.trim().is_empty() || body.command.trim().is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "name and command are required",
        ));
    }
    let cron = body.schedule_cron.trim();
    if cron.split_whitespace().count() != 5 {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "schedule_cron must be a 5-field cron expression (e.g. '0 3 * * *')",
        ));
    }
    let id = Uuid::new_v4();
    let now = Utc::now();
    let rec = CronJobRecord {
        id,
        workspace_id: sess.workspace.id,
        application_id: app_id,
        name: body.name.trim().into(),
        schedule_cron: cron.into(),
        command: body.command.trim().into(),
        enabled: body.enabled,
        last_run_at: None,
        last_status: None,
        created_at: now,
    };
    if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "INSERT INTO cron_jobs (id, workspace_id, application_id, name, schedule_cron, command, enabled)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(rec.id)
        .bind(rec.workspace_id)
        .bind(rec.application_id)
        .bind(&rec.name)
        .bind(&rec.schedule_cron)
        .bind(&rec.command)
        .bind(rec.enabled)
        .execute(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    } else {
        state.phase5.mem.write().await.cron_jobs.insert(id, rec.clone());
    }
    Ok((StatusCode::CREATED, Json(rec)))
}

pub async fn delete_cron_job(
    AuthUser(sess): AuthUser,
    Path((app_id, job_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    if let Some(pool) = &state.phase5.pool {
        let res = sqlx::query(
            "DELETE FROM cron_jobs WHERE workspace_id = $1 AND application_id = $2 AND id = $3",
        )
        .bind(sess.workspace.id)
        .bind(app_id)
        .bind(job_id)
        .execute(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if res.rows_affected() == 0 {
            return Err(err_json(StatusCode::NOT_FOUND, "Cron job not found"));
        }
    } else {
        let mut guard = state.phase5.mem.write().await;
        let removed = guard
            .cron_jobs
            .get(&job_id)
            .is_some_and(|j| j.workspace_id == sess.workspace.id && j.application_id == app_id);
        if !removed {
            return Err(err_json(StatusCode::NOT_FOUND, "Cron job not found"));
        }
        guard.cron_jobs.remove(&job_id);
        guard.cron_runs.retain(|r| r.job_id != job_id);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn run_cron_job_now(
    AuthUser(sess): AuthUser,
    Path((app_id, job_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<CronJobRunRecord>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    let node_id = app
        .node_id
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Application has no target node"))?;
    let dep_id = app
        .active_deployment_id
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Application has no running deployment"))?;
    let container_name = state
        .repo
        .get_deployment(sess.workspace.id, dep_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .and_then(|d| d.container_name)
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "No running container found"))?;

    let job = if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "SELECT id, workspace_id, application_id, name, schedule_cron, command, enabled, last_run_at, last_status, created_at
             FROM cron_jobs WHERE workspace_id = $1 AND application_id = $2 AND id = $3",
        )
        .bind(sess.workspace.id)
        .bind(app_id)
        .bind(job_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(|r| CronJobRecord {
            id: r.get("id"),
            workspace_id: r.get("workspace_id"),
            application_id: r.get("application_id"),
            name: r.get("name"),
            schedule_cron: r.get("schedule_cron"),
            command: r.get("command"),
            enabled: r.get("enabled"),
            last_run_at: r.get("last_run_at"),
            last_status: r.get("last_status"),
            created_at: r.get("created_at"),
        })
    } else {
        state
            .phase5
            .mem
            .read()
            .await
            .cron_jobs
            .get(&job_id)
            .filter(|j| j.workspace_id == sess.workspace.id && j.application_id == app_id)
            .cloned()
    }
    .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Cron job not found"))?;

    let run = CronJobRunRecord {
        id: Uuid::new_v4(),
        workspace_id: sess.workspace.id,
        job_id: job.id,
        application_id: app_id,
        status: "running".into(),
        exit_code: None,
        output: String::new(),
        error_message: None,
        started_at: Utc::now(),
        finished_at: None,
    };
    if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "INSERT INTO cron_job_runs (id, workspace_id, job_id, application_id, status)
             VALUES ($1, $2, $3, $4, 'running')",
        )
        .bind(run.id)
        .bind(run.workspace_id)
        .bind(run.job_id)
        .bind(run.application_id)
        .execute(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    } else {
        state.phase5.mem.write().await.cron_runs.push(run.clone());
    }

    let _ = state
        .send_to_node(
            node_id,
            ServerMessage::ExecTask(ExecTaskCommand {
                run_id: run.id,
                container_name,
                command: job.command,
                timeout_secs: Some(300),
                max_output_bytes: Some(65_536),
            }),
        )
        .await;

    Ok((StatusCode::ACCEPTED, Json(run)))
}

pub async fn finish_cron_run(state: &AppState, res: ExecTaskResponse) {
    let status = if res.success { "succeeded" } else { "failed" };
    let now = Utc::now();
    if let Some(pool) = &state.phase5.pool {
        if let Ok(Some(row)) = sqlx::query(
            "UPDATE cron_job_runs
             SET status = $2, exit_code = $3, output = $4, error_message = $5, finished_at = $6
             WHERE id = $1
             RETURNING job_id, workspace_id",
        )
        .bind(res.run_id)
        .bind(status)
        .bind(res.exit_code)
        .bind(&res.output)
        .bind(&res.error)
        .bind(now)
        .fetch_optional(pool)
        .await
        {
            let job_id: Uuid = row.get("job_id");
            let ws_id: Uuid = row.get("workspace_id");
            let _ = sqlx::query(
                "UPDATE cron_jobs SET last_run_at = $2, last_status = $3, updated_at = $2 WHERE id = $1",
            )
            .bind(job_id)
            .bind(now)
            .bind(status)
            .execute(pool)
            .await;
            state.emit_event("cron_jobs", Some(ws_id), None, Some(job_id));
        }
    } else {
        let mut guard = state.phase5.mem.write().await;
        let mut job_id = None;
        let mut ws_id = None;
        if let Some(r) = guard.cron_runs.iter_mut().find(|r| r.id == res.run_id) {
            r.status = status.into();
            r.exit_code = res.exit_code;
            r.output = res.output;
            r.error_message = res.error;
            r.finished_at = Some(now);
            job_id = Some(r.job_id);
            ws_id = Some(r.workspace_id);
        }
        if let Some(jid) = job_id {
            if let Some(j) = guard.cron_jobs.get_mut(&jid) {
                j.last_run_at = Some(now);
                j.last_status = Some(status.into());
            }
            drop(guard);
            state.emit_event("cron_jobs", ws_id, None, Some(jid));
        }
    }
}

// ---------------------------------------------------------------------------
// #2 HTTP Uptime Monitoring & SSL Expiry Checks
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct UptimeChecksResponse {
    pub checks: Vec<UptimeCheckRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateUptimeCheckRequest {
    pub application_id: Option<Uuid>,
    pub name: String,
    pub url: String,
    pub interval_secs: Option<i32>,
    pub timeout_secs: Option<i32>,
    pub expected_status: Option<i32>,
    pub ssl_alert_days: Option<i32>,
}

pub async fn list_uptime_checks(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<UptimeChecksResponse>, ApiErr> {
    if let Some(pool) = &state.phase5.pool {
        let rows = sqlx::query(
            "SELECT id, workspace_id, application_id, name, url, interval_secs, timeout_secs,
                    expected_status, ssl_alert_days, enabled, last_status, last_status_code,
                    last_latency_ms, last_ssl_days_remaining, last_error, last_checked_at, created_at
             FROM uptime_checks
             WHERE workspace_id = $1
             ORDER BY created_at DESC",
        )
        .bind(sess.workspace.id)
        .fetch_all(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let checks = rows
            .into_iter()
            .map(|r| UptimeCheckRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                application_id: r.get("application_id"),
                name: r.get("name"),
                url: r.get("url"),
                interval_secs: r.get("interval_secs"),
                timeout_secs: r.get("timeout_secs"),
                expected_status: r.get("expected_status"),
                ssl_alert_days: r.get("ssl_alert_days"),
                enabled: r.get("enabled"),
                last_status: r.get("last_status"),
                last_status_code: r.get("last_status_code"),
                last_latency_ms: r.get("last_latency_ms"),
                last_ssl_days_remaining: r.get("last_ssl_days_remaining"),
                last_error: r.get("last_error"),
                last_checked_at: r.get("last_checked_at"),
                created_at: r.get("created_at"),
            })
            .collect();
        Ok(Json(UptimeChecksResponse { checks }))
    } else {
        let guard = state.phase5.mem.read().await;
        let checks = guard
            .uptime_checks
            .values()
            .filter(|c| c.workspace_id == sess.workspace.id)
            .cloned()
            .collect();
        Ok(Json(UptimeChecksResponse { checks }))
    }
}

pub async fn create_uptime_check(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateUptimeCheckRequest>,
) -> Result<(StatusCode, Json<UptimeCheckRecord>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let url = body.url.trim().to_string();
    if body.name.trim().is_empty() || (!url.starts_with("http://") && !url.starts_with("https://")) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "name and an http:// or https:// url are required",
        ));
    }
    let rec = UptimeCheckRecord {
        id: Uuid::new_v4(),
        workspace_id: sess.workspace.id,
        application_id: body.application_id,
        name: body.name.trim().into(),
        url,
        interval_secs: body.interval_secs.unwrap_or(60).max(15),
        timeout_secs: body.timeout_secs.unwrap_or(10).clamp(1, 60),
        expected_status: body.expected_status.unwrap_or(200).clamp(100, 599),
        ssl_alert_days: body.ssl_alert_days.unwrap_or(14).clamp(1, 90),
        enabled: true,
        last_status: "pending".into(),
        last_status_code: None,
        last_latency_ms: None,
        last_ssl_days_remaining: None,
        last_error: None,
        last_checked_at: None,
        created_at: Utc::now(),
    };
    if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "INSERT INTO uptime_checks
                (id, workspace_id, application_id, name, url, interval_secs, timeout_secs, expected_status, ssl_alert_days)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(rec.id)
        .bind(rec.workspace_id)
        .bind(rec.application_id)
        .bind(&rec.name)
        .bind(&rec.url)
        .bind(rec.interval_secs)
        .bind(rec.timeout_secs)
        .bind(rec.expected_status)
        .bind(rec.ssl_alert_days)
        .execute(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    } else {
        state
            .phase5
            .mem
            .write()
            .await
            .uptime_checks
            .insert(rec.id, rec.clone());
    }
    // Kick off immediate probe
    state.emit_event("uptime", Some(sess.workspace.id), None, Some(rec.id));
    let st = state.clone();
    let rec_clone = rec.clone();
    tokio::spawn(async move {
        probe_uptime_check(&st, rec_clone).await;
    });
    Ok((StatusCode::CREATED, Json(rec)))
}

pub async fn delete_uptime_check(
    AuthUser(sess): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    if let Some(pool) = &state.phase5.pool {
        let res = sqlx::query("DELETE FROM uptime_checks WHERE workspace_id = $1 AND id = $2")
            .bind(sess.workspace.id)
            .bind(id)
            .execute(pool)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if res.rows_affected() == 0 {
            return Err(err_json(StatusCode::NOT_FOUND, "Uptime check not found"));
        }
    } else {
        let mut guard = state.phase5.mem.write().await;
        if guard
            .uptime_checks
            .get(&id)
            .is_none_or(|c| c.workspace_id != sess.workspace.id)
        {
            return Err(err_json(StatusCode::NOT_FOUND, "Uptime check not found"));
        }
        guard.uptime_checks.remove(&id);
    }
    state.emit_event("uptime", Some(sess.workspace.id), None, Some(id));
    Ok(StatusCode::NO_CONTENT)
}

async fn probe_uptime_check(state: &AppState, check: UptimeCheckRecord) {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(check.timeout_secs.max(1) as u64))
        .build()
        .unwrap_or_default();
    let start = std::time::Instant::now();
    let (status, code, err) = match client.get(&check.url).send().await {
        Ok(resp) => {
            let status_code = resp.status().as_u16() as i32;
            let ok = status_code == check.expected_status
                || (check.expected_status == 200 && (200..400).contains(&status_code));
            if ok {
                ("up", Some(status_code), None)
            } else {
                (
                    "down",
                    Some(status_code),
                    Some(format!("Expected {}, got {}", check.expected_status, status_code)),
                )
            }
        }
        Err(e) => ("down", None, Some(e.to_string())),
    };
    let latency = start.elapsed().as_millis() as i32;
    let now = Utc::now();
    if let Some(pool) = &state.phase5.pool {
        let _ = sqlx::query(
            "UPDATE uptime_checks
             SET last_status = $2, last_status_code = $3, last_latency_ms = $4,
                 last_error = $5, last_checked_at = $6
             WHERE id = $1",
        )
        .bind(check.id)
        .bind(status)
        .bind(code)
        .bind(latency)
        .bind(&err)
        .bind(now)
        .execute(pool)
        .await;
    } else if let Some(c) = state.phase5.mem.write().await.uptime_checks.get_mut(&check.id) {
        c.last_status = status.into();
        c.last_status_code = code;
        c.last_latency_ms = Some(latency);
        c.last_error = err;
        c.last_checked_at = Some(now);
    }
    state.emit_event("uptime", Some(check.workspace_id), None, Some(check.id));
}

pub fn spawn_phase5_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        loop {
            ticker.tick().await;
            let checks = if let Some(pool) = &state.phase5.pool {
                sqlx::query(
                    "SELECT id, workspace_id, application_id, name, url, interval_secs, timeout_secs,
                            expected_status, ssl_alert_days, enabled, last_status, last_status_code,
                            last_latency_ms, last_ssl_days_remaining, last_error, last_checked_at, created_at
                     FROM uptime_checks WHERE enabled = TRUE",
                )
                .fetch_all(pool)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|r| UptimeCheckRecord {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    application_id: r.get("application_id"),
                    name: r.get("name"),
                    url: r.get("url"),
                    interval_secs: r.get("interval_secs"),
                    timeout_secs: r.get("timeout_secs"),
                    expected_status: r.get("expected_status"),
                    ssl_alert_days: r.get("ssl_alert_days"),
                    enabled: r.get("enabled"),
                    last_status: r.get("last_status"),
                    last_status_code: r.get("last_status_code"),
                    last_latency_ms: r.get("last_latency_ms"),
                    last_ssl_days_remaining: r.get("last_ssl_days_remaining"),
                    last_error: r.get("last_error"),
                    last_checked_at: r.get("last_checked_at"),
                    created_at: r.get("created_at"),
                })
                .collect::<Vec<_>>()
            } else {
                state
                    .phase5
                    .mem
                    .read()
                    .await
                    .uptime_checks
                    .values()
                    .filter(|c| c.enabled)
                    .cloned()
                    .collect()
            };
            for check in checks {
                let st = state.clone();
                tokio::spawn(async move {
                    probe_uptime_check(&st, check).await;
                });
            }
        }
    });
}

// ---------------------------------------------------------------------------
// #3 Application Volume S3 Backups
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct VolumeBackupsResponse {
    pub policies: Vec<VolumeBackupPolicyRecord>,
    pub runs: Vec<VolumeBackupRunRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateVolumeBackupPolicyRequest {
    pub volume_id: Uuid,
    pub name: String,
    pub schedule_cron: Option<String>,
    pub retention_count: Option<i32>,
    pub s3_endpoint: Option<String>,
    pub s3_bucket: String,
    pub s3_prefix: Option<String>,
    pub s3_access_key: Option<String>,
    pub s3_secret_key: Option<String>,
}

pub async fn list_volume_backups(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<VolumeBackupsResponse>, ApiErr> {
    let _app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    if let Some(pool) = &state.phase5.pool {
        let prows = sqlx::query(
            "SELECT id, workspace_id, application_id, volume_id, name, schedule_cron,
                    retention_count, s3_endpoint, s3_bucket, s3_prefix, enabled, created_at
             FROM volume_backup_policies
             WHERE workspace_id = $1 AND application_id = $2
             ORDER BY created_at DESC",
        )
        .bind(sess.workspace.id)
        .bind(app_id)
        .fetch_all(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let policies = prows
            .into_iter()
            .map(|r| VolumeBackupPolicyRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                application_id: r.get("application_id"),
                volume_id: r.get("volume_id"),
                name: r.get("name"),
                schedule_cron: r.get("schedule_cron"),
                retention_count: r.get("retention_count"),
                s3_endpoint: r.get("s3_endpoint"),
                s3_bucket: r.get("s3_bucket"),
                s3_prefix: r.get("s3_prefix"),
                enabled: r.get("enabled"),
                created_at: r.get("created_at"),
            })
            .collect();
        let rrows = sqlx::query(
            "SELECT id, workspace_id, policy_id, application_id, volume_id, status, object_key,
                    local_path, size_bytes, sha256, error_message, started_at, finished_at
             FROM volume_backup_runs
             WHERE workspace_id = $1 AND application_id = $2
             ORDER BY started_at DESC LIMIT 30",
        )
        .bind(sess.workspace.id)
        .bind(app_id)
        .fetch_all(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let runs = rrows
            .into_iter()
            .map(|r| VolumeBackupRunRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                policy_id: r.get("policy_id"),
                application_id: r.get("application_id"),
                volume_id: r.get("volume_id"),
                status: r.get("status"),
                object_key: r.get("object_key"),
                local_path: r.get("local_path"),
                size_bytes: r.get::<i64, _>("size_bytes").max(0) as u64,
                sha256: r.get("sha256"),
                error_message: r.get("error_message"),
                started_at: r.get("started_at"),
                finished_at: r.get("finished_at"),
            })
            .collect();
        Ok(Json(VolumeBackupsResponse { policies, runs }))
    } else {
        let guard = state.phase5.mem.read().await;
        let policies = guard
            .vol_policies
            .values()
            .filter(|(p, _)| p.workspace_id == sess.workspace.id && p.application_id == app_id)
            .map(|(p, _)| p.clone())
            .collect();
        let runs = guard
            .vol_runs
            .iter()
            .filter(|r| r.workspace_id == sess.workspace.id && r.application_id == app_id)
            .cloned()
            .collect();
        Ok(Json(VolumeBackupsResponse { policies, runs }))
    }
}

pub async fn create_volume_backup_policy(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateVolumeBackupPolicyRequest>,
) -> Result<(StatusCode, Json<VolumeBackupPolicyRecord>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let volumes = state
        .repo
        .list_application_volumes(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !volumes.iter().any(|v| v.id == body.volume_id) {
        return Err(err_json(StatusCode::NOT_FOUND, "Volume not found"));
    }
    if body.name.trim().is_empty() || body.s3_bucket.trim().is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "name and s3_bucket are required",
        ));
    }
    let id = Uuid::new_v4();
    let creds = match (body.s3_access_key, body.s3_secret_key) {
        (Some(ak), Some(sk)) if !ak.is_empty() && !sk.is_empty() => {
            let json = serde_json::json!({ "access_key_id": ak, "secret_access_key": sk }).to_string();
            let aad = format!("{}:{}:vol_s3", sess.workspace.id, id);
            let (ciphertext, nonce) = state
                .secrets
                .encrypt(&json, &aad)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            Some(EncryptedSecret { ciphertext, nonce })
        }
        _ => None,
    };
    let rec = VolumeBackupPolicyRecord {
        id,
        workspace_id: sess.workspace.id,
        application_id: app_id,
        volume_id: body.volume_id,
        name: body.name.trim().into(),
        schedule_cron: body.schedule_cron.unwrap_or_else(|| "0 3 * * *".into()),
        retention_count: body.retention_count.unwrap_or(7).max(1),
        s3_endpoint: body.s3_endpoint.filter(|s| !s.trim().is_empty()),
        s3_bucket: body.s3_bucket.trim().into(),
        s3_prefix: body
            .s3_prefix
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "upberth-volume-backups/".into()),
        enabled: true,
        created_at: Utc::now(),
    };
    if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "INSERT INTO volume_backup_policies
                (id, workspace_id, application_id, volume_id, name, schedule_cron, retention_count,
                 s3_endpoint, s3_bucket, s3_prefix, s3_credentials_ciphertext, s3_credentials_nonce)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
        )
        .bind(rec.id)
        .bind(rec.workspace_id)
        .bind(rec.application_id)
        .bind(rec.volume_id)
        .bind(&rec.name)
        .bind(&rec.schedule_cron)
        .bind(rec.retention_count)
        .bind(&rec.s3_endpoint)
        .bind(&rec.s3_bucket)
        .bind(&rec.s3_prefix)
        .bind(creds.as_ref().map(|c| c.ciphertext.as_slice()))
        .bind(creds.as_ref().map(|c| c.nonce.as_slice()))
        .execute(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    } else {
        state
            .phase5
            .mem
            .write()
            .await
            .vol_policies
            .insert(id, (rec.clone(), creds));
    }
    Ok((StatusCode::CREATED, Json(rec)))
}

pub async fn trigger_volume_backup(
    AuthUser(sess): AuthUser,
    Path((app_id, policy_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<VolumeBackupRunRecord>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    let node_id = app
        .node_id
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Application has no target node"))?;
    let (policy, s3_creds) = if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "SELECT id, workspace_id, application_id, volume_id, name, schedule_cron, retention_count,
                    s3_endpoint, s3_bucket, s3_prefix, s3_credentials_ciphertext, s3_credentials_nonce,
                    enabled, created_at
             FROM volume_backup_policies
             WHERE workspace_id = $1 AND application_id = $2 AND id = $3",
        )
        .bind(sess.workspace.id)
        .bind(app_id)
        .bind(policy_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map(|r| {
            let ct: Option<Vec<u8>> = r.get("s3_credentials_ciphertext");
            let nonce: Option<Vec<u8>> = r.get("s3_credentials_nonce");
            let creds = match (ct, nonce) {
                (Some(ciphertext), Some(nonce)) => Some(EncryptedSecret { ciphertext, nonce }),
                _ => None,
            };
            (
                VolumeBackupPolicyRecord {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    application_id: r.get("application_id"),
                    volume_id: r.get("volume_id"),
                    name: r.get("name"),
                    schedule_cron: r.get("schedule_cron"),
                    retention_count: r.get("retention_count"),
                    s3_endpoint: r.get("s3_endpoint"),
                    s3_bucket: r.get("s3_bucket"),
                    s3_prefix: r.get("s3_prefix"),
                    enabled: r.get("enabled"),
                    created_at: r.get("created_at"),
                },
                creds,
            )
        })
    } else {
        state
            .phase5
            .mem
            .read()
            .await
            .vol_policies
            .get(&policy_id)
            .filter(|(p, _)| p.workspace_id == sess.workspace.id && p.application_id == app_id)
            .cloned()
    }
    .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Volume backup policy not found"))?;

    let vol = state
        .repo
        .list_application_volumes(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .into_iter()
        .find(|v| v.id == policy.volume_id)
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Volume not found"))?;

    let volume_name = format!(
        "upberth_app_{}_{}",
        sanitize_volume_segment(&app.slug),
        sanitize_volume_segment(&vol.name)
    );
    let run_id = Uuid::new_v4();
    let object_key = format!(
        "{}{}/{}.tar.gz",
        policy.s3_prefix.trim_end_matches('/'),
        "",
        run_id
    )
    .replace("//", "/");

    let upload_url = s3_creds.and_then(|c| {
        let aad = format!("{}:{}:vol_s3", sess.workspace.id, policy.id);
        let raw = state.secrets.decrypt(&c.ciphertext, &c.nonce, &aad).ok()?;
        let parsed = s3::S3Credentials::parse_stored(&raw).ok()?;
        let target = s3::S3Target {
            endpoint: policy.s3_endpoint.as_deref(),
            bucket: &policy.s3_bucket,
            key: &object_key,
            creds: &parsed,
        };
        s3::presign_url("PUT", &target, 900, Utc::now()).ok()
    });

    let run = VolumeBackupRunRecord {
        id: run_id,
        workspace_id: sess.workspace.id,
        policy_id: policy.id,
        application_id: app_id,
        volume_id: vol.id,
        status: "running".into(),
        object_key: object_key.clone(),
        local_path: None,
        size_bytes: 0,
        sha256: None,
        error_message: None,
        started_at: Utc::now(),
        finished_at: None,
    };
    if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "INSERT INTO volume_backup_runs
                (id, workspace_id, policy_id, application_id, volume_id, status, object_key)
             VALUES ($1,$2,$3,$4,$5,'running',$6)",
        )
        .bind(run.id)
        .bind(run.workspace_id)
        .bind(run.policy_id)
        .bind(run.application_id)
        .bind(run.volume_id)
        .bind(&run.object_key)
        .execute(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    } else {
        state.phase5.mem.write().await.vol_runs.push(run.clone());
    }

    let _ = state
        .send_to_node(
            node_id,
            ServerMessage::RunVolumeBackup(Box::new(VolumeBackupCommand {
                run_id,
                volume_name,
                object_key,
                upload_url,
            })),
        )
        .await;

    Ok((StatusCode::ACCEPTED, Json(run)))
}

pub async fn finish_volume_backup_run(state: &AppState, res: BackupRunResponse) {
    let status = if res.success { "succeeded" } else { "failed" };
    let now = Utc::now();
    if let Some(pool) = &state.phase5.pool {
        let _ = sqlx::query(
            "UPDATE volume_backup_runs
             SET status = $2, size_bytes = $3, sha256 = $4, local_path = $5,
                 error_message = $6, finished_at = $7
             WHERE id = $1",
        )
        .bind(res.run_id)
        .bind(status)
        .bind(res.size_bytes as i64)
        .bind(&res.sha256)
        .bind(&res.local_path)
        .bind(&res.error)
        .bind(now)
        .execute(pool)
        .await;
    } else if let Some(r) = state
        .phase5
        .mem
        .write()
        .await
        .vol_runs
        .iter_mut()
        .find(|r| r.id == res.run_id)
    {
        r.status = status.into();
        r.size_bytes = res.size_bytes;
        r.sha256 = res.sha256;
        r.local_path = res.local_path;
        r.error_message = res.error;
        r.finished_at = Some(now);
    }
    state.emit_event("backups", None, None, Some(res.run_id));
}

// ---------------------------------------------------------------------------
// #8 Auto Fan Curve per Node & Fan
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct FanCurvesResponse {
    pub curves: Vec<NodeFanCurveRecord>,
}

#[derive(Debug, Deserialize)]
pub struct UpsertFanCurveRequest {
    pub fan_id: String,
    pub enabled: bool,
    pub points: Vec<FanCurvePoint>,
}

pub async fn list_fan_curves(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<FanCurvesResponse>, ApiErr> {
    if let Some(pool) = &state.phase5.pool {
        let rows = sqlx::query(
            "SELECT id, workspace_id, node_id, fan_id, enabled, points_json, updated_at
             FROM node_fan_curves
             WHERE workspace_id = $1 AND node_id = $2",
        )
        .bind(sess.workspace.id)
        .bind(node_id)
        .fetch_all(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let curves = rows
            .into_iter()
            .map(|r| {
                let pts_val: serde_json::Value = r.get("points_json");
                let points = serde_json::from_value(pts_val).unwrap_or_default();
                NodeFanCurveRecord {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    node_id: r.get("node_id"),
                    fan_id: r.get("fan_id"),
                    enabled: r.get("enabled"),
                    points,
                    updated_at: r.get("updated_at"),
                }
            })
            .collect();
        Ok(Json(FanCurvesResponse { curves }))
    } else {
        let guard = state.phase5.mem.read().await;
        let curves = guard
            .fan_curves
            .values()
            .filter(|c| c.workspace_id == sess.workspace.id && c.node_id == node_id)
            .cloned()
            .collect();
        Ok(Json(FanCurvesResponse { curves }))
    }
}

pub async fn upsert_fan_curve(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpsertFanCurveRequest>,
) -> Result<Json<NodeFanCurveRecord>, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    if body.fan_id.trim().is_empty() || body.points.is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "fan_id and at least one curve point are required",
        ));
    }
    let mut points = body.points;
    for p in &mut points {
        p.duty_percent = p.duty_percent.min(100);
    }
    points.sort_by(|a, b| a.temp_c.partial_cmp(&b.temp_c).unwrap_or(std::cmp::Ordering::Equal));
    let fan_id = body.fan_id.trim().to_string();
    let now = Utc::now();
    let rec = NodeFanCurveRecord {
        id: Uuid::new_v4(),
        workspace_id: sess.workspace.id,
        node_id,
        fan_id: fan_id.clone(),
        enabled: body.enabled,
        points: points.clone(),
        updated_at: now,
    };
    if let Some(pool) = &state.phase5.pool {
        let pts_json = serde_json::to_value(&points)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        sqlx::query(
            "INSERT INTO node_fan_curves (id, workspace_id, node_id, fan_id, enabled, points_json, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (node_id, fan_id)
             DO UPDATE SET enabled = EXCLUDED.enabled, points_json = EXCLUDED.points_json, updated_at = EXCLUDED.updated_at",
        )
        .bind(rec.id)
        .bind(rec.workspace_id)
        .bind(rec.node_id)
        .bind(&rec.fan_id)
        .bind(rec.enabled)
        .bind(pts_json)
        .bind(rec.updated_at)
        .execute(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    } else {
        state
            .phase5
            .mem
            .write()
            .await
            .fan_curves
            .insert((node_id, fan_id), rec.clone());
    }
    Ok(Json(rec))
}

pub async fn evaluate_fan_curves(state: &AppState, node_id: Uuid, max_temp_c: f32) {
    let curves = if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "SELECT id, workspace_id, node_id, fan_id, enabled, points_json, updated_at
             FROM node_fan_curves WHERE node_id = $1 AND enabled = TRUE",
        )
        .bind(node_id)
        .fetch_all(pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let pts_val: serde_json::Value = r.get("points_json");
            NodeFanCurveRecord {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                node_id: r.get("node_id"),
                fan_id: r.get("fan_id"),
                enabled: r.get("enabled"),
                points: serde_json::from_value(pts_val).unwrap_or_default(),
                updated_at: r.get("updated_at"),
            }
        })
        .collect::<Vec<_>>()
    } else {
        state
            .phase5
            .mem
            .read()
            .await
            .fan_curves
            .values()
            .filter(|c| c.node_id == node_id && c.enabled)
            .cloned()
            .collect()
    };

    for curve in curves {
        let Some(target_duty) = interpolate_fan_duty(&curve.points, max_temp_c) else {
            continue;
        };
        let should_send = {
            let mut guard = state.phase5.mem.write().await;
            let key = (node_id, curve.fan_id.clone());
            let prev = guard.fan_last_duty.get(&key).copied();
            if prev.is_none_or(|p| p.abs_diff(target_duty) >= 3) {
                guard.fan_last_duty.insert(key, target_duty);
                true
            } else {
                false
            }
        };
        if should_send {
            let _ = state
                .send_to_node(
                    node_id,
                    ServerMessage::FanControl(FanControlCommand {
                        request_id: Uuid::new_v4(),
                        action: FanControlAction::Set {
                            fan_id: curve.fan_id,
                            mode: FanControlMode::Manual,
                            duty_percent: Some(target_duty),
                        },
                    }),
                )
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_fan_curve_linearly_and_clamps() {
        let pts = vec![
            FanCurvePoint { temp_c: 40.0, duty_percent: 30 },
            FanCurvePoint { temp_c: 60.0, duty_percent: 70 },
            FanCurvePoint { temp_c: 80.0, duty_percent: 100 },
        ];
        assert_eq!(interpolate_fan_duty(&pts, 25.0), Some(30));
        assert_eq!(interpolate_fan_duty(&pts, 50.0), Some(50));
        assert_eq!(interpolate_fan_duty(&pts, 70.0), Some(85));
        assert_eq!(interpolate_fan_duty(&pts, 95.0), Some(100));
        assert_eq!(interpolate_fan_duty(&[], 50.0), None);
    }
}
