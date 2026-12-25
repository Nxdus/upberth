use std::{collections::HashMap, net::IpAddr, sync::Arc, time::Duration};

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::{auth::AuthUser, routes::reconcile_workspace_node_proxy, state::AppState};

type ApiErr = (StatusCode, Json<Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(json!({ "error": msg.into() })))
}

#[derive(Debug, Clone, FromRow)]
pub struct DomainSettingsRow {
    pub workspace_id: Uuid,
    pub panel_domain: Option<String>,
    pub panel_auto_https: bool,
    pub panel_web_port: i32,
    pub panel_api_port: i32,
    pub wildcard_domain: Option<String>,
    pub wildcard_auto_https: bool,
    pub server_public_ip: Option<String>,
    pub updated_at: DateTime<Utc>,
}

impl DomainSettingsRow {
    pub fn default_for(workspace_id: Uuid) -> Self {
        Self {
            workspace_id,
            panel_domain: None,
            panel_auto_https: true,
            panel_web_port: 3000,
            panel_api_port: 8080,
            wildcard_domain: None,
            wildcard_auto_https: true,
            server_public_ip: None,
            updated_at: Utc::now(),
        }
    }

    pub fn into_public(self) -> DomainSettingsPublic {
        let panel_url = self.panel_domain.as_ref().map(|d| {
            let scheme = if self.panel_auto_https {
                "https"
            } else {
                "http"
            };
            format!("{scheme}://{d}")
        });
        DomainSettingsPublic {
            workspace_id: self.workspace_id,
            panel_domain: self.panel_domain,
            panel_url,
            panel_auto_https: self.panel_auto_https,
            panel_web_port: self.panel_web_port,
            panel_api_port: self.panel_api_port,
            wildcard_domain: self.wildcard_domain,
            wildcard_auto_https: self.wildcard_auto_https,
            server_public_ip: self.server_public_ip,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DomainSettingsPublic {
    pub workspace_id: Uuid,
    pub panel_domain: Option<String>,
    pub panel_url: Option<String>,
    pub panel_auto_https: bool,
    pub panel_web_port: i32,
    pub panel_api_port: i32,
    pub wildcard_domain: Option<String>,
    pub wildcard_auto_https: bool,
    pub server_public_ip: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct DomainStore {
    pg: Option<PgPool>,
    mem: Arc<RwLock<HashMap<Uuid, DomainSettingsRow>>>,
}

impl DomainStore {
    pub fn from_pool(pg: Option<PgPool>) -> Self {
        Self {
            pg,
            mem: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn get(&self, workspace_id: Uuid) -> Result<DomainSettingsRow, String> {
        if let Some(pool) = &self.pg {
            let row = sqlx::query_as::<_, DomainSettingsRow>(
                r#"
                SELECT workspace_id, panel_domain, panel_auto_https, panel_web_port, panel_api_port,
                       wildcard_domain, wildcard_auto_https, server_public_ip, updated_at
                FROM domain_settings
                WHERE workspace_id = $1
                "#,
            )
            .bind(workspace_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
            return Ok(row.unwrap_or_else(|| DomainSettingsRow::default_for(workspace_id)));
        }

        let guard = self.mem.read().await;
        Ok(guard
            .get(&workspace_id)
            .cloned()
            .unwrap_or_else(|| DomainSettingsRow::default_for(workspace_id)))
    }

    pub async fn upsert(&self, row: DomainSettingsRow) -> Result<DomainSettingsRow, String> {
        if let Some(pool) = &self.pg {
            let saved = sqlx::query_as::<_, DomainSettingsRow>(
                r#"
                INSERT INTO domain_settings (
                    workspace_id, panel_domain, panel_auto_https, panel_web_port, panel_api_port,
                    wildcard_domain, wildcard_auto_https, server_public_ip, updated_at
                )
                VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
                ON CONFLICT (workspace_id) DO UPDATE SET
                    panel_domain = EXCLUDED.panel_domain,
                    panel_auto_https = EXCLUDED.panel_auto_https,
                    panel_web_port = EXCLUDED.panel_web_port,
                    panel_api_port = EXCLUDED.panel_api_port,
                    wildcard_domain = EXCLUDED.wildcard_domain,
                    wildcard_auto_https = EXCLUDED.wildcard_auto_https,
                    server_public_ip = EXCLUDED.server_public_ip,
                    updated_at = EXCLUDED.updated_at
                RETURNING workspace_id, panel_domain, panel_auto_https, panel_web_port, panel_api_port,
                          wildcard_domain, wildcard_auto_https, server_public_ip, updated_at
                "#,
            )
            .bind(row.workspace_id)
            .bind(&row.panel_domain)
            .bind(row.panel_auto_https)
            .bind(row.panel_web_port)
            .bind(row.panel_api_port)
            .bind(&row.wildcard_domain)
            .bind(row.wildcard_auto_https)
            .bind(&row.server_public_ip)
            .bind(row.updated_at)
            .fetch_one(pool)
            .await
            .map_err(|e| e.to_string())?;
            return Ok(saved);
        }

        self.mem.write().await.insert(row.workspace_id, row.clone());
        Ok(row)
    }
}

pub fn normalize_domain(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let host_only = without_scheme
        .split('/')
        .next()
        .unwrap_or(without_scheme)
        .split(':')
        .next()
        .unwrap_or(without_scheme)
        .trim()
        .trim_start_matches("*.")
        .trim_end_matches('.')
        .to_ascii_lowercase();

    if host_only.is_empty() {
        return Ok(None);
    }

    if !host_only.contains('.')
        || host_only.starts_with('-')
        || host_only.ends_with('-')
        || host_only.contains("..")
        || !host_only
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err(format!("Invalid domain name: {raw}"));
    }

    Ok(Some(host_only))
}

#[allow(dead_code)]
pub fn build_wildcard_host(app_slug: &str, wildcard_domain: &str) -> String {
    let slug = app_slug
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let safe_slug = if slug.is_empty() {
        "app".to_string()
    } else {
        slug
    };
    let base = wildcard_domain
        .trim()
        .trim_start_matches("*.")
        .to_ascii_lowercase();
    format!("{safe_slug}.{base}")
}

/// Returns the workspace's configured Panel URL if set, otherwise falls back to server config `public_url`.
pub async fn effective_public_url(state: &AppState, workspace_id: Uuid) -> String {
    if let Ok(settings) = state.domains.get(workspace_id).await {
        if let Some(domain) = settings.panel_domain.as_deref() {
            let scheme = if settings.panel_auto_https {
                "https"
            } else {
                "http"
            };
            return format!("{scheme}://{domain}");
        }
    }
    state.config.public_url.trim_end_matches('/').to_string()
}

// ---------- HTTP Handlers ----------

pub async fn get_domain_settings(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<DomainSettingsPublic>, ApiErr> {
    let row = state
        .domains
        .get(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(row.into_public()))
}

#[derive(Debug, Deserialize)]
pub struct UpdateDomainSettingsRequest {
    pub panel_domain: Option<String>,
    pub panel_auto_https: Option<bool>,
    pub panel_web_port: Option<i32>,
    pub panel_api_port: Option<i32>,
    pub wildcard_domain: Option<String>,
    pub wildcard_auto_https: Option<bool>,
    pub server_public_ip: Option<String>,
    pub reconcile_node_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct UpdateDomainSettingsResponse {
    pub settings: DomainSettingsPublic,
    pub reconciled_routes: Option<usize>,
    pub reconcile_error: Option<String>,
}

pub async fn update_domain_settings(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<UpdateDomainSettingsRequest>,
) -> Result<Json<UpdateDomainSettingsResponse>, ApiErr> {
    let mut row = state
        .domains
        .get(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Some(raw) = body.panel_domain.as_deref() {
        row.panel_domain =
            normalize_domain(raw).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    }
    if let Some(v) = body.panel_auto_https {
        row.panel_auto_https = v;
    }
    if let Some(port) = body.panel_web_port {
        if !(1..=65535).contains(&port) {
            return Err(err_json(StatusCode::BAD_REQUEST, "Invalid panel_web_port"));
        }
        row.panel_web_port = port;
    }
    if let Some(port) = body.panel_api_port {
        if !(1..=65535).contains(&port) {
            return Err(err_json(StatusCode::BAD_REQUEST, "Invalid panel_api_port"));
        }
        row.panel_api_port = port;
    }
    if let Some(raw) = body.wildcard_domain.as_deref() {
        row.wildcard_domain =
            normalize_domain(raw).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    }
    if let Some(v) = body.wildcard_auto_https {
        row.wildcard_auto_https = v;
    }
    if let Some(ip_raw) = body.server_public_ip {
        let ip = ip_raw.trim();
        if ip.is_empty() {
            row.server_public_ip = None;
        } else {
            ip.parse::<IpAddr>()
                .map_err(|_| err_json(StatusCode::BAD_REQUEST, "Invalid server IP address"))?;
            row.server_public_ip = Some(ip.to_string());
        }
    }

    row.updated_at = Utc::now();
    let saved = state
        .domains
        .upsert(row)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "domain.settings.updated",
            "workspace",
            sess.workspace.id.to_string(),
            json!({
                "panel_domain": saved.panel_domain,
                "wildcard_domain": saved.wildcard_domain,
            }),
        )
        .await;

    let mut reconciled_routes = None;
    let mut reconcile_error = None;
    if let Some(node_id) = body.reconcile_node_id {
        match reconcile_workspace_node_proxy(&state, sess.workspace.id, node_id).await {
            Ok(count) => reconciled_routes = Some(count),
            Err(e) => reconcile_error = Some(e),
        }
    }

    Ok(Json(UpdateDomainSettingsResponse {
        settings: saved.into_public(),
        reconciled_routes,
        reconcile_error,
    }))
}

#[derive(Debug, Serialize)]
pub struct DetectIpResponse {
    pub ip: String,
}

#[derive(Debug, Deserialize)]
struct IpifyBody {
    ip: String,
}

pub async fn detect_public_ip(AuthUser(_sess): AuthUser) -> Result<Json<DetectIpResponse>, ApiErr> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let res = client
        .get("https://api.ipify.org?format=json")
        .send()
        .await
        .map_err(|e| {
            err_json(
                StatusCode::BAD_GATEWAY,
                format!("Could not detect public IP: {e}"),
            )
        })?;

    let body: IpifyBody = res.json().await.map_err(|e| {
        err_json(
            StatusCode::BAD_GATEWAY,
            format!("Invalid IP lookup response: {e}"),
        )
    })?;

    Ok(Json(DetectIpResponse { ip: body.ip }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_domains() {
        assert_eq!(
            normalize_domain("  https://*.Apps.Example.COM/  ").unwrap(),
            Some("apps.example.com".into())
        );
        assert_eq!(normalize_domain("   ").unwrap(), None);
        assert!(normalize_domain("localhost").is_err());
        assert!(normalize_domain("bad domain.com").is_err());
    }

    #[test]
    fn builds_wildcard_host() {
        assert_eq!(
            build_wildcard_host("tiwder-app", "*.apps.example.com"),
            "tiwder-app.apps.example.com"
        );
    }

    #[tokio::test]
    async fn domain_settings_panel_and_wildcard_routes_in_caddy() {
        use crate::{
            config::ServerConfig,
            repo::{CreateApplicationInput, Repository},
            routes::build_node_caddy_routes,
        };
        use upberth_protocol::BuildStrategy;

        let state = AppState::new(
            ServerConfig {
                bind_addr: "127.0.0.1:8080".parse().unwrap(),
                public_url: "http://127.0.0.1:8080".into(),
                database_url: None,
                master_key: "test-master-key-32-bytes-minimum!!".into(),
                agent_token: "test-agent-token".into(),
                heartbeat_interval_secs: 5,
                secure_cookies: false,
                ..ServerConfig::test_default()
            },
            Repository::in_memory(),
        );
        let ws = Uuid::new_v4();
        let node_id = Uuid::new_v4();

        let mut row = DomainSettingsRow::default_for(ws);
        row.panel_domain = Some("upberth.example.com".into());
        row.wildcard_domain = Some("apps.example.com".into());
        state.domains.upsert(row).await.unwrap();

        assert_eq!(
            effective_public_url(&state, ws).await,
            "https://upberth.example.com"
        );

        let project = state
            .repo
            .create_project(ws, "core", "Core")
            .await
            .unwrap();
        let app = state
            .repo
            .create_application(CreateApplicationInput {
                workspace_id: ws,
                project_id: project.id,
                environment_id: project.default_environment_id,
                node_id: Some(node_id),
                slug: "tiwder-app".into(),
                name: "tiwder-app".into(),
                build_strategy: BuildStrategy::Dockerfile,
                git_repository: None,
                git_branch: Some("main".into()),
                github_connection_id: None,
                github_repo_full_name: None,
                image: None,
                dockerfile_path: None,
                compose_path: None,
                healthcheck_path: None,
                container_port: 4545,
                webhook_secret: None,
            })
            .await
            .unwrap();

        let host = build_wildcard_host(&app.slug, "apps.example.com");
        state
            .repo
            .create_route(
                ws,
                app.id,
                &host,
                "/",
                4545,
                true,
                None,
                upberth_protocol::RouteExposureMode::Domain,
                None,
                false,
                upberth_protocol::TailscaleProtocol::Https,
            )
            .await
            .unwrap();

        let caddy_routes = build_node_caddy_routes(&state, ws, node_id).await.unwrap();
        assert_eq!(caddy_routes.len(), 4);
        assert_eq!(caddy_routes[0].host, "upberth.example.com");
        assert_eq!(caddy_routes[0].path_prefix, "/api/v1/");
        assert_eq!(caddy_routes[1].path_prefix, "/agent/ws");
        assert_eq!(caddy_routes[2].path_prefix, "/");
        assert_eq!(caddy_routes[3].host, "tiwder-app.apps.example.com");
        assert_eq!(caddy_routes[3].upstream, "host.docker.internal:4545");
    }
}
