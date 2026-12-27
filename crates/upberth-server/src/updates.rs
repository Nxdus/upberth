use std::{sync::Arc, time::Duration};

use axum::{
    extract::State,
    http::StatusCode,
    Json,
};
use chrono::{DateTime, FixedOffset, Timelike, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use tracing::{info, warn};
use upberth_protocol::{AgentUpdateCommand, PROTOCOL_VERSION, ServerMessage};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    notifier::send_notification,
    phase4::require_min_role,
    state::{AppState, NodeStatus},
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: bool,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let cleaned = raw.trim().trim_start_matches('v').trim_start_matches('V');
        let (core, pre) = match cleaned.split_once('-') {
            Some((c, p)) => (c, !p.is_empty()),
            None => (cleaned, false),
        };
        let core = core.split_once('+').map(|(c, _)| c).unwrap_or(core);
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            prerelease: pre,
        })
    }

    pub fn is_newer_than(&self, current: &Self) -> bool {
        match (self.major, self.minor, self.patch).cmp(&(current.major, current.minor, current.patch))
        {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => current.prerelease && !self.prerelease,
        }
    }

    pub fn is_major_bump_from(&self, current: &Self) -> bool {
        self.major > current.major
    }
}

pub fn normalize_os_for_asset(os: &str) -> &str {
    match os.to_ascii_lowercase().as_str() {
        "macos" | "darwin" | "osx" => "darwin",
        "windows" | "win32" => "windows",
        "linux" => "linux",
        _ => os,
    }
}

pub fn normalize_arch_for_asset(arch: &str) -> &str {
    match arch.to_ascii_lowercase().as_str() {
        "amd64" | "x86_64" => "x86_64",
        "arm64" | "aarch64" => "aarch64",
        _ => arch,
    }
}

pub fn agent_asset_filename(os: &str, arch: &str) -> String {
    let norm_os = normalize_os_for_asset(os);
    let norm_arch = normalize_arch_for_asset(arch);
    let ext = if norm_os == "windows" { ".exe" } else { "" };
    format!("upberth-agent-{norm_os}-{norm_arch}{ext}")
}

pub fn agent_download_url(
    release_repo: &str,
    release_base_url: Option<&str>,
    version: &str,
    os: &str,
    arch: &str,
) -> String {
    let tag = version.trim().trim_start_matches('v');
    let asset = agent_asset_filename(os, arch);
    if let Some(base) = release_base_url.map(str::trim).filter(|s| !s.is_empty()) {
        format!("{}/v{tag}/{asset}", base.trim_end_matches('/'))
    } else {
        format!(
            "https://github.com/{}/releases/download/v{tag}/{asset}",
            release_repo.trim().trim_matches('/')
        )
    }
}

pub fn checksums_url(
    release_repo: &str,
    release_base_url: Option<&str>,
    version: &str,
) -> String {
    let tag = version.trim().trim_start_matches('v');
    if let Some(base) = release_base_url.map(str::trim).filter(|s| !s.is_empty()) {
        format!("{}/v{tag}/SHA256SUMS.txt", base.trim_end_matches('/'))
    } else {
        format!(
            "https://github.com/{}/releases/download/v{tag}/SHA256SUMS.txt",
            release_repo.trim().trim_matches('/')
        )
    }
}

pub fn parse_sha256sums_for_asset(contents: &str, asset_name: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?.to_ascii_lowercase();
        let file = parts.next()?.trim_start_matches('*').trim_start_matches("./");
        if (file == asset_name || file.ends_with(&format!("/{asset_name}")))
            && hash.len() == 64
            && hex::decode(&hash).is_ok()
        {
            return Some(hash);
        }
    }
    None
}

pub async fn fetch_asset_sha256(
    release_repo: &str,
    release_base_url: Option<&str>,
    version: &str,
    asset_name: &str,
) -> Result<String, String> {
    let url = checksums_url(release_repo, release_base_url, version);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Failed creating HTTP client: {e}"))?;
    let resp = client
        .get(&url)
        .header("User-Agent", format!("upberth-server/{}", env!("CARGO_PKG_VERSION")))
        .send()
        .await
        .map_err(|e| format!("Failed downloading SHA256SUMS.txt from {url}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "SHA256SUMS.txt request failed (HTTP {}) at {url}",
            resp.status()
        ));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Failed reading SHA256SUMS.txt: {e}"))?;
    parse_sha256sums_for_asset(&text, asset_name)
        .ok_or_else(|| format!("Checksum for {asset_name} not found in SHA256SUMS.txt"))
}

pub fn parse_hhmm(raw: &str) -> Option<(u32, u32)> {
    let (h, m) = raw.trim().split_once(':')?;
    let hour = h.parse::<u32>().ok()?;
    let minute = m.parse::<u32>().ok()?;
    if hour < 24 && minute < 60 {
        Some((hour, minute))
    } else {
        None
    }
}

pub fn parse_tz_offset(tz: &str) -> FixedOffset {
    let t = tz.trim();
    if t.eq_ignore_ascii_case("utc") || t.eq_ignore_ascii_case("gmt") || t == "Z" {
        return FixedOffset::east_opt(0).unwrap();
    }
    if t.eq_ignore_ascii_case("Asia/Bangkok") || t.eq_ignore_ascii_case("ICT") {
        return FixedOffset::east_opt(7 * 3600).unwrap();
    }
    if t.eq_ignore_ascii_case("Asia/Tokyo") || t.eq_ignore_ascii_case("JST") {
        return FixedOffset::east_opt(9 * 3600).unwrap();
    }
    if t.eq_ignore_ascii_case("Asia/Singapore") || t.eq_ignore_ascii_case("SGT") {
        return FixedOffset::east_opt(8 * 3600).unwrap();
    }
    if let Some(rest) = t.strip_prefix('+').or_else(|| t.strip_prefix('-')) {
        let sign = if t.starts_with('-') { -1 } else { 1 };
        if let Some((h, m)) = rest.split_once(':') {
            if let (Ok(hh), Ok(mm)) = (h.parse::<i32>(), m.parse::<i32>()) {
                if hh < 24 && mm < 60 {
                    let secs = sign * (hh * 3600 + mm * 60);
                    if let Some(off) = FixedOffset::east_opt(secs) {
                        return off;
                    }
                }
            }
        }
    }
    FixedOffset::east_opt(0).unwrap()
}

