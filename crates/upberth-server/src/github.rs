use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use upberth_protocol::BuildStrategy;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::{generate_token, verify_github_signature},
    models::EncryptedSecret,
    routes::{dispatch_application_deploy, handle_github_pull_request, DeployDispatchOptions},
    state::AppState,
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

const GITHUB_API_BASE: &str = "https://api.github.com";
const GITHUB_USER_AGENT: &str = "Upberth-Control-Plane/0.1";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GitHubConnectionKind {
    GithubApp,
    Pat,
}

impl GitHubConnectionKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::GithubApp => "github_app",
            Self::Pat => "pat",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "github_app" => Self::GithubApp,
            _ => Self::Pat,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GitHubConnectionRow {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub kind: GitHubConnectionKind,
    pub name: String,
    pub account_login: String,
    pub account_avatar_url: Option<String>,
    pub app_id: Option<i64>,
    pub app_slug: Option<String>,
    pub installation_id: Option<i64>,
    pub client_id: Option<String>,
    pub html_url: Option<String>,
    pub secret: EncryptedSecret,
    pub webhook_secret: Option<EncryptedSecret>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubConnectionPublic {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub kind: GitHubConnectionKind,
    pub name: String,
    pub account_login: String,
    pub account_avatar_url: Option<String>,
    pub app_id: Option<i64>,
    pub app_slug: Option<String>,
    pub installation_id: Option<i64>,
    pub install_url: Option<String>,
    pub html_url: Option<String>,
    pub status: String,
    pub automatic_webhook: bool,
    pub created_at: DateTime<Utc>,
}

impl GitHubConnectionRow {
    pub fn automatic_webhook(&self) -> bool {
        self.kind == GitHubConnectionKind::GithubApp
            && self.installation_id.is_some()
            && self.webhook_secret.is_some()
    }

    pub fn to_public(&self) -> GitHubConnectionPublic {
        let install_url = self.app_slug.as_deref().map(|slug| {
            format!(
                "https://github.com/apps/{slug}/installations/new?state={}",
                self.id
            )
        });
        let status = match self.kind {
            GitHubConnectionKind::Pat => "ready".to_string(),
            GitHubConnectionKind::GithubApp => {
                if self.installation_id.is_some() {
                    "ready".to_string()
                } else {
                    "pending_install".to_string()
                }
            }
        };
        GitHubConnectionPublic {
            id: self.id,
            workspace_id: self.workspace_id,
            kind: self.kind,
            name: self.name.clone(),
            account_login: self.account_login.clone(),
            account_avatar_url: self.account_avatar_url.clone(),
            app_id: self.app_id,
            app_slug: self.app_slug.clone(),
            installation_id: self.installation_id,
            install_url,
            html_url: self.html_url.clone(),
            status,
            automatic_webhook: self.automatic_webhook(),
            created_at: self.created_at,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PendingManifestState {
    pub workspace_id: Uuid,
    pub connection_id: Uuid,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct GitHubStore {
    backend: GitHubBackend,
}

#[derive(Clone)]
enum GitHubBackend {
    Postgres(PgPool),
    Memory(Arc<RwLock<HashMap<Uuid, GitHubConnectionRow>>>),
}

impl GitHubStore {
    pub fn from_pool(pool: Option<PgPool>) -> Self {
        match pool {
            Some(p) => Self {
                backend: GitHubBackend::Postgres(p),
            },
            None => Self {
                backend: GitHubBackend::Memory(Arc::new(RwLock::new(HashMap::new()))),
            },
        }
    }

    pub async fn list(&self, workspace_id: Uuid) -> Result<Vec<GitHubConnectionRow>, String> {
        match &self.backend {
            GitHubBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, kind, name, account_login, account_avatar_url,
                            app_id, app_slug, installation_id, client_id, html_url,
                            secret_ciphertext, secret_nonce,
                            webhook_secret_ciphertext, webhook_secret_nonce, created_at
                     FROM github_connections
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(row_to_connection).collect())
            }
            GitHubBackend::Memory(mem) => {
                let mut list: Vec<GitHubConnectionRow> = mem
                    .read()
                    .await
                    .values()
                    .filter(|c| c.workspace_id == workspace_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|c| std::cmp::Reverse(c.created_at));
                Ok(list)
            }
        }
    }

    pub async fn get(
        &self,
        workspace_id: Uuid,
        id: Uuid,
    ) -> Result<Option<GitHubConnectionRow>, String> {
        match &self.backend {
            GitHubBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, kind, name, account_login, account_avatar_url,
                            app_id, app_slug, installation_id, client_id, html_url,
                            secret_ciphertext, secret_nonce,
                            webhook_secret_ciphertext, webhook_secret_nonce, created_at
                     FROM github_connections
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_connection))
            }
            GitHubBackend::Memory(mem) => Ok(mem
                .read()
                .await
                .get(&id)
                .filter(|c| c.workspace_id == workspace_id)
                .cloned()),
        }
    }

    pub async fn get_by_id(&self, id: Uuid) -> Result<Option<GitHubConnectionRow>, String> {
        match &self.backend {
            GitHubBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, kind, name, account_login, account_avatar_url,
                            app_id, app_slug, installation_id, client_id, html_url,
                            secret_ciphertext, secret_nonce,
                            webhook_secret_ciphertext, webhook_secret_nonce, created_at
                     FROM github_connections
                     WHERE id = $1",
                )
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_connection))
            }
            GitHubBackend::Memory(mem) => Ok(mem.read().await.get(&id).cloned()),
        }
    }

    pub async fn create(&self, row: GitHubConnectionRow) -> Result<GitHubConnectionRow, String> {
        match &self.backend {
            GitHubBackend::Postgres(pool) => {
                let wh_ct = row.webhook_secret.as_ref().map(|w| w.ciphertext.clone());
                let wh_nonce = row.webhook_secret.as_ref().map(|w| w.nonce.clone());
                sqlx::query(
                    "INSERT INTO github_connections (
                        id, workspace_id, kind, name, account_login, account_avatar_url,
                        app_id, app_slug, installation_id, client_id, html_url,
                        secret_ciphertext, secret_nonce,
                        webhook_secret_ciphertext, webhook_secret_nonce, created_at
                     ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
                )
                .bind(row.id)
                .bind(row.workspace_id)
                .bind(row.kind.as_str())
                .bind(&row.name)
                .bind(&row.account_login)
                .bind(&row.account_avatar_url)
                .bind(row.app_id)
                .bind(&row.app_slug)
                .bind(row.installation_id)
                .bind(&row.client_id)
                .bind(&row.html_url)
                .bind(&row.secret.ciphertext)
                .bind(&row.secret.nonce)
                .bind(wh_ct)
                .bind(wh_nonce)
                .bind(row.created_at)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row)
            }
            GitHubBackend::Memory(mem) => {
                mem.write().await.insert(row.id, row.clone());
                Ok(row)
            }
        }
    }

    pub async fn set_installation(
        &self,
        workspace_id: Uuid,
        id: Uuid,
        installation_id: i64,
        account_login: Option<String>,
        account_avatar_url: Option<String>,
    ) -> Result<Option<GitHubConnectionRow>, String> {
        match &self.backend {
            GitHubBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "UPDATE github_connections
                     SET installation_id = $3,
                         account_login = COALESCE($4, account_login),
                         account_avatar_url = COALESCE($5, account_avatar_url)
                     WHERE workspace_id = $1 AND id = $2
                     RETURNING id, workspace_id, kind, name, account_login, account_avatar_url,
                               app_id, app_slug, installation_id, client_id, html_url,
                               secret_ciphertext, secret_nonce,
                               webhook_secret_ciphertext, webhook_secret_nonce, created_at",
                )
                .bind(workspace_id)
                .bind(id)
                .bind(installation_id)
                .bind(account_login)
                .bind(account_avatar_url)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_connection))
            }
            GitHubBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(conn) = guard.get_mut(&id).filter(|c| c.workspace_id == workspace_id)
                else {
                    return Ok(None);
                };
                conn.installation_id = Some(installation_id);
                if let Some(login) = account_login {
                    conn.account_login = login;
                }
                if let Some(avatar) = account_avatar_url {
                    conn.account_avatar_url = Some(avatar);
                }
                Ok(Some(conn.clone()))
            }
        }
    }

    pub async fn delete(&self, workspace_id: Uuid, id: Uuid) -> Result<bool, String> {
        match &self.backend {
            GitHubBackend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM github_connections WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            GitHubBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                if guard
                    .get(&id)
                    .map(|c| c.workspace_id == workspace_id)
                    .unwrap_or(false)
                {
                    guard.remove(&id);
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
        }
    }
}

