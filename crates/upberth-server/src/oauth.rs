use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{delete, get, post},
    Form, Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::{generate_token, sha256_hex},
    models::AuthenticatedSession,
    state::AppState,
};

pub const ACCESS_TOKEN_TTL_SECS: i64 = 3600;
pub const REFRESH_TOKEN_TTL_DAYS: i64 = 30;
pub const AUTH_CODE_TTL_SECS: i64 = 300;

type ApiErr = (StatusCode, Json<Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(json!({ "error": msg.into() })))
}

fn oauth_err(status: StatusCode, code: &str, description: impl Into<String>) -> ApiErr {
    (
        status,
        Json(json!({
            "error": code,
            "error_description": description.into(),
        })),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthClientRecord {
    pub id: Uuid,
    pub client_id: String,
    pub client_name: String,
    pub redirect_uris: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthGrantRecord {
    pub id: Uuid,
    pub client_id: String,
    pub user_id: Uuid,
    pub active_workspace_id: Uuid,
    pub family_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct OAuthAuthCodeRecord {
    pub code_hash: String,
    pub grant_id: Uuid,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub resource: Option<String>,
    pub expires_at: DateTime<Utc>,
    pub consumed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct OAuthTokenRecord {
    pub id: Uuid,
    pub grant_id: Uuid,
    pub kind: String,
    pub token_hash: String,
    pub parent_id: Option<Uuid>,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectedOAuthClientPublic {
    pub grant_id: Uuid,
    pub client_id: String,
    pub client_name: String,
    pub active_workspace_id: Uuid,
    pub active_workspace_name: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Default)]
struct MemOAuthStore {
    clients: HashMap<String, OAuthClientRecord>,
    grants: HashMap<Uuid, OAuthGrantRecord>,
    codes: HashMap<String, OAuthAuthCodeRecord>,
    tokens: HashMap<String, OAuthTokenRecord>,
}

#[derive(Clone)]
pub struct OAuthStore {
    pg: Option<PgPool>,
    mem: Arc<RwLock<MemOAuthStore>>,
}

impl OAuthStore {
    pub fn from_pool(pg: Option<PgPool>) -> Self {
        Self {
            pg,
            mem: Arc::new(RwLock::new(MemOAuthStore::default())),
        }
    }

    pub async fn create_client(
        &self,
        client_name: String,
        redirect_uris: Vec<String>,
    ) -> Result<OAuthClientRecord, String> {
        let now = Utc::now();
        let rec = OAuthClientRecord {
            id: Uuid::new_v4(),
            client_id: generate_token("ub_client"),
            client_name,
            redirect_uris,
            created_at: now,
            last_used_at: None,
        };
        if let Some(pool) = &self.pg {
            sqlx::query(
                "INSERT INTO oauth_clients (id, client_id, client_name, redirect_uris, created_at)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(rec.id)
            .bind(&rec.client_id)
            .bind(&rec.client_name)
            .bind(serde_json::to_value(&rec.redirect_uris).unwrap_or_else(|_| json!([])))
            .bind(rec.created_at)
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
        } else {
            self.mem
                .write()
                .await
                .clients
                .insert(rec.client_id.clone(), rec.clone());
        }
        Ok(rec)
    }

    pub async fn get_client(&self, client_id: &str) -> Result<Option<OAuthClientRecord>, String> {
        if let Some(pool) = &self.pg {
            let row = sqlx::query(
                "SELECT id, client_id, client_name, redirect_uris, created_at, last_used_at
                 FROM oauth_clients WHERE client_id = $1",
            )
            .bind(client_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok(row.map(|r| {
                let uris_val: Value = r.get("redirect_uris");
                let redirect_uris: Vec<String> =
                    serde_json::from_value(uris_val).unwrap_or_default();
                OAuthClientRecord {
                    id: r.get("id"),
                    client_id: r.get("client_id"),
                    client_name: r.get("client_name"),
                    redirect_uris,
                    created_at: r.get("created_at"),
                    last_used_at: r.get("last_used_at"),
                }
            }))
        } else {
            Ok(self.mem.read().await.clients.get(client_id).cloned())
        }
    }

    pub async fn create_grant_and_code(
        &self,
        client_id: &str,
        user_id: Uuid,
        workspace_id: Uuid,
        redirect_uri: &str,
        code_challenge: &str,
        resource: Option<&str>,
    ) -> Result<String, String> {
        let now = Utc::now();
        let grant = OAuthGrantRecord {
            id: Uuid::new_v4(),
            client_id: client_id.to_string(),
            user_id,
            active_workspace_id: workspace_id,
            family_id: Uuid::new_v4(),
            created_at: now,
            last_used_at: None,
            revoked_at: None,
        };
        let raw_code = generate_token("ub_code");
        let code = OAuthAuthCodeRecord {
            code_hash: sha256_hex(&raw_code),
            grant_id: grant.id,
            redirect_uri: redirect_uri.to_string(),
            code_challenge: code_challenge.to_string(),
            resource: resource.map(String::from),
            expires_at: now + Duration::seconds(AUTH_CODE_TTL_SECS),
            consumed_at: None,
        };

        if let Some(pool) = &self.pg {
            let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
            sqlx::query(
                "INSERT INTO oauth_grants (id, client_id, user_id, active_workspace_id, family_id, created_at)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(grant.id)
            .bind(&grant.client_id)
            .bind(grant.user_id)
            .bind(grant.active_workspace_id)
            .bind(grant.family_id)
            .bind(grant.created_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            sqlx::query(
                "INSERT INTO oauth_authorization_codes
                 (code_hash, grant_id, redirect_uri, code_challenge, resource, expires_at)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(&code.code_hash)
            .bind(code.grant_id)
            .bind(&code.redirect_uri)
            .bind(&code.code_challenge)
            .bind(&code.resource)
            .bind(code.expires_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            tx.commit().await.map_err(|e| e.to_string())?;
        } else {
            let mut mem = self.mem.write().await;
            mem.grants.insert(grant.id, grant);
            mem.codes.insert(code.code_hash.clone(), code);
        }
        Ok(raw_code)
    }

    pub async fn consume_code_and_issue_tokens(
        &self,
        raw_code: &str,
        client_id: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<(String, String, i64), ApiErr> {
        let code_hash = sha256_hex(raw_code);
        let now = Utc::now();

        let (code, grant) = if let Some(pool) = &self.pg {
            let row = sqlx::query(
                "SELECT c.code_hash, c.grant_id, c.redirect_uri, c.code_challenge, c.resource,
                        c.expires_at, c.consumed_at,
                        g.client_id, g.user_id, g.active_workspace_id, g.family_id,
                        g.created_at, g.last_used_at, g.revoked_at
                 FROM oauth_authorization_codes c
                 JOIN oauth_grants g ON g.id = c.grant_id
                 WHERE c.code_hash = $1",
            )
            .bind(&code_hash)
            .fetch_optional(pool)
            .await
            .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            let Some(r) = row else {
                return Err(oauth_err(StatusCode::BAD_REQUEST, "invalid_grant", "Authorization code not found"));
            };
            (
                OAuthAuthCodeRecord {
                    code_hash: r.get("code_hash"),
                    grant_id: r.get("grant_id"),
                    redirect_uri: r.get("redirect_uri"),
                    code_challenge: r.get("code_challenge"),
                    resource: r.get("resource"),
                    expires_at: r.get("expires_at"),
                    consumed_at: r.get("consumed_at"),
                },
                OAuthGrantRecord {
                    id: r.get("grant_id"),
                    client_id: r.get("client_id"),
                    user_id: r.get("user_id"),
                    active_workspace_id: r.get("active_workspace_id"),
                    family_id: r.get("family_id"),
                    created_at: r.get("created_at"),
                    last_used_at: r.get("last_used_at"),
                    revoked_at: r.get("revoked_at"),
                },
            )
        } else {
            let mem = self.mem.read().await;
            let Some(code) = mem.codes.get(&code_hash).cloned() else {
                return Err(oauth_err(StatusCode::BAD_REQUEST, "invalid_grant", "Authorization code not found"));
            };
            let Some(grant) = mem.grants.get(&code.grant_id).cloned() else {
                return Err(oauth_err(StatusCode::BAD_REQUEST, "invalid_grant", "Grant not found"));
            };
            (code, grant)
        };

        if code.consumed_at.is_some() {
            // Replay detected: revoke the entire grant family.
            let _ = self.revoke_grant_by_id(grant.id).await;
            return Err(oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_grant",
                "Authorization code was already used",
            ));
        }
        if code.expires_at < now || grant.revoked_at.is_some() {
            return Err(oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_grant",
                "Authorization code expired or revoked",
            ));
        }
        if grant.client_id != client_id || code.redirect_uri != redirect_uri {
            return Err(oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_grant",
                "Client or redirect URI mismatch",
            ));
        }
        if !verify_pkce_s256(code_verifier, &code.code_challenge) {
            return Err(oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_grant",
                "Invalid PKCE code_verifier",
            ));
        }

        let access_raw = generate_token("ub_oauth");
        let refresh_raw = generate_token("ub_refresh");
        let access_rec = OAuthTokenRecord {
            id: Uuid::new_v4(),
            grant_id: grant.id,
            kind: "access".into(),
            token_hash: sha256_hex(&access_raw),
            parent_id: None,
            expires_at: now + Duration::seconds(ACCESS_TOKEN_TTL_SECS),
            revoked_at: None,
            created_at: now,
        };
        let refresh_rec = OAuthTokenRecord {
            id: Uuid::new_v4(),
            grant_id: grant.id,
            kind: "refresh".into(),
            token_hash: sha256_hex(&refresh_raw),
            parent_id: None,
            expires_at: now + Duration::days(REFRESH_TOKEN_TTL_DAYS),
            revoked_at: None,
            created_at: now,
        };

        if let Some(pool) = &self.pg {
            let mut tx = pool
                .begin()
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            let updated = sqlx::query(
                "UPDATE oauth_authorization_codes SET consumed_at = $1
                 WHERE code_hash = $2 AND consumed_at IS NULL",
            )
            .bind(now)
            .bind(&code_hash)
            .execute(&mut *tx)
            .await
            .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            if updated.rows_affected() == 0 {
                return Err(oauth_err(
                    StatusCode::BAD_REQUEST,
                    "invalid_grant",
                    "Authorization code was already used",
                ));
            }
            for tok in [&access_rec, &refresh_rec] {
                sqlx::query(
                    "INSERT INTO oauth_tokens (id, grant_id, kind, token_hash, parent_id, expires_at, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)",
                )
                .bind(tok.id)
                .bind(tok.grant_id)
                .bind(&tok.kind)
                .bind(&tok.token_hash)
                .bind(tok.parent_id)
                .bind(tok.expires_at)
                .bind(tok.created_at)
                .execute(&mut *tx)
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            }
            sqlx::query("UPDATE oauth_grants SET last_used_at = $1 WHERE id = $2")
                .bind(now)
                .bind(grant.id)
                .execute(&mut *tx)
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            sqlx::query("UPDATE oauth_clients SET last_used_at = $1 WHERE client_id = $2")
                .bind(now)
                .bind(&grant.client_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            tx.commit()
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
        } else {
            let mut mem = self.mem.write().await;
            if let Some(c) = mem.codes.get_mut(&code_hash) {
                if c.consumed_at.is_some() {
                    return Err(oauth_err(
                        StatusCode::BAD_REQUEST,
                        "invalid_grant",
                        "Authorization code was already used",
                    ));
                }
                c.consumed_at = Some(now);
            }
            if let Some(g) = mem.grants.get_mut(&grant.id) {
                g.last_used_at = Some(now);
            }
            if let Some(cl) = mem.clients.get_mut(&grant.client_id) {
                cl.last_used_at = Some(now);
            }
            mem.tokens.insert(access_rec.token_hash.clone(), access_rec);
            mem.tokens.insert(refresh_rec.token_hash.clone(), refresh_rec);
        }

        Ok((access_raw, refresh_raw, ACCESS_TOKEN_TTL_SECS))
    }

    pub async fn rotate_refresh_token(
        &self,
        raw_refresh: &str,
        client_id: Option<&str>,
    ) -> Result<(String, String, i64), ApiErr> {
        let token_hash = sha256_hex(raw_refresh);
        let now = Utc::now();

        let (tok, grant) = if let Some(pool) = &self.pg {
            let row = sqlx::query(
                "SELECT t.id, t.grant_id, t.kind, t.token_hash, t.parent_id, t.expires_at,
                        t.revoked_at, t.created_at,
                        g.client_id, g.user_id, g.active_workspace_id, g.family_id,
                        g.created_at AS g_created_at, g.last_used_at AS g_last_used_at,
                        g.revoked_at AS g_revoked_at
                 FROM oauth_tokens t
                 JOIN oauth_grants g ON g.id = t.grant_id
                 WHERE t.token_hash = $1 AND t.kind = 'refresh'",
            )
            .bind(&token_hash)
            .fetch_optional(pool)
            .await
            .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            let Some(r) = row else {
                return Err(oauth_err(StatusCode::BAD_REQUEST, "invalid_grant", "Refresh token not found"));
            };
            (
                OAuthTokenRecord {
                    id: r.get("id"),
                    grant_id: r.get("grant_id"),
                    kind: r.get("kind"),
                    token_hash: r.get("token_hash"),
                    parent_id: r.get("parent_id"),
                    expires_at: r.get("expires_at"),
                    revoked_at: r.get("revoked_at"),
                    created_at: r.get("created_at"),
                },
                OAuthGrantRecord {
                    id: r.get("grant_id"),
                    client_id: r.get("client_id"),
                    user_id: r.get("user_id"),
                    active_workspace_id: r.get("active_workspace_id"),
                    family_id: r.get("family_id"),
                    created_at: r.get("g_created_at"),
                    last_used_at: r.get("g_last_used_at"),
                    revoked_at: r.get("g_revoked_at"),
                },
            )
        } else {
            let mem = self.mem.read().await;
            let Some(tok) = mem
                .tokens
                .get(&token_hash)
                .filter(|t| t.kind == "refresh")
                .cloned()
            else {
                return Err(oauth_err(StatusCode::BAD_REQUEST, "invalid_grant", "Refresh token not found"));
            };
            let Some(grant) = mem.grants.get(&tok.grant_id).cloned() else {
                return Err(oauth_err(StatusCode::BAD_REQUEST, "invalid_grant", "Grant not found"));
            };
            (tok, grant)
        };

        if let Some(cid) = client_id.filter(|v| !v.is_empty()) {
            if grant.client_id != cid {
                return Err(oauth_err(
                    StatusCode::BAD_REQUEST,
                    "invalid_grant",
                    "Refresh token does not belong to this client",
                ));
            }
        }
        // Reuse of a revoked refresh token revokes the entire grant family!
        if tok.revoked_at.is_some() {
            let _ = self.revoke_grant_by_id(grant.id).await;
            return Err(oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_grant",
                "Refresh token reuse detected; session revoked",
            ));
        }
        if tok.expires_at < now || grant.revoked_at.is_some() {
            return Err(oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_grant",
                "Refresh token expired or revoked",
            ));
        }

        let access_raw = generate_token("ub_oauth");
        let refresh_raw = generate_token("ub_refresh");
        let access_rec = OAuthTokenRecord {
            id: Uuid::new_v4(),
            grant_id: grant.id,
            kind: "access".into(),
            token_hash: sha256_hex(&access_raw),
            parent_id: Some(tok.id),
            expires_at: now + Duration::seconds(ACCESS_TOKEN_TTL_SECS),
            revoked_at: None,
            created_at: now,
        };
        let refresh_rec = OAuthTokenRecord {
            id: Uuid::new_v4(),
            grant_id: grant.id,
            kind: "refresh".into(),
            token_hash: sha256_hex(&refresh_raw),
            parent_id: Some(tok.id),
            expires_at: now + Duration::days(REFRESH_TOKEN_TTL_DAYS),
            revoked_at: None,
            created_at: now,
        };

        if let Some(pool) = &self.pg {
            let mut tx = pool
                .begin()
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            let updated = sqlx::query(
                "UPDATE oauth_tokens SET revoked_at = $1 WHERE id = $2 AND revoked_at IS NULL",
            )
            .bind(now)
            .bind(tok.id)
            .execute(&mut *tx)
            .await
            .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            if updated.rows_affected() == 0 {
                drop(tx);
                let _ = self.revoke_grant_by_id(grant.id).await;
                return Err(oauth_err(
                    StatusCode::BAD_REQUEST,
                    "invalid_grant",
                    "Refresh token reuse detected; session revoked",
                ));
            }
            for new_tok in [&access_rec, &refresh_rec] {
                sqlx::query(
                    "INSERT INTO oauth_tokens (id, grant_id, kind, token_hash, parent_id, expires_at, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)",
                )
                .bind(new_tok.id)
                .bind(new_tok.grant_id)
                .bind(&new_tok.kind)
                .bind(&new_tok.token_hash)
                .bind(new_tok.parent_id)
                .bind(new_tok.expires_at)
                .bind(new_tok.created_at)
                .execute(&mut *tx)
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            }
            sqlx::query("UPDATE oauth_grants SET last_used_at = $1 WHERE id = $2")
                .bind(now)
                .bind(grant.id)
                .execute(&mut *tx)
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
            tx.commit()
                .await
                .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e.to_string()))?;
        } else {
            let mut mem = self.mem.write().await;
            if let Some(old) = mem.tokens.get_mut(&token_hash) {
                if old.revoked_at.is_some() {
                    drop(mem);
                    let _ = self.revoke_grant_by_id(grant.id).await;
                    return Err(oauth_err(
                        StatusCode::BAD_REQUEST,
                        "invalid_grant",
                        "Refresh token reuse detected; session revoked",
                    ));
                }
                old.revoked_at = Some(now);
            }
            if let Some(g) = mem.grants.get_mut(&grant.id) {
                g.last_used_at = Some(now);
            }
            mem.tokens.insert(access_rec.token_hash.clone(), access_rec);
            mem.tokens.insert(refresh_rec.token_hash.clone(), refresh_rec);
        }

        Ok((access_raw, refresh_raw, ACCESS_TOKEN_TTL_SECS))
    }

    /// Resolves an `ub_oauth_*` access token hash to `(grant_id, user_id, active_workspace_id)`.
    pub async fn lookup_access_token(
        &self,
        token_hash: &str,
    ) -> Result<Option<(Uuid, Uuid, Uuid)>, String> {
        let now = Utc::now();
        if let Some(pool) = &self.pg {
            let row = sqlx::query(
                "SELECT g.id AS grant_id, g.user_id, g.active_workspace_id
                 FROM oauth_tokens t
                 JOIN oauth_grants g ON g.id = t.grant_id
                 WHERE t.token_hash = $1
                   AND t.kind = 'access'
                   AND t.revoked_at IS NULL
                   AND t.expires_at > $2
                   AND g.revoked_at IS NULL",
            )
            .bind(token_hash)
            .bind(now)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
            if let Some(r) = row {
                let grant_id: Uuid = r.get("grant_id");
                let _ = sqlx::query("UPDATE oauth_grants SET last_used_at = $1 WHERE id = $2")
                    .bind(now)
                    .bind(grant_id)
                    .execute(pool)
                    .await;
                return Ok(Some((
                    grant_id,
                    r.get("user_id"),
                    r.get("active_workspace_id"),
                )));
            }
            Ok(None)
        } else {
            let mut mem = self.mem.write().await;
            let Some(tok) = mem.tokens.get(token_hash).cloned() else {
                return Ok(None);
            };
            if tok.kind != "access" || tok.revoked_at.is_some() || tok.expires_at <= now {
                return Ok(None);
            }
            let Some(grant) = mem.grants.get_mut(&tok.grant_id) else {
                return Ok(None);
            };
            if grant.revoked_at.is_some() {
                return Ok(None);
            }
            grant.last_used_at = Some(now);
            Ok(Some((grant.id, grant.user_id, grant.active_workspace_id)))
        }
    }

    pub async fn revoke_by_token(&self, raw_token: &str) -> Result<(), String> {
        let token_hash = sha256_hex(raw_token);
        let now = Utc::now();
        if let Some(pool) = &self.pg {
            if let Some(row) = sqlx::query("SELECT grant_id FROM oauth_tokens WHERE token_hash = $1")
                .bind(&token_hash)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?
            {
                let grant_id: Uuid = row.get("grant_id");
                let _ = sqlx::query(
                    "UPDATE oauth_tokens SET revoked_at = COALESCE(revoked_at, $1) WHERE grant_id = $2",
                )
                .bind(now)
                .bind(grant_id)
                .execute(pool)
                .await;
                let _ = sqlx::query(
                    "UPDATE oauth_grants SET revoked_at = COALESCE(revoked_at, $1) WHERE id = $2",
                )
                .bind(now)
                .bind(grant_id)
                .execute(pool)
                .await;
            }
        } else {
            let mut mem = self.mem.write().await;
            let grant_id = mem.tokens.get(&token_hash).map(|t| t.grant_id);
            if let Some(gid) = grant_id {
                for tok in mem.tokens.values_mut() {
                    if tok.grant_id == gid && tok.revoked_at.is_none() {
                        tok.revoked_at = Some(now);
                    }
                }
                if let Some(g) = mem.grants.get_mut(&gid) {
                    g.revoked_at = Some(now);
                }
            }
        }
        Ok(())
    }

    pub async fn revoke_grant_by_id(&self, grant_id: Uuid) -> Result<bool, String> {
        let now = Utc::now();
        if let Some(pool) = &self.pg {
            let res = sqlx::query(
                "UPDATE oauth_grants SET revoked_at = COALESCE(revoked_at, $1) WHERE id = $2",
            )
            .bind(now)
            .bind(grant_id)
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
            sqlx::query(
                "UPDATE oauth_tokens SET revoked_at = COALESCE(revoked_at, $1) WHERE grant_id = $2",
            )
            .bind(now)
            .bind(grant_id)
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok(res.rows_affected() > 0)
        } else {
            let mut mem = self.mem.write().await;
            let found = mem.grants.get_mut(&grant_id).map(|g| {
                g.revoked_at = Some(now);
            });
            for tok in mem.tokens.values_mut() {
                if tok.grant_id == grant_id && tok.revoked_at.is_none() {
                    tok.revoked_at = Some(now);
                }
            }
            Ok(found.is_some())
        }
    }

    pub async fn revoke_user_grant(&self, user_id: Uuid, grant_id: Uuid) -> Result<bool, String> {
        let owns = if let Some(pool) = &self.pg {
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM oauth_grants WHERE id = $1 AND user_id = $2",
            )
            .bind(grant_id)
            .bind(user_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?
            .is_some()
        } else {
            self.mem
                .read()
                .await
                .grants
                .get(&grant_id)
                .is_some_and(|g| g.user_id == user_id)
        };
        if !owns {
            return Ok(false);
        }
        self.revoke_grant_by_id(grant_id).await
    }

    pub async fn switch_grant_workspace(
        &self,
        grant_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<bool, String> {
        if let Some(pool) = &self.pg {
            let res = sqlx::query(
                "UPDATE oauth_grants SET active_workspace_id = $1 WHERE id = $2 AND revoked_at IS NULL",
            )
            .bind(workspace_id)
            .bind(grant_id)
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok(res.rows_affected() > 0)
        } else {
            let mut mem = self.mem.write().await;
            if let Some(g) = mem.grants.get_mut(&grant_id) {
                if g.revoked_at.is_none() {
                    g.active_workspace_id = workspace_id;
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }

    pub async fn list_user_clients(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<ConnectedOAuthClientPublic>, String> {
        if let Some(pool) = &self.pg {
            let rows = sqlx::query(
                "SELECT g.id AS grant_id, g.client_id, c.client_name, g.active_workspace_id,
                        w.name AS workspace_name, g.created_at, g.last_used_at
                 FROM oauth_grants g
                 JOIN oauth_clients c ON c.client_id = g.client_id
                 LEFT JOIN workspaces w ON w.id = g.active_workspace_id
                 WHERE g.user_id = $1 AND g.revoked_at IS NULL
                 ORDER BY COALESCE(g.last_used_at, g.created_at) DESC",
            )
            .bind(user_id)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok(rows
                .into_iter()
                .map(|r| ConnectedOAuthClientPublic {
                    grant_id: r.get("grant_id"),
                    client_id: r.get("client_id"),
                    client_name: r.get("client_name"),
                    active_workspace_id: r.get("active_workspace_id"),
                    active_workspace_name: r.get("workspace_name"),
                    created_at: r.get("created_at"),
                    last_used_at: r.get("last_used_at"),
                })
                .collect())
        } else {
            let mem = self.mem.read().await;
            let mut items: Vec<ConnectedOAuthClientPublic> = mem
                .grants
                .values()
                .filter(|g| g.user_id == user_id && g.revoked_at.is_none())
                .map(|g| ConnectedOAuthClientPublic {
                    grant_id: g.id,
                    client_id: g.client_id.clone(),
                    client_name: mem
                        .clients
                        .get(&g.client_id)
                        .map(|c| c.client_name.clone())
                        .unwrap_or_else(|| g.client_id.clone()),
                    active_workspace_id: g.active_workspace_id,
                    active_workspace_name: None,
                    created_at: g.created_at,
                    last_used_at: g.last_used_at,
                })
                .collect();
            items.sort_by_key(|a| std::cmp::Reverse(a.created_at));
            Ok(items)
        }
    }
}

pub fn verify_pkce_s256(verifier: &str, challenge: &str) -> bool {
    if verifier.len() < 43 || verifier.len() > 128 {
        return false;
    }
    let digest = Sha256::digest(verifier.as_bytes());
    let computed = URL_SAFE_NO_PAD.encode(digest);
    subtle::ConstantTimeEq::ct_eq(computed.as_bytes(), challenge.as_bytes()).into()
}

pub fn is_allowed_redirect_uri(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    if url.fragment().is_some() {
        return false;
    }
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => matches!(
            url.host_str(),
            Some("127.0.0.1") | Some("localhost") | Some("[::1]") | Some("::1")
        ),
        _ => false,
    }
}

/// Resolves an `ub_oauth_*` token to an `AuthenticatedSession` using live workspace membership.
pub async fn authenticate_oauth_token(
    state: &AppState,
    token_hash: &str,
) -> Result<Option<(AuthenticatedSession, Uuid)>, String> {
    let Some((grant_id, user_id, workspace_id)) = state.oauth.lookup_access_token(token_hash).await?
    else {
        return Ok(None);
    };
    let Some(session) = state
        .repo
        .get_user_session_by_id(user_id, workspace_id)
        .await?
    else {
        return Ok(None);
    };
    Ok(Some((session, grant_id)))
}

// ---------------------------------------------------------------------------
// Discovery, DCR, Authorization, Token, Revocation & Management Handlers
// ---------------------------------------------------------------------------

pub fn oauth_router() -> Router<AppState> {
    Router::new()
        .route(
            "/.well-known/oauth-protected-resource",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(authorization_server_metadata),
        )
        .route("/oauth/register", post(register_client))
        .route("/oauth/authorize", get(authorize_redirect))
        .route("/oauth/token", post(token_exchange))
        .route("/oauth/revoke", post(revoke_token))
        .route(
            "/api/v1/oauth/clients/{client_id}/info",
            get(get_oauth_client_info),
        )
        .route(
            "/api/v1/oauth/authorize/decision",
            post(authorize_decision),
        )
        .route("/api/v1/oauth/clients", get(list_connected_clients))
        .route(
            "/api/v1/oauth/clients/{grant_id}",
            delete(revoke_connected_client),
        )
}

fn issuer(state: &AppState) -> String {
    state.config.public_url.trim_end_matches('/').to_string()
}

fn web_base_url(state: &AppState) -> String {
    if let Some(ref web) = state.config.web_url {
        return web.trim_end_matches('/').to_string();
    }
    let iss = issuer(state);
    // In local dev where `upberth-server` listens on :8080 and `apps/web` runs on :3000,
    // avoid redirecting `/oauth/authorize` back onto ourselves.
    if let Ok(url) = reqwest::Url::parse(&iss) {
        if matches!(url.host_str(), Some("127.0.0.1") | Some("localhost") | Some("::1") | Some("[::1]"))
            && url.port() == Some(8080)
        {
            return format!("{}://localhost:3000", url.scheme());
        }
    }
    iss
}

async fn protected_resource_metadata(State(state): State<AppState>) -> Json<Value> {
    let iss = issuer(&state);
    Json(json!({
        "resource": format!("{iss}/mcp"),
        "authorization_servers": [iss],
        "bearer_methods_supported": ["header"],
        "resource_name": "Upberth MCP Server",
        "resource_documentation": format!("{iss}/api/v1/mcp/skill"),
    }))
}

async fn authorization_server_metadata(State(state): State<AppState>) -> Json<Value> {
    let iss = issuer(&state);
    Json(json!({
        "issuer": iss,
        "authorization_endpoint": format!("{iss}/oauth/authorize"),
        "token_endpoint": format!("{iss}/oauth/token"),
        "registration_endpoint": format!("{iss}/oauth/register"),
        "revocation_endpoint": format!("{iss}/oauth/revoke"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "token_endpoint_auth_methods_supported": ["none"],
        "code_challenge_methods_supported": ["S256"],
        "scopes_supported": ["upberth"],
    }))
}

#[derive(Debug, Deserialize)]
pub struct RegisterClientRequest {
    pub client_name: Option<String>,
    pub redirect_uris: Vec<String>,
}

async fn register_client(
    State(state): State<AppState>,
    Json(body): Json<RegisterClientRequest>,
) -> Result<(StatusCode, Json<Value>), ApiErr> {
    if body.redirect_uris.is_empty() || body.redirect_uris.len() > 16 {
        return Err(oauth_err(
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "Provide between 1 and 16 redirect_uris",
        ));
    }
    for uri in &body.redirect_uris {
        if !is_allowed_redirect_uri(uri) {
            return Err(oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_redirect_uri",
                format!("Redirect URI must use https:// or loopback http://: {uri}"),
            ));
        }
    }
    let name = body
        .client_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("MCP Client")
        .chars()
        .take(120)
        .collect::<String>();
    let client = state
        .oauth
        .create_client(name, body.redirect_uris)
        .await
        .map_err(|e| oauth_err(StatusCode::INTERNAL_SERVER_ERROR, "server_error", e))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "client_id": client.client_id,
            "client_name": client.client_name,
            "redirect_uris": client.redirect_uris,
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "client_id_issued_at": client.created_at.timestamp(),
        })),
    ))
}

#[derive(Debug, Deserialize)]
pub struct AuthorizeQuery {
    pub response_type: Option<String>,
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub code_challenge_method: Option<String>,
    pub state: Option<String>,
    pub scope: Option<String>,
    pub resource: Option<String>,
}

async fn authorize_redirect(
    State(state): State<AppState>,
    Query(q): Query<AuthorizeQuery>,
) -> Response {
    if q.response_type.as_deref() != Some("code") {
        return err_json(StatusCode::BAD_REQUEST, "response_type must be 'code'").into_response();
    }
    if q.code_challenge_method.as_deref() != Some("S256") || q.code_challenge.trim().is_empty() {
        return err_json(
            StatusCode::BAD_REQUEST,
            "PKCE S256 code_challenge is required",
        )
        .into_response();
    }
    let client = match state.oauth.get_client(&q.client_id).await {
        Ok(Some(c)) => c,
        Ok(None) => return err_json(StatusCode::BAD_REQUEST, "Unknown client_id").into_response(),
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    if !client.redirect_uris.iter().any(|u| u == &q.redirect_uri) {
        return err_json(
            StatusCode::BAD_REQUEST,
            "redirect_uri does not match registered client",
        )
        .into_response();
    }

    let web_base = web_base_url(&state);
    if web_base == issuer(&state) {
        return err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "UPBERTH_WEB_URL is not configured; cannot redirect to the dashboard OAuth consent page without looping.",
        )
        .into_response();
    }
    let mut target = format!("{web_base}/oauth/authorize");
    if let Ok(mut url) = reqwest::Url::parse(&target) {
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("client_id", &q.client_id);
            pairs.append_pair("redirect_uri", &q.redirect_uri);
            pairs.append_pair("code_challenge", &q.code_challenge);
            pairs.append_pair("code_challenge_method", "S256");
            if let Some(ref st) = q.state {
                pairs.append_pair("state", st);
            }
            if let Some(ref sc) = q.scope {
                pairs.append_pair("scope", sc);
            }
            if let Some(ref res) = q.resource {
                pairs.append_pair("resource", res);
            }
        }
        target = url.to_string();
    }
    Redirect::temporary(&target).into_response()
}

async fn get_oauth_client_info(
    AuthUser(_sess): AuthUser,
    Path(client_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiErr> {
    let client = state
        .oauth
        .get_client(&client_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "OAuth client not found"))?;
    Ok(Json(json!({
        "client_id": client.client_id,
        "client_name": client.client_name,
        "redirect_uris": client.redirect_uris,
    })))
}

#[derive(Debug, Deserialize)]
pub struct AuthorizeDecisionRequest {
    pub approved: bool,
    pub client_id: String,
    pub redirect_uri: String,
    pub code_challenge: String,
    pub workspace_id: Option<Uuid>,
    pub state: Option<String>,
    pub resource: Option<String>,
}

async fn authorize_decision(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<AuthorizeDecisionRequest>,
) -> Result<Json<Value>, ApiErr> {
    let client = state
        .oauth
        .get_client(&body.client_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Unknown client_id"))?;
    if !client.redirect_uris.iter().any(|u| u == &body.redirect_uri) {
        return Err(err_json(StatusCode::BAD_REQUEST, "redirect_uri mismatch"));
    }

    let mut redirect = reqwest::Url::parse(&body.redirect_uri)
        .map_err(|_| err_json(StatusCode::BAD_REQUEST, "Invalid redirect_uri"))?;

    if !body.approved {
        {
            let mut pairs = redirect.query_pairs_mut();
            pairs.append_pair("error", "access_denied");
            if let Some(ref st) = body.state {
                pairs.append_pair("state", st);
            }
        }
        return Ok(Json(json!({ "redirect_url": redirect.to_string() })));
    }

    let workspace_id = body.workspace_id.unwrap_or(sess.workspace.id);
    let membership = state
        .repo
        .get_user_session_by_id(sess.user.id, workspace_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .map(|s| s.workspace)
        .ok_or_else(|| err_json(StatusCode::FORBIDDEN, "Not a member of the selected workspace"))?;

    let code = state
        .oauth
        .create_grant_and_code(
            &body.client_id,
            sess.user.id,
            membership.id,
            &body.redirect_uri,
            &body.code_challenge,
            body.resource.as_deref(),
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    {
        let mut pairs = redirect.query_pairs_mut();
        pairs.append_pair("code", &code);
        if let Some(ref st) = body.state {
            pairs.append_pair("state", st);
        }
    }

    state
        .record_audit(
            membership.id,
            Some(sess.user.id),
            "oauth.authorized",
            "oauth_client",
            client.client_id.clone(),
            json!({ "client_name": client.client_name }),
        )
        .await;

    Ok(Json(json!({ "redirect_url": redirect.to_string() })))
}

#[derive(Debug, Deserialize)]
pub struct TokenForm {
    pub grant_type: String,
    pub code: Option<String>,
    pub redirect_uri: Option<String>,
    pub client_id: Option<String>,
    pub code_verifier: Option<String>,
    pub refresh_token: Option<String>,
}

async fn token_exchange(
    State(state): State<AppState>,
    Form(form): Form<TokenForm>,
) -> Result<Response, ApiErr> {
    let (access_token, refresh_token, expires_in) = match form.grant_type.as_str() {
        "authorization_code" => {
            let code = form
                .code
                .as_deref()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| oauth_err(StatusCode::BAD_REQUEST, "invalid_request", "code is required"))?;
            let redirect_uri = form
                .redirect_uri
                .as_deref()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| oauth_err(StatusCode::BAD_REQUEST, "invalid_request", "redirect_uri is required"))?;
            let client_id = form
                .client_id
                .as_deref()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| oauth_err(StatusCode::BAD_REQUEST, "invalid_request", "client_id is required"))?;
            let verifier = form
                .code_verifier
                .as_deref()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| oauth_err(StatusCode::BAD_REQUEST, "invalid_request", "code_verifier is required"))?;
            state
                .oauth
                .consume_code_and_issue_tokens(code, client_id, redirect_uri, verifier)
                .await?
        }
        "refresh_token" => {
            let refresh = form
                .refresh_token
                .as_deref()
                .filter(|v| !v.is_empty())
                .ok_or_else(|| oauth_err(StatusCode::BAD_REQUEST, "invalid_request", "refresh_token is required"))?;
            state
                .oauth
                .rotate_refresh_token(refresh, form.client_id.as_deref())
                .await?
        }
        _ => {
            return Err(oauth_err(
                StatusCode::BAD_REQUEST,
                "unsupported_grant_type",
                "Supported grant_types: authorization_code, refresh_token",
            ));
        }
    };

    let body = Json(json!({
        "access_token": access_token,
        "refresh_token": refresh_token,
        "token_type": "Bearer",
        "expires_in": expires_in,
        "scope": "upberth",
    }));
    Ok((
        [(header::CACHE_CONTROL, "no-store"), (header::PRAGMA, "no-cache")],
        body,
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
pub struct RevokeForm {
    pub token: String,
}

async fn revoke_token(
    State(state): State<AppState>,
    Form(form): Form<RevokeForm>,
) -> StatusCode {
    let _ = state.oauth.revoke_by_token(&form.token).await;
    StatusCode::OK
}

async fn list_connected_clients(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiErr> {
    let clients = state
        .oauth
        .list_user_clients(sess.user.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({
        "mcp_url": format!("{}/mcp", issuer(&state)),
        "skill_url": format!("{}/api/v1/mcp/skill", issuer(&state)),
        "clients": clients,
    })))
}

async fn revoke_connected_client(
    AuthUser(sess): AuthUser,
    Path(grant_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    let revoked = state
        .oauth
        .revoke_user_grant(sess.user.id, grant_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !revoked {
        return Err(err_json(StatusCode::NOT_FOUND, "OAuth connection not found"));
    }
    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "oauth.revoked",
            "oauth_grant",
            grant_id.to_string(),
            json!({}),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_redirect_uris() {
        assert!(is_allowed_redirect_uri("https://claude.ai/api/mcp/auth_callback"));
        assert!(is_allowed_redirect_uri("http://127.0.0.1:4321/callback"));
        assert!(is_allowed_redirect_uri("http://localhost:8080/cb"));
        assert!(!is_allowed_redirect_uri("http://evil.example.com/cb"));
        assert!(!is_allowed_redirect_uri("javascript:alert(1)"));
        assert!(!is_allowed_redirect_uri("https://example.com/cb#frag"));
    }

    #[test]
    fn verifies_pkce_s256() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert!(verify_pkce_s256(verifier, &challenge));
        assert!(!verify_pkce_s256("wrong-verifier-value-that-is-still-long-enough-12345", &challenge));
        assert!(!verify_pkce_s256("short", &challenge));
    }

    #[tokio::test]
    async fn auth_code_rotation_and_replay_revokes_family() {
        let store = OAuthStore::from_pool(None);
        let client = store
            .create_client("Test Client".into(), vec!["http://127.0.0.1:9999/cb".into()])
            .await
            .unwrap();
        let user_id = Uuid::new_v4();
        let ws_id = Uuid::new_v4();
        let verifier = "a".repeat(64);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

        let code = store
            .create_grant_and_code(
                &client.client_id,
                user_id,
                ws_id,
                "http://127.0.0.1:9999/cb",
                &challenge,
                None,
            )
            .await
            .unwrap();

        let (access1, refresh1, ttl) = store
            .consume_code_and_issue_tokens(&code, &client.client_id, "http://127.0.0.1:9999/cb", &verifier)
            .await
            .unwrap();
        assert_eq!(ttl, 3600);
        assert!(store.lookup_access_token(&sha256_hex(&access1)).await.unwrap().is_some());

        // Rotate refresh token once
        let (access2, refresh2, _) = store
            .rotate_refresh_token(&refresh1, Some(&client.client_id))
            .await
            .unwrap();
        assert!(store.lookup_access_token(&sha256_hex(&access2)).await.unwrap().is_some());

        // Reusing old refresh token MUST fail AND revoke the entire grant family
        assert!(store.rotate_refresh_token(&refresh1, Some(&client.client_id)).await.is_err());
        assert!(store.lookup_access_token(&sha256_hex(&access2)).await.unwrap().is_none());
        assert!(store.rotate_refresh_token(&refresh2, Some(&client.client_id)).await.is_err());
    }
}