pub fn in_maintenance_window(now: DateTime<Utc>, start: &str, end: &str, tz: &str) -> bool {
    let (Some((sh, sm)), Some((eh, em))) = (parse_hhmm(start), parse_hhmm(end)) else {
        return false;
    };
    let offset = parse_tz_offset(tz);
    let local = now.with_timezone(&offset);
    let cur = local.hour() * 60 + local.minute();
    let s = sh * 60 + sm;
    let e = eh * 60 + em;
    if s == e {
        true
    } else if s < e {
        cur >= s && cur < e
    } else {
        // Wraps past midnight (e.g. 23:00 -> 03:00)
        cur >= s || cur < e
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateSettingsRecord {
    pub auto_check_enabled: bool,
    pub auto_update_head: bool,
    pub auto_update_agents: bool,
    pub allow_major_updates: bool,
    pub check_interval_hours: i32,
    pub maintenance_window_start: String,
    pub maintenance_window_end: String,
    pub maintenance_timezone: String,
    pub release_repo: Option<String>,
    pub release_base_url: Option<String>,
    pub image_registry_prefix: Option<String>,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_etag: Option<String>,
    pub latest_version: Option<String>,
    pub latest_release_url: Option<String>,
    pub latest_release_notes: Option<String>,
    pub latest_published_at: Option<DateTime<Utc>>,
    pub latest_assets_json: Option<serde_json::Value>,
    pub last_notified_version: Option<String>,
    pub updated_at: DateTime<Utc>,
}

impl Default for UpdateSettingsRecord {
    fn default() -> Self {
        Self {
            auto_check_enabled: true,
            auto_update_head: false,
            auto_update_agents: false,
            allow_major_updates: false,
            check_interval_hours: 6,
            maintenance_window_start: "03:00".into(),
            maintenance_window_end: "05:00".into(),
            maintenance_timezone: "UTC".into(),
            release_repo: None,
            release_base_url: None,
            image_registry_prefix: None,
            last_checked_at: None,
            last_etag: None,
            latest_version: None,
            latest_release_url: None,
            latest_release_notes: None,
            latest_published_at: None,
            latest_assets_json: None,
            last_notified_version: None,
            updated_at: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateRunRecord {
    pub id: Uuid,
    pub target_type: String,
    pub node_id: Option<Uuid>,
    pub node_name: Option<String>,
    pub previous_version: Option<String>,
    pub target_version: String,
    pub status: String,
    pub triggered_by: String,
    pub actor_user_id: Option<Uuid>,
    pub message: Option<String>,
    pub error: Option<String>,
    pub backup_path: Option<String>,
    pub request_id: Option<Uuid>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdaterSidecarStatus {
    pub configured: bool,
    pub connected: bool,
    pub updater_version: Option<String>,
    pub docker_available: bool,
    pub compose_file_exists: bool,
    pub busy: bool,
    pub last_job: Option<serde_json::Value>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct UpdateStore {
    pg: Option<PgPool>,
    mem_settings: Arc<RwLock<UpdateSettingsRecord>>,
    mem_runs: Arc<RwLock<Vec<UpdateRunRecord>>>,
}

impl UpdateStore {
    pub fn from_pool(pg: Option<PgPool>) -> Self {
        Self {
            pg,
            mem_settings: Arc::new(RwLock::new(UpdateSettingsRecord::default())),
            mem_runs: Arc::new(RwLock::new(Vec::new())),
        }
    }

    pub async fn get_settings(&self) -> Result<UpdateSettingsRecord, String> {
        let Some(pool) = &self.pg else {
            return Ok(self.mem_settings.read().await.clone());
        };
        let row = sqlx::query(
            "SELECT auto_check_enabled, auto_update_head, auto_update_agents, allow_major_updates,
                    check_interval_hours, maintenance_window_start, maintenance_window_end,
                    maintenance_timezone, release_repo, release_base_url, image_registry_prefix,
                    last_checked_at, last_etag, latest_version, latest_release_url,
                    latest_release_notes, latest_published_at, latest_assets_json,
                    last_notified_version, updated_at
             FROM system_update_settings
             WHERE id = 1",
        )
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("DB error loading update settings: {e}"))?;

        let Some(r) = row else {
            return Ok(UpdateSettingsRecord::default());
        };

        Ok(UpdateSettingsRecord {
            auto_check_enabled: r.get("auto_check_enabled"),
            auto_update_head: r.get("auto_update_head"),
            auto_update_agents: r.get("auto_update_agents"),
            allow_major_updates: r.get("allow_major_updates"),
            check_interval_hours: r.get("check_interval_hours"),
            maintenance_window_start: r.get("maintenance_window_start"),
            maintenance_window_end: r.get("maintenance_window_end"),
            maintenance_timezone: r.get("maintenance_timezone"),
            release_repo: r.get("release_repo"),
            release_base_url: r.get("release_base_url"),
            image_registry_prefix: r.get("image_registry_prefix"),
            last_checked_at: r.get("last_checked_at"),
            last_etag: r.get("last_etag"),
            latest_version: r.get("latest_version"),
            latest_release_url: r.get("latest_release_url"),
            latest_release_notes: r.get("latest_release_notes"),
            latest_published_at: r.get("latest_published_at"),
            latest_assets_json: r.get("latest_assets_json"),
            last_notified_version: r.get("last_notified_version"),
            updated_at: r.get("updated_at"),
        })
    }

    pub async fn save_policy(&self, updated: &UpdateSettingsRecord) -> Result<UpdateSettingsRecord, String> {
        let Some(pool) = &self.pg else {
            let mut guard = self.mem_settings.write().await;
            guard.auto_check_enabled = updated.auto_check_enabled;
            guard.auto_update_head = updated.auto_update_head;
            guard.auto_update_agents = updated.auto_update_agents;
            guard.allow_major_updates = updated.allow_major_updates;
            guard.check_interval_hours = updated.check_interval_hours;
            guard.maintenance_window_start = updated.maintenance_window_start.clone();
            guard.maintenance_window_end = updated.maintenance_window_end.clone();
            guard.maintenance_timezone = updated.maintenance_timezone.clone();
            guard.release_repo = updated.release_repo.clone();
            guard.release_base_url = updated.release_base_url.clone();
            guard.image_registry_prefix = updated.image_registry_prefix.clone();
            guard.updated_at = Utc::now();
            return Ok(guard.clone());
        };
        sqlx::query(
            "INSERT INTO system_update_settings (
                id, auto_check_enabled, auto_update_head, auto_update_agents, allow_major_updates,
                check_interval_hours, maintenance_window_start, maintenance_window_end,
                maintenance_timezone, release_repo, release_base_url, image_registry_prefix, updated_at
             ) VALUES (1, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, now())
             ON CONFLICT (id) DO UPDATE SET
                auto_check_enabled = EXCLUDED.auto_check_enabled,
                auto_update_head = EXCLUDED.auto_update_head,
                auto_update_agents = EXCLUDED.auto_update_agents,
                allow_major_updates = EXCLUDED.allow_major_updates,
                check_interval_hours = EXCLUDED.check_interval_hours,
                maintenance_window_start = EXCLUDED.maintenance_window_start,
                maintenance_window_end = EXCLUDED.maintenance_window_end,
                maintenance_timezone = EXCLUDED.maintenance_timezone,
                release_repo = EXCLUDED.release_repo,
                release_base_url = EXCLUDED.release_base_url,
                image_registry_prefix = EXCLUDED.image_registry_prefix,
                updated_at = now()",
        )
        .bind(updated.auto_check_enabled)
        .bind(updated.auto_update_head)
        .bind(updated.auto_update_agents)
        .bind(updated.allow_major_updates)
        .bind(updated.check_interval_hours)
        .bind(&updated.maintenance_window_start)
        .bind(&updated.maintenance_window_end)
        .bind(&updated.maintenance_timezone)
        .bind(&updated.release_repo)
        .bind(&updated.release_base_url)
        .bind(&updated.image_registry_prefix)
        .execute(pool)
        .await
        .map_err(|e| format!("DB error saving update policy: {e}"))?;
        self.get_settings().await
    }

    pub async fn save_release_check(
        &self,
        etag: Option<String>,
        latest_version: Option<String>,
        release_url: Option<String>,
        release_notes: Option<String>,
        published_at: Option<DateTime<Utc>>,
        assets_json: Option<serde_json::Value>,
    ) -> Result<(), String> {
        let now = Utc::now();
        let Some(pool) = &self.pg else {
            let mut guard = self.mem_settings.write().await;
            guard.last_checked_at = Some(now);
            if etag.is_some() {
                guard.last_etag = etag;
            }
            if latest_version.is_some() {
                guard.latest_version = latest_version;
                guard.latest_release_url = release_url;
                guard.latest_release_notes = release_notes;
                guard.latest_published_at = published_at;
                guard.latest_assets_json = assets_json;
            }
            guard.updated_at = now;
            return Ok(());
        };
        if let Some(ver) = latest_version {
            sqlx::query(
                "INSERT INTO system_update_settings (
                    id, last_checked_at, last_etag, latest_version, latest_release_url,
                    latest_release_notes, latest_published_at, latest_assets_json, updated_at
                 ) VALUES (1, now(), $1, $2, $3, $4, $5, $6, now())
                 ON CONFLICT (id) DO UPDATE SET
                    last_checked_at = now(),
                    last_etag = COALESCE(EXCLUDED.last_etag, system_update_settings.last_etag),
                    latest_version = EXCLUDED.latest_version,
                    latest_release_url = EXCLUDED.latest_release_url,
                    latest_release_notes = EXCLUDED.latest_release_notes,
                    latest_published_at = EXCLUDED.latest_published_at,
                    latest_assets_json = EXCLUDED.latest_assets_json,
                    updated_at = now()",
            )
            .bind(&etag)
            .bind(&ver)
            .bind(&release_url)
            .bind(&release_notes)
            .bind(published_at)
            .bind(&assets_json)
            .execute(pool)
            .await
            .map_err(|e| format!("DB error saving release check: {e}"))?;
        } else {
            sqlx::query(
                "UPDATE system_update_settings SET last_checked_at = now(), updated_at = now() WHERE id = 1",
            )
            .execute(pool)
            .await
            .map_err(|e| format!("DB error updating last_checked_at: {e}"))?;
        }
        Ok(())
    }

    pub async fn mark_notified_version(&self, version: &str) -> Result<(), String> {
        let Some(pool) = &self.pg else {
            self.mem_settings.write().await.last_notified_version = Some(version.to_string());
            return Ok(());
        };
        sqlx::query(
            "UPDATE system_update_settings SET last_notified_version = $1, updated_at = now() WHERE id = 1",
        )
        .bind(version)
        .execute(pool)
        .await
        .map_err(|e| format!("DB error updating last_notified_version: {e}"))?;
        Ok(())
    }

    pub async fn create_run(&self, run: &UpdateRunRecord) -> Result<(), String> {
        let Some(pool) = &self.pg else {
            let mut guard = self.mem_runs.write().await;
            guard.insert(0, run.clone());
            guard.truncate(100);
            return Ok(());
        };
        sqlx::query(
            "INSERT INTO system_update_runs (
                id, target_type, node_id, node_name, previous_version, target_version,
                status, triggered_by, actor_user_id, message, error, backup_path,
                request_id, started_at, finished_at
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)",
        )
        .bind(run.id)
        .bind(&run.target_type)
        .bind(run.node_id)
        .bind(&run.node_name)
        .bind(&run.previous_version)
        .bind(&run.target_version)
        .bind(&run.status)
        .bind(&run.triggered_by)
        .bind(run.actor_user_id)
        .bind(&run.message)
        .bind(&run.error)
        .bind(&run.backup_path)
        .bind(run.request_id)
        .bind(run.started_at)
        .bind(run.finished_at)
        .execute(pool)
        .await
        .map_err(|e| format!("DB error creating update run: {e}"))?;
        Ok(())
    }

    pub async fn finish_run_by_id(
        &self,
        id: Uuid,
        status: &str,
        message: Option<&str>,
        error: Option<&str>,
        backup_path: Option<&str>,
    ) -> Result<(), String> {
        let now = Utc::now();
        let Some(pool) = &self.pg else {
            let mut guard = self.mem_runs.write().await;
            if let Some(r) = guard.iter_mut().find(|r| r.id == id) {
                r.status = status.to_string();
                if let Some(m) = message {
                    r.message = Some(m.to_string());
                }
                if let Some(e) = error {
                    r.error = Some(e.to_string());
                }
                if let Some(b) = backup_path {
                    r.backup_path = Some(b.to_string());
                }
                r.finished_at = Some(now);
            }
            return Ok(());
        };
        sqlx::query(
            "UPDATE system_update_runs
             SET status = $2,
                 message = COALESCE($3, message),
                 error = COALESCE($4, error),
                 backup_path = COALESCE($5, backup_path),
                 finished_at = $6
             WHERE id = $1",
        )
        .bind(id)
        .bind(status)
        .bind(message)
        .bind(error)
        .bind(backup_path)
        .bind(now)
        .execute(pool)
        .await
        .map_err(|e| format!("DB error finishing update run: {e}"))?;
        Ok(())
    }

    pub async fn finish_run_by_request_id(
        &self,
        request_id: Uuid,
        status: &str,
        message: Option<&str>,
        error: Option<&str>,
    ) -> Result<(), String> {
        let now = Utc::now();
        let Some(pool) = &self.pg else {
            let mut guard = self.mem_runs.write().await;
            if let Some(r) = guard.iter_mut().find(|r| r.request_id == Some(request_id)) {
                r.status = status.to_string();
                if let Some(m) = message {
                    r.message = Some(m.to_string());
                }
                if let Some(e) = error {
                    r.error = Some(e.to_string());
                }
                r.finished_at = Some(now);
            }
            return Ok(());
        };
        sqlx::query(
            "UPDATE system_update_runs
             SET status = $2,
                 message = COALESCE($3, message),
                 error = COALESCE($4, error),
                 finished_at = $5
             WHERE request_id = $1",
        )
        .bind(request_id)
        .bind(status)
        .bind(message)
        .bind(error)
        .bind(now)
        .execute(pool)
        .await
        .map_err(|e| format!("DB error finishing update run by request_id: {e}"))?;
        Ok(())
    }

    pub async fn list_runs(&self, limit: i64) -> Result<Vec<UpdateRunRecord>, String> {
        let clamped = limit.clamp(1, 100);
        let Some(pool) = &self.pg else {
            return Ok(self
                .mem_runs
                .read()
                .await
                .iter()
                .take(clamped as usize)
                .cloned()
                .collect());
        };
        let rows = sqlx::query(
            "SELECT id, target_type, node_id, node_name, previous_version, target_version,
                    status, triggered_by, actor_user_id, message, error, backup_path,
                    request_id, started_at, finished_at
             FROM system_update_runs
             ORDER BY started_at DESC
             LIMIT $1",
        )
        .bind(clamped)
        .fetch_all(pool)
        .await
        .map_err(|e| format!("DB error listing update runs: {e}"))?;

        Ok(rows
            .into_iter()
            .map(|r| UpdateRunRecord {
                id: r.get("id"),
                target_type: r.get("target_type"),
                node_id: r.get("node_id"),
                node_name: r.get("node_name"),
                previous_version: r.get("previous_version"),
                target_version: r.get("target_version"),
                status: r.get("status"),
                triggered_by: r.get("triggered_by"),
                actor_user_id: r.get("actor_user_id"),
                message: r.get("message"),
                error: r.get("error"),
                backup_path: r.get("backup_path"),
                request_id: r.get("request_id"),
                started_at: r.get("started_at"),
                finished_at: r.get("finished_at"),
            })
            .collect())
    }
}

pub async fn effective_release_repo(state: &AppState, settings: &UpdateSettingsRecord) -> String {
    settings
        .release_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&state.config.release_repo)
        .to_string()
}

pub fn effective_release_base_url(state: &AppState, settings: &UpdateSettingsRecord) -> Option<String> {
    settings
        .release_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| state.config.agent_release_base_url.clone())
}

pub fn effective_image_prefix(state: &AppState, settings: &UpdateSettingsRecord) -> String {
    if let Some(prefix) = settings
        .image_registry_prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return prefix.trim_end_matches('/').to_string();
    }
    let repo = settings
        .release_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&state.config.release_repo);
    let owner = repo.split('/').next().unwrap_or("nxdus").to_ascii_lowercase();
    format!("ghcr.io/{owner}")
}