fn row_to_connection(r: sqlx::postgres::PgRow) -> GitHubConnectionRow {
    let wh_ct: Option<Vec<u8>> = r.get("webhook_secret_ciphertext");
    let wh_nonce: Option<Vec<u8>> = r.get("webhook_secret_nonce");
    let webhook_secret = match (wh_ct, wh_nonce) {
        (Some(ciphertext), Some(nonce)) => Some(EncryptedSecret { ciphertext, nonce }),
        _ => None,
    };
    let kind_str: String = r.get("kind");
    GitHubConnectionRow {
        id: r.get("id"),
        workspace_id: r.get("workspace_id"),
        kind: GitHubConnectionKind::parse(&kind_str),
        name: r.get("name"),
        account_login: r.get("account_login"),
        account_avatar_url: r.get("account_avatar_url"),
        app_id: r.get("app_id"),
        app_slug: r.get("app_slug"),
        installation_id: r.get("installation_id"),
        client_id: r.get("client_id"),
        html_url: r.get("html_url"),
        secret: EncryptedSecret {
            ciphertext: r.get("secret_ciphertext"),
            nonce: r.get("secret_nonce"),
        },
        webhook_secret,
        created_at: r.get("created_at"),
    }
}

fn github_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(GITHUB_USER_AGENT)
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

#[derive(Debug, Serialize)]
struct GitHubAppJwtClaims {
    iat: i64,
    exp: i64,
    iss: String,
}

fn mint_app_jwt(app_id: i64, private_key_pem: &str) -> Result<String, String> {
    let now = Utc::now().timestamp();
    let claims = GitHubAppJwtClaims {
        iat: now - 60,
        exp: now + 9 * 60,
        iss: app_id.to_string(),
    };
    let key = EncodingKey::from_rsa_pem(private_key_pem.as_bytes())
        .map_err(|e| format!("Invalid GitHub App RSA private key: {e}"))?;
    jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &key)
        .map_err(|e| format!("Failed to sign GitHub App JWT: {e}"))
}

#[derive(Debug, Deserialize)]
struct InstallationTokenResponse {
    token: String,
}

async fn mint_installation_token(
    client: &reqwest::Client,
    app_id: i64,
    private_key_pem: &str,
    installation_id: i64,
) -> Result<String, String> {
    let jwt = mint_app_jwt(app_id, private_key_pem)?;
    let url = format!("{GITHUB_API_BASE}/app/installations/{installation_id}/access_tokens");
    let resp = client
        .post(url)
        .bearer_auth(&jwt)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("GitHub API request failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Failed to create GitHub installation token ({status}): {body}"
        ));
    }
    let parsed: InstallationTokenResponse = resp
        .json()
        .await
        .map_err(|e| format!("Invalid GitHub token JSON: {e}"))?;
    Ok(parsed.token)
}

