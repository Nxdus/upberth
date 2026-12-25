use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::{io::AsyncWriteExt, net::TcpListener, process::Command, sync::RwLock};
use tracing::{error, info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use uuid::Uuid;

#[derive(Debug, Clone)]
struct UpdaterConfig {
    bind_addr: SocketAddr,
    token: String,
    compose_dir: PathBuf,
    compose_file: String,
    compose_project: Option<String>,
    head_health_url: String,
    backup_dir: PathBuf,
    server_image_repo: String,
    web_image_repo: String,
    health_timeout_secs: u64,
    keep_backups: usize,
}

impl UpdaterConfig {
    fn from_env() -> Self {
        let bind_addr = std::env::var("UPBERTH_UPDATER_BIND_ADDR")
            .unwrap_or_else(|_| "0.0.0.0:8090".into())
            .parse()
            .expect("UPBERTH_UPDATER_BIND_ADDR must be a valid socket address");

        let token = std::env::var("UPBERTH_UPDATER_TOKEN")
            .unwrap_or_default()
            .trim()
            .to_string();
        if token.len() < 16 {
            panic!("UPBERTH_UPDATER_TOKEN must be set to a random secret of at least 16 characters");
        }

        let compose_dir = PathBuf::from(
            std::env::var("UPBERTH_COMPOSE_DIR").unwrap_or_else(|_| "/opt/upberth".into()),
        );
        let compose_file = std::env::var("UPBERTH_COMPOSE_FILE")
            .unwrap_or_else(|_| "docker-compose.yml".into());
        let compose_project = std::env::var("UPBERTH_COMPOSE_PROJECT")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let head_health_url = std::env::var("UPBERTH_HEAD_HEALTH_URL")
            .unwrap_or_else(|_| "http://server:8080/health".into());
        let backup_dir = PathBuf::from(
            std::env::var("UPBERTH_BACKUP_DIR").unwrap_or_else(|_| "/backups".into()),
        );
        let server_image_repo = std::env::var("UPBERTH_SERVER_IMAGE_REPO")
            .unwrap_or_else(|_| "ghcr.io/nxdus/upberth-server".into());
        let web_image_repo = std::env::var("UPBERTH_WEB_IMAGE_REPO")
            .unwrap_or_else(|_| "ghcr.io/nxdus/upberth-web".into());
        let health_timeout_secs = std::env::var("UPBERTH_HEALTH_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(90);
        let keep_backups = std::env::var("UPBERTH_UPDATE_BACKUP_KEEP")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(5);

        Self {
            bind_addr,
            token,
            compose_dir,
            compose_file,
            compose_project,
            head_health_url,
            backup_dir,
            server_image_repo,
            web_image_repo,
            health_timeout_secs,
            keep_backups,
        }
    }

    fn compose_path(&self) -> PathBuf {
        self.compose_dir.join(&self.compose_file)
    }

    fn env_path(&self) -> PathBuf {
        self.compose_dir.join(".env")
    }

    fn job_state_path(&self) -> PathBuf {
        self.backup_dir.join(".last_update_job.json")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UpdateJob {
    job_id: Uuid,
    status: String, // running | succeeded | failed | rolled_back
    step: String,
    previous_version: Option<String>,
    target_version: String,
    backup_path: Option<String>,
    message: Option<String>,
    error: Option<String>,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
}

#[derive(Clone)]
struct AppState {
    config: Arc<UpdaterConfig>,
    current_job: Arc<RwLock<Option<UpdateJob>>>,
}

#[derive(Debug, Deserialize)]
struct StartUpdateRequest {
    target_version: String,
    previous_version: Option<String>,
    server_image_repo: Option<String>,
    web_image_repo: Option<String>,
    #[serde(default)]
    skip_backup: bool,
}

#[derive(Debug, Serialize)]
struct StatusResponse {
    ok: bool,
    updater_version: &'static str,
    compose_dir_exists: bool,
    compose_file_exists: bool,
    docker_available: bool,
    busy: bool,
    last_job: Option<UpdateJob>,
}

fn verify_bearer(headers: &HeaderMap, expected_token: &str) -> bool {
    let Some(raw) = headers.get("authorization").and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let Some(provided) = raw.strip_prefix("Bearer ").map(str::trim) else {
        return false;
    };
    if provided.len() != expected_token.len() {
        return false;
    }
    bool::from(provided.as_bytes().ct_eq(expected_token.as_bytes()))
}

fn is_safe_tag(tag: &str) -> bool {
    let trimmed = tag.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 64
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn is_safe_image_repo(repo: &str) -> bool {
    let trimmed = repo.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 200
        && !trimmed.starts_with('-')
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/' | b':'))
}

fn update_env_image_tags(original: &str, server_image: &str, web_image: &str) -> String {
    let line_ending = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut found_server = false;
    let mut found_web = false;
    let mut lines: Vec<String> = Vec::new();

    for line in original.lines() {
        if line.starts_with("UPBERTH_SERVER_IMAGE=") {
            lines.push(format!("UPBERTH_SERVER_IMAGE={server_image}"));
            found_server = true;
        } else if line.starts_with("UPBERTH_WEB_IMAGE=") {
            lines.push(format!("UPBERTH_WEB_IMAGE={web_image}"));
            found_web = true;
        } else {
            lines.push(line.to_string());
        }
    }

    if !found_server {
        lines.push(format!("UPBERTH_SERVER_IMAGE={server_image}"));
    }
    if !found_web {
        lines.push(format!("UPBERTH_WEB_IMAGE={web_image}"));
    }

    let mut out = lines.join(line_ending);
    out.push_str(line_ending);
    out
}

fn persist_job(path: &Path, job: &UpdateJob) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_vec_pretty(job) {
        let _ = std::fs::write(path, json);
    }
}

fn load_last_job(path: &Path) -> Option<UpdateJob> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn sanitize_filename_segment(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn prune_old_backups(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut backups: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_str()?;
            if name.starts_with("pre-update-") && name.ends_with(".sql") {
                let modified = e.metadata().ok()?.modified().ok()?;
                Some((modified, path))
            } else {
                None
            }
        })
        .collect();
    backups.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, old_path) in backups.into_iter().skip(keep) {
        let _ = std::fs::remove_file(old_path);
    }
}

async fn check_docker_available() -> bool {
    Command::new("docker")
        .args(["info", "--format", "{{.ServerVersion}}"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false)
}

async fn run_compose(cfg: &UpdaterConfig, args: &[&str]) -> Result<String, String> {
    let compose_file = cfg.compose_path();
    let mut cmd = Command::new("docker");
    cmd.args(["compose"]);
    if let Some(proj) = cfg.compose_project.as_deref() {
        cmd.args(["-p", proj]);
    }
    cmd.args([
        "-f",
        compose_file.to_str().unwrap_or("docker-compose.yml"),
        "--project-directory",
        cfg.compose_dir.to_str().unwrap_or("."),
    ])
    .args(args)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Failed executing docker compose: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(format!(
            "docker compose {:?} failed (exit {:?}): {}",
            args,
            output.status.code(),
            stderr.trim()
        ))
    }
}

async fn run_pg_dump(
    cfg: &UpdaterConfig,
    from_ver: &str,
    to_ver: &str,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(&cfg.backup_dir)
        .map_err(|e| format!("Failed creating backup dir {}: {e}", cfg.backup_dir.display()))?;

    let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
    let filename = format!(
        "pre-update-{}-{}-to-{}.sql",
        ts,
        sanitize_filename_segment(from_ver),
        sanitize_filename_segment(to_ver),
    );
    let out_path = cfg.backup_dir.join(filename);
    let compose_file = cfg.compose_path();

    let mut child = Command::new("docker");
    child.args(["compose"]);
    if let Some(proj) = cfg.compose_project.as_deref() {
        child.args(["-p", proj]);
    }
    let mut child = child
        .args([
            "-f",
            compose_file.to_str().unwrap_or("docker-compose.yml"),
            "--project-directory",
            cfg.compose_dir.to_str().unwrap_or("."),
            "exec",
            "-T",
            "postgres",
            "sh",
            "-c",
            "pg_dump -U \"$POSTGRES_USER\" \"$POSTGRES_DB\"",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed spawning pg_dump: {e}"))?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Could not capture pg_dump stdout".to_string())?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Could not capture pg_dump stderr".to_string())?;

    let mut file = tokio::fs::File::create(&out_path)
        .await
        .map_err(|e| format!("Failed creating backup file {}: {e}", out_path.display()))?;
    let copied = tokio::io::copy(&mut stdout, &mut file)
        .await
        .map_err(|e| format!("Failed writing pg_dump output: {e}"))?;
    let _ = file.flush().await;

    let mut err_buf = String::new();
    let _ = tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut err_buf).await;
    let status = child
        .wait()
        .await
        .map_err(|e| format!("Failed waiting for pg_dump: {e}"))?;

    if !status.success() || copied == 0 {
        let _ = std::fs::remove_file(&out_path);
        return Err(format!(
            "pg_dump failed (exit {:?}, bytes={copied}): {}",
            status.code(),
            err_buf.trim()
        ));
    }

    prune_old_backups(&cfg.backup_dir, cfg.keep_backups);
    Ok(out_path)
}

async fn wait_for_health(url: &str, timeout_secs: u64) -> Result<Option<String>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| e.to_string())?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut last_err = String::from("no response yet");

    // Brief pause so old server container stops before first probe succeeds prematurely.
    tokio::time::sleep(Duration::from_secs(3)).await;

    while tokio::time::Instant::now() < deadline {
        match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let body = resp.json::<serde_json::Value>().await.ok();
                let ver = body
                    .as_ref()
                    .and_then(|v| v.get("version"))
                    .and_then(|v| v.as_str())
                    .map(String::from);
                return Ok(ver);
            }
            Ok(resp) => {
                last_err = format!("HTTP {}", resp.status());
            }
            Err(err) => {
                last_err = err.to_string();
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    Err(format!(
        "Health check at {url} timed out after {timeout_secs}s (last error: {last_err})"
    ))
}

async fn execute_update_job(state: AppState, req: StartUpdateRequest, mut job: UpdateJob) {
    let cfg = state.config.clone();
    let job_path = cfg.job_state_path();

    let set_step = |job: &mut UpdateJob, step: &str| {
        job.step = step.to_string();
        persist_job(&job_path, job);
    };

    let server_repo = req
        .server_image_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.server_image_repo)
        .to_string();
    let web_repo = req
        .web_image_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.web_image_repo)
        .to_string();

    if !is_safe_image_repo(&server_repo) || !is_safe_image_repo(&web_repo) {
        job.status = "failed".into();
        job.error = Some("Invalid image repository name".into());
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    let target_tag = req.target_version.trim().trim_start_matches('v').to_string();
    let server_image = format!("{server_repo}:{target_tag}");
    let web_image = format!("{web_repo}:{target_tag}");
    let from_ver = req
        .previous_version
        .as_deref()
        .unwrap_or("unknown")
        .to_string();

    // 1. Pre-update PostgreSQL backup
    if !req.skip_backup {
        set_step(&mut job, "backup");
        *state.current_job.write().await = Some(job.clone());
        match run_pg_dump(&cfg, &from_ver, &target_tag).await {
            Ok(backup_path) => {
                info!(path = %backup_path.display(), "Pre-update PostgreSQL backup created");
                job.backup_path = Some(backup_path.display().to_string());
                persist_job(&job_path, &job);
            }
            Err(err) => {
                error!(error = %err, "Pre-update backup failed; aborting update");
                job.status = "failed".into();
                job.step = "backup".into();
                job.error = Some(format!("Pre-update backup failed: {err}"));
                job.finished_at = Some(Utc::now());
                persist_job(&job_path, &job);
                *state.current_job.write().await = Some(job);
                return;
            }
        }
    }

    // 2. Backup .env and update image tags
    set_step(&mut job, "configure");
    *state.current_job.write().await = Some(job.clone());
    let env_path = cfg.env_path();
    let env_bak = cfg.compose_dir.join(".env.bak");
    let original_env = match std::fs::read_to_string(&env_path) {
        Ok(content) => content,
        Err(err) => {
            job.status = "failed".into();
            job.error = Some(format!("Failed reading {}: {err}", env_path.display()));
            job.finished_at = Some(Utc::now());
            persist_job(&job_path, &job);
            *state.current_job.write().await = Some(job);
            return;
        }
    };
    if let Err(err) = std::fs::write(&env_bak, &original_env) {
        job.status = "failed".into();
        job.error = Some(format!("Failed writing {}: {err}", env_bak.display()));
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    let updated_env = update_env_image_tags(&original_env, &server_image, &web_image);
    if let Err(err) = std::fs::write(&env_path, updated_env) {
        job.status = "failed".into();
        job.error = Some(format!("Failed updating {}: {err}", env_path.display()));
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    // 3. Pull new images
    set_step(&mut job, "pull");
    *state.current_job.write().await = Some(job.clone());
    if let Err(err) = run_compose(&cfg, &["pull", "server", "web"]).await {
        warn!(error = %err, "Image pull failed; restoring .env");
        let _ = std::fs::write(&env_path, &original_env);
        job.status = "failed".into();
        job.error = Some(err);
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    // 4. Recreate server & web
    set_step(&mut job, "recreate");
    *state.current_job.write().await = Some(job.clone());
    if let Err(err) = run_compose(&cfg, &["up", "-d", "--no-deps", "server", "web"]).await {
        warn!(error = %err, "Recreate failed; attempting rollback");
        let _ = std::fs::write(&env_path, &original_env);
        let rollback_res = run_compose(&cfg, &["up", "-d", "--no-deps", "server", "web"]).await;
        job.status = if rollback_res.is_ok() {
            "rolled_back".into()
        } else {
            "failed".into()
        };
        job.error = Some(match rollback_res {
            Ok(_) => format!("Recreate failed and rolled back to previous images: {err}"),
            Err(rerr) => format!("Recreate failed ({err}) AND rollback failed ({rerr})"),
        });
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    // 5. Health check gate + automatic rollback
    set_step(&mut job, "healthcheck");
    *state.current_job.write().await = Some(job.clone());
    match wait_for_health(&cfg.head_health_url, cfg.health_timeout_secs).await {
        Ok(live_version) => {
            info!(
                target = %target_tag,
                live_version = ?live_version,
                "Head update completed and passed health check"
            );
            job.status = "succeeded".into();
            job.step = "done".into();
            job.message = Some(format!(
                "Updated Head to v{target_tag} (reported: v{})",
                live_version.unwrap_or_else(|| target_tag.clone())
            ));
            job.finished_at = Some(Utc::now());
        }
        Err(err) => {
            warn!(error = %err, "New Head failed health check; rolling back");
            set_step(&mut job, "rollback");
            *state.current_job.write().await = Some(job.clone());
            let _ = std::fs::write(&env_path, &original_env);
            let rollback_res = run_compose(&cfg, &["up", "-d", "--no-deps", "server", "web"]).await;
            let post_rollback_health =
                wait_for_health(&cfg.head_health_url, cfg.health_timeout_secs).await;
            job.status = "rolled_back".into();
            job.step = "rolled_back".into();
            job.error = Some(match (rollback_res, post_rollback_health) {
                (Ok(_), Ok(ver)) => format!(
                    "Health check failed ({err}); rolled back to previous Head (v{})",
                    ver.unwrap_or_else(|| from_ver.clone())
                ),
                (Ok(_), Err(herr)) => {
                    format!("Health check failed ({err}); rollback executed but health check reported: {herr}")
                }
                (Err(rerr), _) => {
                    format!("Health check failed ({err}) AND rollback failed: {rerr}")
                }
            });
            job.finished_at = Some(Utc::now());
        }
    }

    persist_job(&job_path, &job);
    *state.current_job.write().await = Some(job);
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn status(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<StatusResponse>, (StatusCode, Json<serde_json::Value>)> {
    if !verify_bearer(&headers, &state.config.token) {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Invalid updater token" })),
        ));
    }

    let last_job = state.current_job.read().await.clone();
    let busy = last_job
        .as_ref()
        .map(|j| j.status == "running")
        .unwrap_or(false);
    let compose_dir_exists = state.config.compose_dir.exists();
    let compose_file_exists = state.config.compose_path().exists();
    let docker_available = check_docker_available().await;

    Ok(Json(StatusResponse {
        ok: true,
        updater_version: env!("CARGO_PKG_VERSION"),
        compose_dir_exists,
        compose_file_exists,
        docker_available,
        busy,
        last_job,
    }))
}

async fn start_update(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<StartUpdateRequest>,
) -> Result<(StatusCode, Json<UpdateJob>), (StatusCode, Json<serde_json::Value>)> {
    if !verify_bearer(&headers, &state.config.token) {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Invalid updater token" })),
        ));
    }

    let target_tag = req.target_version.trim().trim_start_matches('v').to_string();
    if !is_safe_tag(&target_tag) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Invalid target_version tag" })),
        ));
    }

    if !state.config.compose_path().exists() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": format!(
                    "Compose file not found at {}",
                    state.config.compose_path().display()
                )
            })),
        ));
    }

    let job = {
        let mut guard = state.current_job.write().await;
        if guard
            .as_ref()
            .map(|j| j.status == "running")
            .unwrap_or(false)
        {
            return Err((
                StatusCode::CONFLICT,
                Json(serde_json::json!({ "error": "Another update job is already running" })),
            ));
        }

        let new_job = UpdateJob {
            job_id: Uuid::new_v4(),
            status: "running".into(),
            step: "queued".into(),
            previous_version: req.previous_version.clone(),
            target_version: target_tag,
            backup_path: None,
            message: None,
            error: None,
            started_at: Utc::now(),
            finished_at: None,
        };
        persist_job(&state.config.job_state_path(), &new_job);
        *guard = Some(new_job.clone());
        new_job
    };

    let bg_state = state.clone();
    let bg_job = job.clone();
    tokio::spawn(async move {
        execute_update_job(bg_state, req, bg_job).await;
    });

    Ok((StatusCode::ACCEPTED, Json(job)))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "upberth_updater=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = UpdaterConfig::from_env();
    let bind_addr = config.bind_addr;
    let last_job = load_last_job(&config.job_state_path());
    let state = AppState {
        config: Arc::new(config),
        current_job: Arc::new(RwLock::new(last_job)),
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/v1/status", get(status))
        .route("/v1/update", post(start_update))
        .with_state(state);

    let listener = TcpListener::bind(bind_addr)
        .await
        .expect("Failed to bind updater listener");
    info!(%bind_addr, "upberth-updater listening");

    axum::serve(listener, app)
        .await
        .expect("upberth-updater exited with error");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_tags_and_image_repos() {
        assert!(is_safe_tag("0.1.2"));
        assert!(is_safe_tag("0.2.0-rc.1"));
        assert!(!is_safe_tag(""));
        assert!(!is_safe_tag("0.1.2; rm -rf /"));
        assert!(!is_safe_tag("../latest"));

        assert!(is_safe_image_repo("ghcr.io/nxdus/upberth-server"));
        assert!(is_safe_image_repo("localhost:5000/org/upberth-web"));
        assert!(!is_safe_image_repo("-bad"));
        assert!(!is_safe_image_repo("ghcr.io/foo bar"));
    }

    #[test]
    fn rewrites_env_image_tags_preserving_other_lines() {
        let input = "# secrets\nPOSTGRES_PASSWORD=abc\nUPBERTH_SERVER_IMAGE=ghcr.io/nxdus/upberth-server:0.1.1\nUPBERTH_MASTER_KEY=xyz\n";
        let out = update_env_image_tags(
            input,
            "ghcr.io/nxdus/upberth-server:0.1.2",
            "ghcr.io/nxdus/upberth-web:0.1.2",
        );
        assert!(out.contains("POSTGRES_PASSWORD=abc"));
        assert!(out.contains("UPBERTH_MASTER_KEY=xyz"));
        assert!(out.contains("UPBERTH_SERVER_IMAGE=ghcr.io/nxdus/upberth-server:0.1.2"));
        assert!(out.contains("UPBERTH_WEB_IMAGE=ghcr.io/nxdus/upberth-web:0.1.2"));
        assert!(!out.contains("upberth-server:0.1.1"));
    }

    #[test]
    fn verifies_bearer_token_in_constant_time() {
        let mut headers = HeaderMap::new();
        headers.insert("authorization", "Bearer secret-token-123456".parse().unwrap());
        assert!(verify_bearer(&headers, "secret-token-123456"));
        assert!(!verify_bearer(&headers, "secret-token-wrong!"));
        assert!(!verify_bearer(&HeaderMap::new(), "secret-token-123456"));
    }
}