pub fn compute_update_available(current: &str, latest: Option<&str>) -> bool {
    let Some(latest_raw) = latest.filter(|s| !s.trim().is_empty()) else {
        return false;
    };
    match (SemVer::parse(current), SemVer::parse(latest_raw)) {
        (Some(cur), Some(lat)) => lat.is_newer_than(&cur),
        _ => latest_raw.trim_start_matches('v') != current.trim_start_matches('v'),
    }
}

pub async fn notify_all_workspaces(state: &AppState, title: &str, message: &str) {
    let workspace_ids: Vec<Uuid> = if let Some(pool) = state.repo.pg_pool() {
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM workspaces")
            .fetch_all(&pool)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    for ws_id in workspace_ids {
        let Ok(channels) = state.ops.list_notification_channels(ws_id).await else {
            continue;
        };
        for ch in channels.into_iter().filter(|c| c.public.enabled) {
            let url_aad = format!("{}:{}:notif_url", ws_id, ch.public.id);
            let Ok(url) = state.secrets.decrypt(
                &ch.target_url.ciphertext,
                &ch.target_url.nonce,
                &url_aad,
            ) else {
                continue;
            };
            let secret = ch.signing_secret.and_then(|s| {
                let aad = format!("{}:{}:notif_secret", ws_id, ch.public.id);
                state.secrets.decrypt(&s.ciphertext, &s.nonce, &aad).ok()
            });
            let _ = send_notification(&ch.public.kind, &url, secret.as_deref(), title, message).await;
        }
    }
}

pub async fn check_latest_release(state: &AppState, force: bool) -> Result<UpdateSettingsRecord, String> {
    let settings = state.updates.get_settings().await?;
    let repo = effective_release_repo(state, &settings).await;
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Failed creating HTTP client: {e}"))?;

    let mut req = client
        .get(&api_url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", format!("upberth-server/{}", env!("CARGO_PKG_VERSION")));

    if !force {
        if let Some(etag) = settings.last_etag.as_deref().filter(|s| !s.is_empty()) {
            req = req.header("If-None-Match", etag);
        }
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("GitHub release check failed: {e}"))?;

    if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
        state
            .updates
            .save_release_check(None, None, None, None, None, None)
            .await?;
        return state.updates.get_settings().await;
    }

    if !resp.status().is_success() {
        return Err(format!(
            "GitHub release check returned HTTP {} for {repo}",
            resp.status()
        ));
    }

    let etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(String::from);

    let payload: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub release JSON: {e}"))?;

    let tag_name = payload
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "GitHub release missing tag_name".to_string())?;
    let version = tag_name.trim().trim_start_matches('v').to_string();
    let html_url = payload
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(String::from);
    let body = payload
        .get("body")
        .and_then(|v| v.as_str())
        .map(String::from);
    let published_at = payload
        .get("published_at")
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc));
    let assets = payload.get("assets").cloned();

    state
        .updates
        .save_release_check(
            etag,
            Some(version.clone()),
            html_url.clone(),
            body,
            published_at,
            assets,
        )
        .await?;

    let current_ver = env!("CARGO_PKG_VERSION");
    if compute_update_available(current_ver, Some(&version))
        && settings.last_notified_version.as_deref() != Some(version.as_str())
    {
        let _ = state.updates.mark_notified_version(&version).await;
        let url_hint = html_url
            .map(|u| format!("\nRelease: {u}"))
            .unwrap_or_default();
        notify_all_workspaces(
            state,
            &format!("Update available: v{version}"),
            &format!("Upberth v{version} is available (running v{current_ver}).{url_hint}"),
        )
        .await;
    }

    state.updates.get_settings().await
}