/// Resolves a short-lived GitHub access token (for `github_app`) or decrypted PAT (for `pat`)
/// suitable for both GitHub REST API calls and private `git clone`.
pub async fn resolve_github_access_token(
    state: &AppState,
    workspace_id: Uuid,
    connection_id: Uuid,
) -> Result<(GitHubConnectionRow, String), String> {
    let conn = state
        .github
        .get(workspace_id, connection_id)
        .await?
        .ok_or_else(|| "GitHub connection not found".to_string())?;

    let aad = format!("{}:{}:github_secret", conn.workspace_id, conn.id);
    let raw_secret = state
        .secrets
        .decrypt(&conn.secret.ciphertext, &conn.secret.nonce, &aad)?;

    match conn.kind {
        GitHubConnectionKind::Pat => Ok((conn, raw_secret)),
        GitHubConnectionKind::GithubApp => {
            let app_id = conn
                .app_id
                .ok_or_else(|| "GitHub App is missing app_id".to_string())?;
            let installation_id = conn.installation_id.ok_or_else(|| {
                "GitHub App is not installed yet. Click 'Install on GitHub' first.".to_string()
            })?;
            let client = github_client()?;
            let token =
                mint_installation_token(&client, app_id, &raw_secret, installation_id).await?;
            Ok((conn, token))
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP Handlers
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct GitHubConnectionsResponse {
    pub connections: Vec<GitHubConnectionPublic>,
}

pub async fn list_github_connections(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<GitHubConnectionsResponse>, ApiErr> {
    let rows = state
        .github
        .list(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(GitHubConnectionsResponse {
        connections: rows.iter().map(GitHubConnectionRow::to_public).collect(),
    }))
}

#[derive(Debug, Deserialize)]
pub struct ConnectPatRequest {
    pub token: String,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubUserApi {
    login: String,
    avatar_url: Option<String>,
    html_url: Option<String>,
}

pub async fn connect_github_pat(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<ConnectPatRequest>,
) -> Result<(StatusCode, Json<GitHubConnectionPublic>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let token = body.token.trim();
    if token.is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "GitHub personal access token is required",
        ));
    }

    let client = github_client().map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let resp = client
        .get(format!("{GITHUB_API_BASE}/user"))
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("GitHub API unreachable: {e}")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let detail = resp.text().await.unwrap_or_default();
        return Err(err_json(
            StatusCode::UNAUTHORIZED,
            format!("GitHub rejected this token ({status}): {detail}"),
        ));
    }

    let user: GitHubUserApi = resp
        .json()
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("Invalid GitHub response: {e}")))?;

    let conn_id = Uuid::new_v4();
    let aad = format!("{}:{}:github_secret", sess.workspace.id, conn_id);
    let (ciphertext, nonce) = state
        .secrets
        .encrypt(token, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let display_name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("@{} (PAT)", user.login));

    let row = GitHubConnectionRow {
        id: conn_id,
        workspace_id: sess.workspace.id,
        kind: GitHubConnectionKind::Pat,
        name: display_name,
        account_login: user.login.clone(),
        account_avatar_url: user.avatar_url,
        app_id: None,
        app_slug: None,
        installation_id: None,
        client_id: None,
        html_url: user.html_url,
        secret: EncryptedSecret { ciphertext, nonce },
        webhook_secret: None,
        created_at: Utc::now(),
    };

    let created = state
        .github
        .create(row)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "github.connect_pat",
            "github_connection",
            created.id.to_string(),
            serde_json::json!({ "account_login": user.login }),
        )
        .await;

    Ok((StatusCode::CREATED, Json(created.to_public())))
}

pub async fn delete_github_connection(
    AuthUser(sess): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let deleted = state
        .github
        .delete(sess.workspace.id, id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(
            StatusCode::NOT_FOUND,
            "GitHub connection not found",
        ));
    }
    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "github.disconnect",
            "github_connection",
            id.to_string(),
            serde_json::json!({}),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct CreateManifestRequest {
    pub app_name: Option<String>,
    pub organization: Option<String>,
    pub frontend_origin: String,
    pub webhook_base_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CreateManifestResponse {
    pub action_url: String,
    pub manifest: serde_json::Value,
    pub state: String,
    pub connection_id: Uuid,
}

pub async fn create_github_app_manifest(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateManifestRequest>,
) -> Result<Json<CreateManifestResponse>, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let origin = body.frontend_origin.trim().trim_end_matches('/');
    if !(origin.starts_with("http://") || origin.starts_with("https://")) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "frontend_origin must be an http:// or https:// URL",
        ));
    }

    let connection_id = Uuid::new_v4();
    let short = &connection_id.to_string()[..6];
    let app_name = body
        .app_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("upberth-{short}"));

    let csrf_state = generate_token("ub_gh");
    let now = Utc::now();
    {
        let mut pending = state.pending_github_manifests.write().await;
        pending.retain(|_, v| v.expires_at > now);
        pending.insert(
            csrf_state.clone(),
            PendingManifestState {
                workspace_id: sess.workspace.id,
                connection_id,
                expires_at: now + chrono::Duration::minutes(15),
            },
        );
    }

    let default_public_url = crate::domains::effective_public_url(&state, sess.workspace.id).await;
    let webhook_base = body
        .webhook_base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if is_public_webhook_base(origin) {
                origin
            } else {
                default_public_url.as_str()
            }
        })
        .trim_end_matches('/');

    let hook_url = format!("{webhook_base}/api/v1/webhooks/github-app/{connection_id}");
    let redirect_url = format!("{origin}/settings/git?gh_manifest=1");
    let setup_url = format!("{origin}/settings/git?gh_setup=1&connection_id={connection_id}");

    let manifest = build_app_manifest(
        &app_name,
        origin,
        &redirect_url,
        &setup_url,
        is_public_webhook_base(webhook_base).then_some(hook_url.as_str()),
    );

    let org = body
        .organization
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let action_url = match org {
        Some(org_name) => {
            format!("https://github.com/organizations/{org_name}/settings/apps/new?state={csrf_state}")
        }
        None => format!("https://github.com/settings/apps/new?state={csrf_state}"),
    };

    Ok(Json(CreateManifestResponse {
        action_url,
        manifest,
        state: csrf_state,
        connection_id,
    }))
}

fn is_public_webhook_base(base_url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(base_url) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost"
        || lower == "0.0.0.0"
        || lower == "::1"
        || lower == "[::1]"
        || lower.ends_with(".local")
        || lower.ends_with(".localhost")
        || lower.starts_with("127.")
        || lower.starts_with("10.")
        || lower.starts_with("192.168.")
    {
        return false;
    }
    if let Some(rest) = lower.strip_prefix("172.") {
        if let Some(second) = rest.split('.').next().and_then(|s| s.parse::<u8>().ok()) {
            if (16..=31).contains(&second) {
                return false;
            }
        }
    }
    true
}