pub async fn query_updater_sidecar(state: &AppState) -> UpdaterSidecarStatus {
    let Some(base_url) = state.config.updater_url.as_deref() else {
        return UpdaterSidecarStatus {
            configured: false,
            connected: false,
            updater_version: None,
            docker_available: false,
            compose_file_exists: false,
            busy: false,
            last_job: None,
            error: Some("UPBERTH_UPDATER_URL is not configured".into()),
        };
    };
    let Some(token) = state.config.updater_token.as_deref() else {
        return UpdaterSidecarStatus {
            configured: false,
            connected: false,
            updater_version: None,
            docker_available: false,
            compose_file_exists: false,
            busy: false,
            last_job: None,
            error: Some("UPBERTH_UPDATER_TOKEN is not configured".into()),
        };
    };

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return UpdaterSidecarStatus {
                configured: true,
                connected: false,
                updater_version: None,
                docker_available: false,
                compose_file_exists: false,
                busy: false,
                last_job: None,
                error: Some(e.to_string()),
            };
        }
    };

    let url = format!("{}/v1/status", base_url.trim_end_matches('/'));
    match client
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let body = resp.json::<serde_json::Value>().await.unwrap_or_default();
            UpdaterSidecarStatus {
                configured: true,
                connected: true,
                updater_version: body
                    .get("updater_version")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                docker_available: body
                    .get("docker_available")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                compose_file_exists: body
                    .get("compose_file_exists")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                busy: body.get("busy").and_then(|v| v.as_bool()).unwrap_or(false),
                last_job: body.get("last_job").cloned().filter(|v| !v.is_null()),
                error: None,
            }
        }
        Ok(resp) => UpdaterSidecarStatus {
            configured: true,
            connected: false,
            updater_version: None,
            docker_available: false,
            compose_file_exists: false,
            busy: false,
            last_job: None,
            error: Some(format!("Updater returned HTTP {}", resp.status())),
        },
        Err(e) => UpdaterSidecarStatus {
            configured: true,
            connected: false,
            updater_version: None,
            docker_available: false,
            compose_file_exists: false,
            busy: false,
            last_job: None,
            error: Some(format!("Updater unreachable: {e}")),
        },
    }
}