fn build_app_manifest(
    app_name: &str,
    origin: &str,
    redirect_url: &str,
    setup_url: &str,
    public_hook_url: Option<&str>,
) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), serde_json::json!(app_name));
    obj.insert("url".into(), serde_json::json!(origin));
    obj.insert("redirect_url".into(), serde_json::json!(redirect_url));
    obj.insert("setup_url".into(), serde_json::json!(setup_url));
    obj.insert("callback_urls".into(), serde_json::json!([redirect_url]));
    obj.insert("public".into(), serde_json::json!(false));
    obj.insert(
        "default_permissions".into(),
        serde_json::json!({
            "contents": "read",
            "metadata": "read",
            "pull_requests": "read",
            "emails": "read"
        }),
    );

    if let Some(hook_url) = public_hook_url {
        obj.insert(
            "hook_attributes".into(),
            serde_json::json!({
                "url": hook_url,
                "active": true
            }),
        );
        obj.insert(
            "default_events".into(),
            serde_json::json!(["push", "pull_request"]),
        );
    }

    serde_json::Value::Object(obj)
}

#[derive(Debug, Deserialize)]
pub struct ExchangeManifestRequest {
    pub code: String,
    pub state: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubManifestConversion {
    id: i64,
    slug: String,
    name: String,
    html_url: Option<String>,
    client_id: Option<String>,
    webhook_secret: Option<String>,
    #[serde(default)]
    events: Vec<String>,
    pem: String,
    owner: Option<GitHubOwnerApi>,
}

#[derive(Debug, Deserialize)]
struct GitHubOwnerApi {
    login: String,
    avatar_url: Option<String>,
}

pub async fn exchange_github_app_manifest(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<ExchangeManifestRequest>,
) -> Result<(StatusCode, Json<GitHubConnectionPublic>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let code = body.code.trim();
    if code.is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "code is required"));
    }

    let connection_id = if let Some(state_token) = body.state.as_deref().filter(|s| !s.is_empty()) {
        let pending = state
            .pending_github_manifests
            .write()
            .await
            .remove(state_token);
        match pending {
            Some(entry)
                if entry.workspace_id == sess.workspace.id && entry.expires_at > Utc::now() =>
            {
                entry.connection_id
            }
            _ => {
                return Err(err_json(
                    StatusCode::BAD_REQUEST,
                    "GitHub App registration state expired or invalid. Please try again.",
                ));
            }
        }
    } else {
        Uuid::new_v4()
    };

    let client = github_client().map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let resp = client
        .post(format!("{GITHUB_API_BASE}/app-manifests/{code}/conversions"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("GitHub API unreachable: {e}")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let detail = resp.text().await.unwrap_or_default();
        return Err(err_json(
            StatusCode::BAD_GATEWAY,
            format!("GitHub manifest conversion failed ({status}): {detail}"),
        ));
    }

    let converted: GitHubManifestConversion = resp
        .json()
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("Invalid GitHub JSON: {e}")))?;

    let aad = format!("{}:{}:github_secret", sess.workspace.id, connection_id);
    let (ciphertext, nonce) = state
        .secrets
        .encrypt(&converted.pem, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let webhook_secret = match converted.webhook_secret.as_deref() {
        Some(secret)
            if !secret.is_empty() && converted.events.iter().any(|event| event == "push") =>
        {
            let wh_aad = format!("{}:{}:github_webhook_secret", sess.workspace.id, connection_id);
            let (ct, n) = state
                .secrets
                .encrypt(secret, &wh_aad)
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
            Some(EncryptedSecret {
                ciphertext: ct,
                nonce: n,
            })
        }
        _ => None,
    };

    let account_login = converted
        .owner
        .as_ref()
        .map(|o| o.login.clone())
        .unwrap_or_else(|| converted.slug.clone());
    let account_avatar_url = converted.owner.and_then(|o| o.avatar_url);

    let row = GitHubConnectionRow {
        id: connection_id,
        workspace_id: sess.workspace.id,
        kind: GitHubConnectionKind::GithubApp,
        name: converted.name.clone(),
        account_login: account_login.clone(),
        account_avatar_url,
        app_id: Some(converted.id),
        app_slug: Some(converted.slug),
        installation_id: None,
        client_id: converted.client_id,
        html_url: converted.html_url,
        secret: EncryptedSecret { ciphertext, nonce },
        webhook_secret,
        created_at: Utc::now(),
    };

    let created = state
        .github
        .create(row)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "github.connect_app",
            "github_connection",
            created.id.to_string(),
            serde_json::json!({ "app_name": converted.name, "account_login": account_login }),
        )
        .await;

    Ok((StatusCode::CREATED, Json(created.to_public())))
}

#[derive(Debug, Deserialize)]
pub struct AttachInstallationRequest {
    pub installation_id: i64,
}

#[derive(Debug, Deserialize)]
struct GitHubInstallationApi {
    id: i64,
    account: Option<GitHubOwnerApi>,
}

pub async fn attach_github_app_installation(
    AuthUser(sess): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<AttachInstallationRequest>,
) -> Result<Json<GitHubConnectionPublic>, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let conn = state
        .github
        .get(sess.workspace.id, id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "GitHub connection not found"))?;

    if conn.kind != GitHubConnectionKind::GithubApp {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Only GitHub App connections have an installation_id",
        ));
    }

    let mut account_login = None;
    let mut account_avatar = None;
    if let Some(app_id) = conn.app_id {
        let aad = format!("{}:{}:github_secret", conn.workspace_id, conn.id);
        if let Ok(pem) = state
            .secrets
            .decrypt(&conn.secret.ciphertext, &conn.secret.nonce, &aad)
        {
            if let (Ok(client), Ok(jwt)) = (github_client(), mint_app_jwt(app_id, &pem)) {
                if let Ok(resp) = client
                    .get(format!(
                        "{GITHUB_API_BASE}/app/installations/{}",
                        body.installation_id
                    ))
                    .bearer_auth(&jwt)
                    .header("Accept", "application/vnd.github+json")
                    .header("X-GitHub-Api-Version", "2022-11-28")
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(inst) = resp.json::<GitHubInstallationApi>().await {
                            if let Some(acc) = inst.account {
                                account_login = Some(acc.login);
                                account_avatar = acc.avatar_url;
                            }
                        }
                    }
                }
            }
        }
    }

    let updated = state
        .github
        .set_installation(
            sess.workspace.id,
            id,
            body.installation_id,
            account_login,
            account_avatar,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "GitHub connection not found"))?;

    Ok(Json(updated.to_public()))
}