pub async fn trigger_head_update_internal(
    state: &AppState,
    target_version: String,
    triggered_by: &str,
    actor_user_id: Option<Uuid>,
    skip_backup: bool,
) -> Result<UpdateRunRecord, (StatusCode, String)> {
    let base_url = state.config.updater_url.as_deref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "Head updater sidecar is not configured (set UPBERTH_UPDATER_URL and UPBERTH_UPDATER_TOKEN)".into(),
        )
    })?;
    let token = state.config.updater_token.as_deref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "UPBERTH_UPDATER_TOKEN is not configured".into(),
        )
    })?;

    let settings = state
        .updates
        .get_settings()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let image_prefix = effective_image_prefix(state, &settings);
    let server_image_repo = format!("{image_prefix}/upberth-server");
    let web_image_repo = format!("{image_prefix}/upberth-web");
    let target_clean = target_version.trim().trim_start_matches('v').to_string();
    let prev = env!("CARGO_PKG_VERSION").to_string();

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let resp = client
        .post(format!("{}/v1/update", base_url.trim_end_matches('/')))
        .header("Authorization", format!("Bearer {token}"))
        .json(&serde_json::json!({
            "target_version": target_clean,
            "previous_version": prev,
            "server_image_repo": server_image_repo,
            "web_image_repo": web_image_repo,
            "skip_backup": skip_backup,
        }))
        .send()
        .await
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, format!("Failed contacting updater sidecar: {e}")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err((
            StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
            format!("Updater rejected request ({status}): {text}"),
        ));
    }

    let job_json: serde_json::Value = resp.json().await.unwrap_or_default();
    let job_id = job_json
        .get("job_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());

    let run = UpdateRunRecord {
        id: Uuid::new_v4(),
        target_type: "head".into(),
        node_id: None,
        node_name: Some("Head (Control Plane + Web)".into()),
        previous_version: Some(prev.clone()),
        target_version: target_clean.clone(),
        status: "running".into(),
        triggered_by: triggered_by.into(),
        actor_user_id,
        message: Some("Dispatched to upberth-updater sidecar".into()),
        error: None,
        backup_path: None,
        request_id: job_id,
        started_at: Utc::now(),
        finished_at: None,
    };
    let _ = state.updates.create_run(&run).await;

    notify_all_workspaces(
        state,
        &format!("Head update started: v{target_clean}"),
        &format!("Updating Upberth Head from v{prev} to v{target_clean} ({triggered_by})."),
    )
    .await;

    Ok(run)
}

#[derive(Debug, Clone)]
pub struct DispatchAgentUpdateParams {
    pub node_id: Uuid,
    pub target_version: String,
    pub download_url_override: Option<String>,
    pub sha256_override: Option<String>,
    pub restart: bool,
    pub triggered_by: String,
    pub actor_user_id: Option<Uuid>,
}

pub async fn dispatch_agent_update_internal(
    state: &AppState,
    params: DispatchAgentUpdateParams,
) -> Result<UpdateRunRecord, (StatusCode, String)> {
    let DispatchAgentUpdateParams {
        node_id,
        target_version,
        download_url_override,
        sha256_override,
        restart,
        triggered_by,
        actor_user_id,
    } = params;
    let node = state
        .nodes
        .read()
        .await
        .get(&node_id)
        .cloned()
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Connected node not found".into()))?;

    let settings = state
        .updates
        .get_settings()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let release_repo = effective_release_repo(state, &settings).await;
    let release_base = effective_release_base_url(state, &settings);
    let image_prefix = effective_image_prefix(state, &settings);
    let target_clean = target_version.trim().trim_start_matches('v').to_string();

    let runtime_mode = node
        .runtime_mode
        .clone()
        .unwrap_or_else(|| "binary".into());
    let is_docker = runtime_mode == "docker";

    let download_url = match download_url_override
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
    {
        Some(u) => u,
        None => agent_download_url(
            &release_repo,
            release_base.as_deref(),
            &target_clean,
            &node.os,
            &node.arch,
        ),
    };

    if !download_url.starts_with("https://") && !download_url.starts_with("http://") {
        return Err((
            StatusCode::BAD_REQUEST,
            "download_url must start with http:// or https://".into(),
        ));
    }

    let sha256 = if is_docker {
        sha256_override.filter(|s| !s.trim().is_empty())
    } else if let Some(provided) = sha256_override.filter(|s| !s.trim().is_empty()) {
        Some(provided)
    } else {
        let asset_name = agent_asset_filename(&node.os, &node.arch);
        Some(
            fetch_asset_sha256(&release_repo, release_base.as_deref(), &target_clean, &asset_name)
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, format!("SHA-256 verification required: {e}")))?,
        )
    };

    let image_ref = format!("{image_prefix}/upberth-agent:{target_clean}");
    let request_id = Uuid::new_v4();

    let cmd = ServerMessage::UpdateAgent(AgentUpdateCommand {
        request_id,
        target_version: target_clean.clone(),
        download_url: download_url.clone(),
        sha256,
        restart,
        image_ref: Some(image_ref),
        mode: Some(runtime_mode.clone()),
        require_sha256: !is_docker,
    });

    state
        .send_to_node(node_id, cmd)
        .await
        .map_err(|e| (StatusCode::SERVICE_UNAVAILABLE, e))?;

    let run = UpdateRunRecord {
        id: Uuid::new_v4(),
        target_type: "agent".into(),
        node_id: Some(node_id),
        node_name: Some(node.node_name.clone()),
        previous_version: Some(node.agent_version.clone()),
        target_version: target_clean,
        status: "running".into(),
        triggered_by,
        actor_user_id,
        message: Some(format!("Dispatched ({runtime_mode}) to {}", node.node_name)),
        error: None,
        backup_path: None,
        request_id: Some(request_id),
        started_at: Utc::now(),
        finished_at: None,
    };
    let _ = state.updates.create_run(&run).await;
    Ok(run)
}