pub async fn sync_github_app_installation(
    AuthUser(sess): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<GitHubConnectionPublic>, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let conn = state
        .github
        .get(sess.workspace.id, id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "GitHub connection not found"))?;

    if conn.kind != GitHubConnectionKind::GithubApp {
        return Ok(Json(conn.to_public()));
    }

    let app_id = conn
        .app_id
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Missing GitHub App ID"))?;
    let aad = format!("{}:{}:github_secret", conn.workspace_id, conn.id);
    let pem = state
        .secrets
        .decrypt(&conn.secret.ciphertext, &conn.secret.nonce, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let jwt = mint_app_jwt(app_id, &pem).map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let client = github_client().map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let resp = client
        .get(format!("{GITHUB_API_BASE}/app/installations"))
        .bearer_auth(&jwt)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("GitHub API unreachable: {e}")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let detail = resp.text().await.unwrap_or_default();
        return Err(err_json(
            StatusCode::BAD_GATEWAY,
            format!("Failed to list GitHub App installations ({status}): {detail}"),
        ));
    }

    let installations: Vec<GitHubInstallationApi> = resp
        .json()
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("Invalid GitHub JSON: {e}")))?;

    let Some(first) = installations.into_iter().next() else {
        return Err(err_json(
            StatusCode::PRECONDITION_FAILED,
            "No GitHub installation found yet. Click 'Install on GitHub' and choose repositories first.",
        ));
    };

    let (login, avatar) = match first.account {
        Some(acc) => (Some(acc.login), acc.avatar_url),
        None => (None, None),
    };

    let updated = state
        .github
        .set_installation(sess.workspace.id, id, first.id, login, avatar)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "GitHub connection not found"))?;

    Ok(Json(updated.to_public()))
}

#[derive(Debug, Deserialize)]
pub struct ListReposQuery {
    pub q: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubRepoSummary {
    pub id: i64,
    pub name: String,
    pub full_name: String,
    pub owner: String,
    pub private: bool,
    pub default_branch: String,
    pub clone_url: String,
    pub html_url: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GitHubReposResponse {
    pub repositories: Vec<GitHubRepoSummary>,
}

#[derive(Debug, Deserialize)]
struct GitHubRepoApi {
    id: i64,
    name: String,
    full_name: String,
    owner: GitHubOwnerApi,
    private: bool,
    default_branch: Option<String>,
    clone_url: String,
    html_url: String,
    description: Option<String>,
    language: Option<String>,
    pushed_at: Option<String>,
    updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct InstallationReposWrapper {
    repositories: Vec<GitHubRepoApi>,
}

pub async fn list_github_repos(
    AuthUser(sess): AuthUser,
    Path(id): Path<Uuid>,
    Query(query): Query<ListReposQuery>,
    State(state): State<AppState>,
) -> Result<Json<GitHubReposResponse>, ApiErr> {
    let (conn, token) = resolve_github_access_token(&state, sess.workspace.id, id)
        .await
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;

    let client = github_client().map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let raw_repos: Vec<GitHubRepoApi> = match conn.kind {
        GitHubConnectionKind::GithubApp => {
            let resp = client
                .get(format!(
                    "{GITHUB_API_BASE}/installation/repositories?per_page=100"
                ))
                .bearer_auth(&token)
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .send()
                .await
                .map_err(|e| {
                    err_json(StatusCode::BAD_GATEWAY, format!("GitHub API unreachable: {e}"))
                })?;
            if !resp.status().is_success() {
                let status = resp.status();
                let detail = resp.text().await.unwrap_or_default();
                return Err(err_json(
                    StatusCode::BAD_GATEWAY,
                    format!("GitHub API error ({status}): {detail}"),
                ));
            }
            let wrapper: InstallationReposWrapper = resp.json().await.map_err(|e| {
                err_json(StatusCode::BAD_GATEWAY, format!("Invalid GitHub JSON: {e}"))
            })?;
            wrapper.repositories
        }
        GitHubConnectionKind::Pat => {
            let resp = client
                .get(format!(
                    "{GITHUB_API_BASE}/user/repos?sort=pushed&direction=desc&per_page=100&affiliation=owner,collaborator,organization_member"
                ))
                .bearer_auth(&token)
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .send()
                .await
                .map_err(|e| {
                    err_json(StatusCode::BAD_GATEWAY, format!("GitHub API unreachable: {e}"))
                })?;
            if !resp.status().is_success() {
                let status = resp.status();
                let detail = resp.text().await.unwrap_or_default();
                return Err(err_json(
                    StatusCode::BAD_GATEWAY,
                    format!("GitHub API error ({status}): {detail}"),
                ));
            }
            resp.json().await.map_err(|e| {
                err_json(StatusCode::BAD_GATEWAY, format!("Invalid GitHub JSON: {e}"))
            })?
        }
    };

    let needle = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut repositories: Vec<GitHubRepoSummary> = raw_repos
        .into_iter()
        .map(|r| GitHubRepoSummary {
            id: r.id,
            name: r.name,
            full_name: r.full_name,
            owner: r.owner.login,
            private: r.private,
            default_branch: r.default_branch.unwrap_or_else(|| "main".into()),
            clone_url: r.clone_url,
            html_url: r.html_url,
            description: r.description,
            language: r.language,
            updated_at: r.pushed_at.or(r.updated_at),
        })
        .filter(|r| match &needle {
            Some(q) => {
                r.full_name.to_lowercase().contains(q)
                    || r.description
                        .as_deref()
                        .map(|d| d.to_lowercase().contains(q))
                        .unwrap_or(false)
            }
            None => true,
        })
        .collect();

    repositories.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

    Ok(Json(GitHubReposResponse { repositories }))
}

#[derive(Debug, Deserialize)]
pub struct BranchesQuery {
    #[serde(rename = "ref")]
    pub git_ref: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct GitHubRepoInspectResponse {
    pub branches: Vec<String>,
    pub detected_strategy: Option<String>,
    pub dockerfile_path: Option<String>,
    pub compose_path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubBranchApi {
    name: String,
}

#[derive(Debug, Deserialize)]
struct GitHubContentApi {
    name: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Serialize)]
pub struct BuildFilePreview {
    path: String,
    git_ref: String,
    pub(crate) content: String,
}

pub async fn preview_build_file(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<
    (
        [(header::HeaderName, &'static str); 1],
        Json<BuildFilePreview>,
    ),
    ApiErr,
> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|_| {
            err_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not load application",
            )
        })?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    let path = match app.build_strategy {
        BuildStrategy::Dockerfile => app.dockerfile_path.as_deref().unwrap_or("Dockerfile"),
        BuildStrategy::Compose => app.compose_path.as_deref().unwrap_or("docker-compose.yml"),
        BuildStrategy::PrebuiltImage | BuildStrategy::Nixpacks | BuildStrategy::Railpack => {
            return Err(err_json(
                StatusCode::NOT_FOUND,
                "This application does not use a Dockerfile or Compose file",
            ));
        }
    };
    let content = read_repository_file(&state, &app, path).await?;
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(BuildFilePreview {
            path: path.into(),
            git_ref: app.git_branch.as_deref().unwrap_or("main").into(),
            content,
        }),
    ))
}

pub(crate) async fn read_repository_file(
    state: &AppState,
    app: &crate::models::ApplicationRecord,
    path: &str,
) -> Result<String, ApiErr> {
    const RAW_MEDIA_TYPE: &str = "application/vnd.github.raw+json";
    const MAX_FILE_BYTES: usize = 256 * 1024;

    let repo_url = app.git_repository.as_deref().unwrap_or_default();
    let unsupported_repo = || {
        err_json(
            StatusCode::BAD_REQUEST,
            "Repository file discovery supports GitHub repositories",
        )
    };
    let repo_url = if let Some(repo) = repo_url.strip_prefix("git@github.com:") {
        format!("ssh://git@github.com/{repo}")
    } else {
        repo_url.to_string()
    };
    let repo_url = reqwest::Url::parse(&repo_url).map_err(|_| unsupported_repo())?;
    let (owner, repo) = repo_url
        .path()
        .trim_matches('/')
        .split_once('/')
        .ok_or_else(unsupported_repo)?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    if repo_url.host_str() != Some("github.com")
        || [owner, repo].iter().any(|part| {
            part.is_empty()
                || *part == "."
                || *part == ".."
                || !part
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.'))
        })
    {
        return Err(unsupported_repo());
    }

    if path.starts_with('/') || path.contains('\\') || path.split('/').any(|part| part == "..") {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Build file path must be relative to the repository",
        ));
    }
    let mut url = reqwest::Url::parse(GITHUB_API_BASE).expect("valid GitHub API URL");
    {
        let mut segments = url
            .path_segments_mut()
            .expect("GitHub API URL has path segments");
        segments.extend(["repos", owner, repo, "contents"]);
        for part in path.split('/').filter(|part| !matches!(*part, "" | ".")) {
            segments.push(part);
        }
    }

    let git_ref = app.git_branch.as_deref().unwrap_or("main");
    let upstream_error = || {
        err_json(
            StatusCode::BAD_GATEWAY,
            "Could not load the build file from GitHub",
        )
    };
    let mut request = github_client()
        .map_err(|_| upstream_error())?
        .get(url)
        .query(&[("ref", git_ref)])
        .header(header::ACCEPT, RAW_MEDIA_TYPE)
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(connection_id) = app.github_connection_id {
        let (_, token) = resolve_github_access_token(state, app.workspace_id, connection_id)
            .await
            .map_err(|_| {
                err_json(
                    StatusCode::BAD_REQUEST,
                    "Check this application's GitHub connection",
                )
            })?;
        request = request.bearer_auth(token);
    }

    let mut response = request.send().await.map_err(|_| upstream_error())?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(err_json(
            StatusCode::NOT_FOUND,
            "Build file not found. Check the branch, file path, and repository access.",
        ));
    }
    if !response.status().is_success() {
        return Err(upstream_error());
    }
    if response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| value.split(';').next() != Some(RAW_MEDIA_TYPE))
    {
        return Err(err_json(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The configured path must point to a build file",
        ));
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| upstream_error())? {
        if bytes.len() + chunk.len() > MAX_FILE_BYTES {
            return Err(err_json(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Files over 256 KB cannot be previewed",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(|_| {
        err_json(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The build file must be UTF-8 text",
        )
    })
}

pub async fn inspect_github_repo(
    AuthUser(sess): AuthUser,
    Path((id, owner, repo)): Path<(Uuid, String, String)>,
    Query(query): Query<BranchesQuery>,
    State(state): State<AppState>,
) -> Result<Json<GitHubRepoInspectResponse>, ApiErr> {
    let (_conn, token) = resolve_github_access_token(&state, sess.workspace.id, id)
        .await
        .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;

    let client = github_client().map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let branches_resp = client
        .get(format!(
            "{GITHUB_API_BASE}/repos/{owner}/{repo}/branches?per_page=100"
        ))
        .bearer_auth(&token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| err_json(StatusCode::BAD_GATEWAY, format!("GitHub API unreachable: {e}")))?;

    let branches: Vec<String> = if branches_resp.status().is_success() {
        branches_resp
            .json::<Vec<GitHubBranchApi>>()
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|b| b.name)
            .collect()
    } else {
        Vec::new()
    };

    // Inspect root directory to auto-detect Dockerfile / docker-compose
    let contents_url = match query.git_ref.as_deref().filter(|r| !r.trim().is_empty()) {
        Some(git_ref) => format!("{GITHUB_API_BASE}/repos/{owner}/{repo}/contents?ref={git_ref}"),
        None => format!("{GITHUB_API_BASE}/repos/{owner}/{repo}/contents"),
    };

    let mut dockerfile_path = None;
    let mut compose_path = None;
    if let Ok(resp) = client
        .get(contents_url)
        .bearer_auth(&token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(items) = resp.json::<Vec<GitHubContentApi>>().await {
                for item in items {
                    if item.kind != "file" {
                        continue;
                    }
                    let lower = item.name.to_lowercase();
                    if lower == "dockerfile" || lower.starts_with("dockerfile.") {
                        if dockerfile_path.is_none() || lower == "dockerfile" {
                            dockerfile_path = Some(item.name);
                        }
                    } else if matches!(
                        lower.as_str(),
                        "docker-compose.yml"
                            | "docker-compose.yaml"
                            | "compose.yml"
                            | "compose.yaml"
                    ) && compose_path.is_none()
                    {
                        compose_path = Some(item.name);
                    }
                }
            }
        }
    }

    let detected_strategy = if dockerfile_path.is_some() {
        Some("dockerfile".to_string())
    } else if compose_path.is_some() {
        Some("compose".to_string())
    } else {
        None
    };

    Ok(Json(GitHubRepoInspectResponse {
        branches,
        detected_strategy,
        dockerfile_path,
        compose_path,
    }))
}