pub fn spawn_rolling_agent_updates(
    state: AppState,
    node_ids: Vec<Uuid>,
    target_version: String,
    triggered_by: String,
    actor_user_id: Option<Uuid>,
) {
    tokio::spawn(async move {
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        for node_id in node_ids {
            let run = match dispatch_agent_update_internal(
                &state,
                DispatchAgentUpdateParams {
                    node_id,
                    target_version: target_version.clone(),
                    download_url_override: None,
                    sha256_override: None,
                    restart: true,
                    triggered_by: triggered_by.clone(),
                    actor_user_id,
                },
            )
            .await
            {
                Ok(r) => r,
                Err((_, err)) => {
                    failed += 1;
                    warn!(%node_id, error = %err, "Rolling agent update dispatch failed");
                    continue;
                }
            };

            if let Some(req_id) = run.request_id {
                let rx = state.register_pending_agent_update(req_id).await;
                match tokio::time::timeout(Duration::from_secs(180), rx).await {
                    Ok(Ok(res)) if res.success => {
                        succeeded += 1;
                    }
                    Ok(Ok(_)) | Ok(Err(_)) | Err(_) => {
                        failed += 1;
                    }
                }
            }
            // Brief gap between nodes so workloads and control plane stay steady.
            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        if succeeded + failed > 0 {
            notify_all_workspaces(
                &state,
                &format!("Agent rolling update finished (v{target_version})"),
                &format!("Succeeded: {succeeded}, Failed: {failed}"),
            )
            .await;
        }
    });
}

// ---------- HTTP Handlers ----------

pub async fn get_system_updates(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    let settings = state
        .updates
        .get_settings()
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let update_available =
        compute_update_available(&current_version, settings.latest_version.as_deref());
    let is_admin = matches!(sess.workspace.role.as_str(), "owner" | "admin");

    let nodes = state.list_nodes().await;
    let target_for_agents = settings
        .latest_version
        .as_deref()
        .filter(|_| update_available)
        .unwrap_or(&current_version);
    let outdated_agents = nodes
        .iter()
        .filter(|n| n.agent_version != target_for_agents)
        .count();

    if !is_admin {
        return Ok(Json(serde_json::json!({
            "server_version": current_version,
            "latest_version": settings.latest_version,
            "update_available": update_available,
            "outdated_agents": outdated_agents,
            "can_manage": false,
        })));
    }

    let updater = query_updater_sidecar(&state).await;
    // Sync last finished updater job into history if still marked running.
    if let Some(last_job) = &updater.last_job {
        if let (Some(job_id_str), Some(status)) = (
            last_job.get("job_id").and_then(|v| v.as_str()),
            last_job.get("status").and_then(|v| v.as_str()),
        ) {
            if status != "running" {
                if let Ok(job_id) = Uuid::parse_str(job_id_str) {
                    let msg = last_job.get("message").and_then(|v| v.as_str());
                    let err = last_job.get("error").and_then(|v| v.as_str());
                    let _ = state
                        .updates
                        .finish_run_by_request_id(job_id, status, msg, err)
                        .await;
                    state.emit_event("system_updates", None, None, Some(job_id));
                }
            }
        }
    }

    let history = state
        .updates
        .list_runs(30)
        .await
        .unwrap_or_default();
    let repo = effective_release_repo(&state, &settings).await;
    let image_prefix = effective_image_prefix(&state, &settings);

    let agents: Vec<serde_json::Value> = nodes
        .into_iter()
        .map(|n| {
            serde_json::json!({
                "node_id": n.node_id,
                "node_name": n.node_name,
                "agent_version": n.agent_version,
                "os": n.os,
                "arch": n.arch,
                "runtime_mode": n.runtime_mode.unwrap_or_else(|| "binary".into()),
                "status": n.status,
                "update_available": compute_update_available(&n.agent_version, Some(target_for_agents)),
            })
        })
        .collect();

    Ok(Json(serde_json::json!({
        "server_version": current_version,
        "protocol_version": PROTOCOL_VERSION,
        "latest_version": settings.latest_version,
        "latest_release_url": settings.latest_release_url,
        "latest_release_notes": settings.latest_release_notes,
        "latest_published_at": settings.latest_published_at,
        "last_checked_at": settings.last_checked_at,
        "update_available": update_available,
        "outdated_agents": outdated_agents,
        "can_manage": true,
        "effective_release_repo": repo,
        "effective_image_prefix": image_prefix,
        "updater": updater,
        "settings": {
            "auto_check_enabled": settings.auto_check_enabled,
            "auto_update_head": settings.auto_update_head,
            "auto_update_agents": settings.auto_update_agents,
            "allow_major_updates": settings.allow_major_updates,
            "check_interval_hours": settings.check_interval_hours,
            "maintenance_window_start": settings.maintenance_window_start,
            "maintenance_window_end": settings.maintenance_window_end,
            "maintenance_timezone": settings.maintenance_timezone,
            "release_repo": settings.release_repo,
            "release_base_url": settings.release_base_url,
            "image_registry_prefix": settings.image_registry_prefix,
        },
        "agents": agents,
        "history": history,
    })))
}

pub async fn post_check_updates(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    require_min_role(&sess, "admin")?;
    let settings = check_latest_release(&state, true)
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, e))?;
    let current_version = env!("CARGO_PKG_VERSION");
    let update_available =
        compute_update_available(current_version, settings.latest_version.as_deref());
    Ok(Json(serde_json::json!({
        "server_version": current_version,
        "latest_version": settings.latest_version,
        "latest_release_url": settings.latest_release_url,
        "latest_release_notes": settings.latest_release_notes,
        "latest_published_at": settings.latest_published_at,
        "last_checked_at": settings.last_checked_at,
        "update_available": update_available,
    })))
}

#[derive(Debug, Deserialize)]
pub struct UpdatePolicyRequest {
    pub auto_check_enabled: Option<bool>,
    pub auto_update_head: Option<bool>,
    pub auto_update_agents: Option<bool>,
    pub allow_major_updates: Option<bool>,
    pub check_interval_hours: Option<i32>,
    pub maintenance_window_start: Option<String>,
    pub maintenance_window_end: Option<String>,
    pub maintenance_timezone: Option<String>,
    pub release_repo: Option<String>,
    pub release_base_url: Option<String>,
    pub image_registry_prefix: Option<String>,
}

pub async fn put_update_settings(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<UpdatePolicyRequest>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    require_min_role(&sess, "admin")?;
    let mut settings = state
        .updates
        .get_settings()
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Some(v) = body.auto_check_enabled {
        settings.auto_check_enabled = v;
    }
    if let Some(v) = body.auto_update_head {
        settings.auto_update_head = v;
    }
    if let Some(v) = body.auto_update_agents {
        settings.auto_update_agents = v;
    }
    if let Some(v) = body.allow_major_updates {
        settings.allow_major_updates = v;
    }
    if let Some(v) = body.check_interval_hours {
        settings.check_interval_hours = v.clamp(1, 168);
    }
    if let Some(v) = body.maintenance_window_start {
        if parse_hhmm(&v).is_none() {
            return Err(err_json(StatusCode::BAD_REQUEST, "maintenance_window_start must be HH:MM"));
        }
        settings.maintenance_window_start = v.trim().to_string();
    }
    if let Some(v) = body.maintenance_window_end {
        if parse_hhmm(&v).is_none() {
            return Err(err_json(StatusCode::BAD_REQUEST, "maintenance_window_end must be HH:MM"));
        }
        settings.maintenance_window_end = v.trim().to_string();
    }
    if let Some(v) = body.maintenance_timezone {
        settings.maintenance_timezone = v.trim().to_string();
    }
    if let Some(v) = body.release_repo {
        let trimmed = v.trim().to_string();
        settings.release_repo = if trimmed.is_empty() { None } else { Some(trimmed) };
    }
    if let Some(v) = body.release_base_url {
        let trimmed = v.trim().to_string();
        if !trimmed.is_empty() && !trimmed.starts_with("https://") && !trimmed.starts_with("http://")
        {
            return Err(err_json(StatusCode::BAD_REQUEST, "release_base_url must start with http:// or https://"));
        }
        settings.release_base_url = if trimmed.is_empty() { None } else { Some(trimmed) };
    }
    if let Some(v) = body.image_registry_prefix {
        let trimmed = v.trim().to_string();
        settings.image_registry_prefix = if trimmed.is_empty() { None } else { Some(trimmed) };
    }

    let saved = state
        .updates
        .save_policy(&settings)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "system.update_settings_updated",
            "system",
            "updates".to_string(),
            serde_json::json!({
                "auto_check_enabled": saved.auto_check_enabled,
                "auto_update_head": saved.auto_update_head,
                "auto_update_agents": saved.auto_update_agents,
                "allow_major_updates": saved.allow_major_updates,
                "check_interval_hours": saved.check_interval_hours,
                "maintenance_window": format!("{}-{} {}", saved.maintenance_window_start, saved.maintenance_window_end, saved.maintenance_timezone),
            }),
        )
        .await;

    Ok(Json(serde_json::json!({
        "auto_check_enabled": saved.auto_check_enabled,
        "auto_update_head": saved.auto_update_head,
        "auto_update_agents": saved.auto_update_agents,
        "allow_major_updates": saved.allow_major_updates,
        "check_interval_hours": saved.check_interval_hours,
        "maintenance_window_start": saved.maintenance_window_start,
        "maintenance_window_end": saved.maintenance_window_end,
        "maintenance_timezone": saved.maintenance_timezone,
        "release_repo": saved.release_repo,
        "release_base_url": saved.release_base_url,
        "image_registry_prefix": saved.image_registry_prefix,
    })))
}

#[derive(Debug, Deserialize, Default)]
pub struct TriggerUpdateRequest {
    pub target_version: Option<String>,
    pub skip_backup: Option<bool>,
}

pub async fn post_update_head(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    body: Option<Json<TriggerUpdateRequest>>,
) -> Result<(StatusCode, Json<UpdateRunRecord>), ApiErr> {
    require_min_role(&sess, "admin")?;
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let settings = state
        .updates
        .get_settings()
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let target = req
        .target_version
        .map(|s| s.trim().trim_start_matches('v').to_string())
        .filter(|s| !s.is_empty())
        .or(settings.latest_version)
        .ok_or_else(|| {
            err_json(
                StatusCode::BAD_REQUEST,
                "No target_version provided and no cached release found. Check for updates first.",
            )
        })?;

    let run = trigger_head_update_internal(
        &state,
        target.clone(),
        "manual",
        Some(sess.user.id),
        req.skip_backup.unwrap_or(false),
    )
    .await
    .map_err(|(code, msg)| err_json(code, msg))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "system.head_update_dispatched",
            "system",
            "head".to_string(),
            serde_json::json!({
                "run_id": run.id,
                "target_version": target,
            }),
        )
        .await;

    Ok((StatusCode::ACCEPTED, Json(run)))
}

pub async fn post_update_agents_rolling(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    body: Option<Json<TriggerUpdateRequest>>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiErr> {
    require_min_role(&sess, "admin")?;
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let target = req
        .target_version
        .map(|s| s.trim().trim_start_matches('v').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());

    let nodes = state.list_nodes().await;
    let node_ids: Vec<Uuid> = nodes
        .into_iter()
        .filter(|n| n.status == NodeStatus::Online && n.agent_version != target)
        .map(|n| n.node_id)
        .collect();

    if node_ids.is_empty() {
        return Ok((
            StatusCode::OK,
            Json(serde_json::json!({
                "dispatched": 0,
                "target_version": target,
                "message": "All online agents are already on the target version",
            })),
        ));
    }

    let count = node_ids.len();
    spawn_rolling_agent_updates(
        state.clone(),
        node_ids.clone(),
        target.clone(),
        "manual".into(),
        Some(sess.user.id),
    );

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "system.agents_rolling_update_dispatched",
            "system",
            "agents".to_string(),
            serde_json::json!({
                "count": count,
                "node_ids": node_ids,
                "target_version": target,
            }),
        )
        .await;

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "dispatched": count,
            "node_ids": node_ids,
            "target_version": target,
        })),
    ))
}