#[derive(Debug, Deserialize)]
struct GitHubAppWebhookRepo {
    full_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubAppWebhookPayload {
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    after: Option<String>,
    repository: Option<GitHubAppWebhookRepo>,
    head_commit: Option<GitHubAppWebhookCommit>,
    installation: Option<GitHubAppWebhookInstallation>,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    commits: Vec<GitHubAppWebhookCommitFiles>,
}

#[derive(Debug, Deserialize)]
struct GitHubAppWebhookCommitFiles {
    #[serde(default)]
    added: Vec<String>,
    #[serde(default)]
    modified: Vec<String>,
    #[serde(default)]
    removed: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubAppWebhookInstallation {
    id: i64,
}

#[derive(Debug, Deserialize)]
struct GitHubAppWebhookCommit {
    id: Option<String>,
    message: Option<String>,
}

/// Receives signed webhooks for a GitHub App connection and triggers deploys
/// on matching linked applications (matching repo + tracked branch).
pub async fn github_app_webhook(
    Path(connection_id): Path<Uuid>,
    headers: HeaderMap,
    State(state): State<AppState>,
    body: Bytes,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiErr> {
    let conn = state
        .github
        .get_by_id(connection_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "GitHub connection not found"))?;

    let Some(wh) = conn
        .webhook_secret
        .as_ref()
        .filter(|_| conn.kind == GitHubConnectionKind::GithubApp)
    else {
        return Err(err_json(
            StatusCode::PRECONDITION_FAILED,
            "GitHub App webhook is not configured",
        ));
    };
    let wh_aad = format!("{}:{}:github_webhook_secret", conn.workspace_id, conn.id);
    let secret = state
        .secrets
        .decrypt(&wh.ciphertext, &wh.nonce, &wh_aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let sig = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !verify_github_signature(&secret, &body, sig) {
        return Err(err_json(
            StatusCode::UNAUTHORIZED,
            "Invalid GitHub App webhook signature",
        ));
    }

    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if event == "ping" {
        return Ok((
            StatusCode::OK,
            Json(serde_json::json!({ "ok": true, "event": "ping" })),
        ));
    }
    if !matches!(event, "push" | "pull_request") {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "ignored": true, "event": event })),
        ));
    }

    let payload: GitHubAppWebhookPayload = serde_json::from_slice(&body)
        .map_err(|_| err_json(StatusCode::BAD_REQUEST, "Invalid GitHub webhook JSON"))?;
    if !conn.automatic_webhook()
        || payload.installation.map(|installation| installation.id) != conn.installation_id
        || payload.deleted
    {
        return Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "ignored": true }))));
    }
    let Some(repo_full_name) = payload.repository.and_then(|r| r.full_name) else {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "ignored": true, "reason": "missing_repository" })),
        ));
    };

    let apps = state
        .repo
        .list_applications(conn.workspace_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let changed_files: Vec<String> = payload
        .commits
        .iter()
        .flat_map(|c| {
            c.added
                .iter()
                .chain(c.modified.iter())
                .chain(c.removed.iter())
                .cloned()
        })
        .collect();

    let mut triggered = Vec::new();
    for app in apps {
        if app.github_connection_id != Some(conn.id) {
            continue;
        }
        let matches_repo = app
            .github_repo_full_name
            .as_deref()
            .map(|r| r.eq_ignore_ascii_case(&repo_full_name))
            .unwrap_or(false);
        if !matches_repo {
            continue;
        }
        if event == "pull_request" {
            if let Err((status, response)) = handle_github_pull_request(&state, &app, &body).await {
                tracing::warn!(app_id = %app.id, %status, error = %response.0, "GitHub App preview webhook failed");
            }
            continue;
        }
        let tracked_branch = app.git_branch.as_deref().unwrap_or("main");
        let expected_ref = format!("refs/heads/{tracked_branch}");
        if payload.git_ref.as_deref() != Some(expected_ref.as_str()) {
            continue;
        }
        if !crate::routes::matches_watch_paths(&app.watch_paths, &changed_files) {
            continue;
        }

        let commit_sha = payload
            .head_commit
            .as_ref()
            .and_then(|c| c.id.clone())
            .or_else(|| payload.after.clone());
        let commit_message = payload
            .head_commit
            .as_ref()
            .and_then(|c| c.message.clone());

        if let Ok(dep) = dispatch_application_deploy(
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
        .await
        {
            triggered.push(dep.id);
        }
    }

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "triggered_deployments": triggered,
            "count": triggered.len(),
        })),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::ServerConfig, repo::Repository};

    fn test_state() -> AppState {
        AppState::new(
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
        )
    }

    #[tokio::test]
    async fn github_store_crud_and_pat_token_resolution() {
        let state = test_state();
        let ws = Uuid::new_v4();
        let conn_id = Uuid::new_v4();
        let aad = format!("{ws}:{conn_id}:github_secret");
        let (ct, nonce) = state.secrets.encrypt("ghp_example_token_123", &aad).unwrap();

        let created = state
            .github
            .create(GitHubConnectionRow {
                id: conn_id,
                workspace_id: ws,
                kind: GitHubConnectionKind::Pat,
                name: "@octocat (PAT)".into(),
                account_login: "octocat".into(),
                account_avatar_url: None,
                app_id: None,
                app_slug: None,
                installation_id: None,
                client_id: None,
                html_url: Some("https://github.com/octocat".into()),
                secret: EncryptedSecret {
                    ciphertext: ct,
                    nonce,
                },
                webhook_secret: None,
                created_at: Utc::now(),
            })
            .await
            .unwrap();

        assert_eq!(created.to_public().status, "ready");
        let list = state.github.list(ws).await.unwrap();
        assert_eq!(list.len(), 1);

        let (_conn, resolved) = resolve_github_access_token(&state, ws, conn_id)
            .await
            .unwrap();
        assert_eq!(resolved, "ghp_example_token_123");

        assert!(state.github.delete(ws, conn_id).await.unwrap());
        assert!(state.github.list(ws).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn github_app_pending_install_transitions_to_ready() {
        let state = test_state();
        let ws = Uuid::new_v4();
        let conn_id = Uuid::new_v4();
        let aad = format!("{ws}:{conn_id}:github_secret");
        let (ct, nonce) = state.secrets.encrypt("fake-pem", &aad).unwrap();

        let created = state
            .github
            .create(GitHubConnectionRow {
                id: conn_id,
                workspace_id: ws,
                kind: GitHubConnectionKind::GithubApp,
                name: "upberth-dev".into(),
                account_login: "octocat".into(),
                account_avatar_url: None,
                app_id: Some(12345),
                app_slug: Some("upberth-dev".into()),
                installation_id: None,
                client_id: Some("Iv1.abc".into()),
                html_url: Some("https://github.com/apps/upberth-dev".into()),
                secret: EncryptedSecret {
                    ciphertext: ct,
                    nonce,
                },
                webhook_secret: None,
                created_at: Utc::now(),
            })
            .await
            .unwrap();

        let pub_before = created.to_public();
        assert_eq!(pub_before.status, "pending_install");
        assert!(pub_before
            .install_url
            .unwrap()
            .contains("https://github.com/apps/upberth-dev/installations/new"));

        let updated = state
            .github
            .set_installation(ws, conn_id, 999888, Some("my-org".into()), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.to_public().status, "ready");
        assert_eq!(updated.account_login, "my-org");
    }

    #[tokio::test]
    async fn github_app_push_dispatches_only_for_the_linked_branch_and_installation() {
        use crate::repo::CreateApplicationInput;
        use hmac::{Hmac, Mac};
        use sha2::Sha256;

        let state = test_state();
        let workspace_id = Uuid::new_v4();
        let connection_id = Uuid::new_v4();
        let signing_secret = "test-signing-secret";
        let aad = format!("{workspace_id}:{connection_id}:github_webhook_secret");
        let (ciphertext, nonce) = state.secrets.encrypt(signing_secret, &aad).unwrap();
        let webhook_secret = EncryptedSecret { ciphertext, nonce };
        state
            .github
            .create(GitHubConnectionRow {
                id: connection_id,
                workspace_id,
                kind: GitHubConnectionKind::GithubApp,
                name: "Upberth".into(),
                account_login: "test".into(),
                account_avatar_url: None,
                app_id: Some(1),
                app_slug: None,
                installation_id: Some(123),
                client_id: None,
                html_url: None,
                secret: webhook_secret.clone(),
                webhook_secret: Some(webhook_secret),
                created_at: Utc::now(),
            })
            .await
            .unwrap();
        let project = state
            .repo
            .create_project(workspace_id, "Test", "")
            .await
            .unwrap();
        state
            .repo
            .create_application(CreateApplicationInput {
                workspace_id,
                project_id: project.id,
                environment_id: project.default_environment_id,
                node_id: None,
                slug: "test".into(),
                name: "Test".into(),
                build_strategy: upberth_protocol::BuildStrategy::Dockerfile,
                git_repository: Some("https://github.com/test/repo.git".into()),
                git_branch: Some("main".into()),
                github_connection_id: Some(connection_id),
                github_repo_full_name: Some("test/repo".into()),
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

        for (repository, branch, installation, signed, expected_count) in [
            ("test/repo", "main", 123, false, None),
            ("test/repo", "main", 999, true, None),
            ("test/other", "main", 123, true, Some(0)),
            ("test/repo", "feature", 123, true, Some(0)),
            ("Test/Repo", "main", 123, true, Some(1)),
        ] {
            let payload = serde_json::json!({
                "repository": { "full_name": repository },
                "ref": format!("refs/heads/{branch}"),
                "after": "abc1234",
                "installation": { "id": installation },
            });
            let body = Bytes::from(payload.to_string());
            let mut headers = HeaderMap::new();
            headers.insert("x-github-event", "push".parse().unwrap());
            if signed {
                let mut mac = Hmac::<Sha256>::new_from_slice(signing_secret.as_bytes()).unwrap();
                mac.update(&body);
                let signature = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));
                headers.insert("x-hub-signature-256", signature.parse().unwrap());
            }
            let result =
                github_app_webhook(Path(connection_id), headers, State(state.clone()), body).await;
            if !signed {
                assert_eq!(result.unwrap_err().0, StatusCode::UNAUTHORIZED);
            } else {
                let (status, Json(response)) = result.unwrap();
                assert_eq!(status, StatusCode::ACCEPTED);
                assert_eq!(response["count"].as_u64(), expected_count);
            }
        }
    }

    #[test]
    fn manifest_omits_hook_attributes_for_local_urls() {
        assert!(!is_public_webhook_base("http://127.0.0.1:8080"));
        assert!(!is_public_webhook_base("https://localhost:3000"));
        assert!(!is_public_webhook_base("https://192.168.1.10"));
        assert!(is_public_webhook_base("https://upberth.example.com"));

        let local_manifest = build_app_manifest(
            "upberth-dev",
            "http://localhost:3000",
            "http://localhost:3000/settings/git?gh_manifest=1",
            "http://localhost:3000/settings/git?gh_setup=1",
            None,
        );
        assert!(local_manifest.get("hook_attributes").is_none());
        assert!(local_manifest.get("default_events").is_none());

        let pub_manifest = build_app_manifest(
            "upberth-prod",
            "https://upberth.example.com",
            "https://upberth.example.com/settings/git?gh_manifest=1",
            "https://upberth.example.com/settings/git?gh_setup=1",
            Some("https://upberth.example.com/api/v1/webhooks/github-app/123"),
        );
        assert_eq!(pub_manifest["hook_attributes"]["active"], true);
    }
}