pub async fn get_update_history(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Vec<UpdateRunRecord>>, ApiErr> {
    require_min_role(&sess, "admin")?;
    let runs = state
        .updates
        .list_runs(50)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(runs))
}

// ---------- Background Scheduler ----------

pub fn spawn_update_scheduler(state: AppState) {
    tokio::spawn(async move {
        // Initial short delay so server finishes booting before first check.
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut ticker = tokio::time::interval(Duration::from_secs(300));
        loop {
            ticker.tick().await;
            let Ok(settings) = state.updates.get_settings().await else {
                continue;
            };

            if settings.auto_check_enabled {
                let interval = chrono::Duration::hours(settings.check_interval_hours.max(1) as i64);
                let due = settings
                    .last_checked_at
                    .map(|t| Utc::now() - t >= interval)
                    .unwrap_or(true);
                if due {
                    match check_latest_release(&state, false).await {
                        Ok(updated) => {
                            info!(latest = ?updated.latest_version, "Scheduled update check completed");
                        }
                        Err(err) => {
                            warn!(error = %err, "Scheduled update check failed");
                        }
                    }
                }
            }

            // Re-read settings after potential check
            let Ok(settings) = state.updates.get_settings().await else {
                continue;
            };
            if !settings.auto_update_head && !settings.auto_update_agents {
                continue;
            }
            if !in_maintenance_window(
                Utc::now(),
                &settings.maintenance_window_start,
                &settings.maintenance_window_end,
                &settings.maintenance_timezone,
            ) {
                continue;
            }

            let Some(latest_ver) = settings.latest_version.clone() else {
                continue;
            };
            let current_ver = env!("CARGO_PKG_VERSION");
            let head_outdated = compute_update_available(current_ver, Some(&latest_ver));

            let allowed_bump = match (SemVer::parse(current_ver), SemVer::parse(&latest_ver)) {
                (Some(cur), Some(lat)) => settings.allow_major_updates || !lat.is_major_bump_from(&cur),
                _ => false,
            };

            if settings.auto_update_head && head_outdated && allowed_bump {
                let updater = query_updater_sidecar(&state).await;
                if updater.connected && !updater.busy {
                    info!(from = %current_ver, to = %latest_ver, "Triggering scheduled Head auto-update");
                    if let Err((_, err)) =
                        trigger_head_update_internal(&state, latest_ver, "auto", None, false).await
                    {
                        warn!(error = %err, "Scheduled Head auto-update failed to dispatch");
                    }
                }
                // Wait until Head is updated before auto-updating agents.
                continue;
            }

            if settings.auto_update_agents && !head_outdated {
                let nodes = state.list_nodes().await;
                let outdated_ids: Vec<Uuid> = nodes
                    .into_iter()
                    .filter(|n| {
                        n.status == NodeStatus::Online
                            && compute_update_available(&n.agent_version, Some(current_ver))
                            && match (SemVer::parse(&n.agent_version), SemVer::parse(current_ver)) {
                                (Some(cur), Some(lat)) => {
                                    settings.allow_major_updates || !lat.is_major_bump_from(&cur)
                                }
                                _ => false,
                            }
                    })
                    .map(|n| n.node_id)
                    .collect();

                if !outdated_ids.is_empty() {
                    info!(count = outdated_ids.len(), target = %current_ver, "Triggering scheduled rolling agent auto-update");
                    spawn_rolling_agent_updates(
                        state.clone(),
                        outdated_ids,
                        current_ver.to_string(),
                        "auto".into(),
                        None,
                    );
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn parses_and_compares_semver() {
        let a = SemVer::parse("v0.1.1").unwrap();
        let b = SemVer::parse("0.1.2").unwrap();
        let c = SemVer::parse("0.2.0").unwrap();
        let d = SemVer::parse("1.0.0").unwrap();
        assert!(b.is_newer_than(&a));
        assert!(!a.is_newer_than(&b));
        assert!(!c.is_major_bump_from(&a));
        assert!(d.is_major_bump_from(&a));
        assert!(SemVer::parse("0.1.1").unwrap().is_newer_than(&SemVer::parse("0.1.1-rc.1").unwrap()));
    }

    #[test]
    fn maps_os_and_arch_to_release_asset_names() {
        assert_eq!(agent_asset_filename("macos", "aarch64"), "upberth-agent-darwin-aarch64");
        assert_eq!(agent_asset_filename("linux", "x86_64"), "upberth-agent-linux-x86_64");
        assert_eq!(agent_asset_filename("windows", "x86_64"), "upberth-agent-windows-x86_64.exe");
        assert_eq!(
            agent_download_url("Nxdus/upberth", None, "v0.1.2", "macos", "aarch64"),
            "https://github.com/Nxdus/upberth/releases/download/v0.1.2/upberth-agent-darwin-aarch64"
        );
        assert_eq!(
            agent_download_url("Nxdus/upberth", Some("https://mirror.example.com/releases"), "0.1.2", "linux", "amd64"),
            "https://mirror.example.com/releases/v0.1.2/upberth-agent-linux-x86_64"
        );
    }

    #[test]
    fn parses_sha256sums_correctly() {
        let sample = "\
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  upberth-agent-linux-x86_64
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb *upberth-agent-darwin-aarch64
";
        assert_eq!(
            parse_sha256sums_for_asset(sample, "upberth-agent-linux-x86_64").unwrap(),
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
        assert_eq!(
            parse_sha256sums_for_asset(sample, "upberth-agent-darwin-aarch64").unwrap(),
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        );
        assert!(parse_sha256sums_for_asset(sample, "missing").is_none());
    }

    #[test]
    fn evaluates_maintenance_windows_including_midnight_wrap() {
        let at_03_30_utc = Utc.with_ymd_and_hms(2026, 12, 26, 3, 30, 0).unwrap();
        assert!(in_maintenance_window(at_03_30_utc, "03:00", "05:00", "UTC"));
        assert!(!in_maintenance_window(at_03_30_utc, "05:00", "06:00", "UTC"));

        // 20:30 UTC == 03:30 Asia/Bangkok (+07:00)
        let at_20_30_utc = Utc.with_ymd_and_hms(2026, 12, 26, 20, 30, 0).unwrap();
        assert!(in_maintenance_window(at_20_30_utc, "03:00", "05:00", "Asia/Bangkok"));
        assert!(in_maintenance_window(at_20_30_utc, "20:00", "02:00", "UTC"));
    }
}
