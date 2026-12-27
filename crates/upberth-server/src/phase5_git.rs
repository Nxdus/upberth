use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::verify_github_signature,
    models::{ApplicationRecord, DeploymentRecord, EncryptedSecret},
    phase5_ops::{GitDeployKeyPublic, GitDeployKeyWithSecret},
    routes::{dispatch_application_deploy, matches_watch_paths, DeployDispatchOptions},
    state::AppState,
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

// ---------------------------------------------------------------------------
// #5 Git Deploy Keys (GitLab / Gitea / Forgejo / Generic SSH Git)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct GitDeployKeysResponse {
    pub keys: Vec<GitDeployKeyPublic>,
}

#[derive(Debug, Deserialize)]
pub struct CreateGitDeployKeyRequest {
    pub name: String,
    pub provider: Option<String>,
    pub public_key_hint: Option<String>,
    pub private_key: String,
}

pub async fn list_deploy_keys(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<GitDeployKeysResponse>, ApiErr> {
    if let Some(pool) = &state.phase5.pool {
        let rows = sqlx::query(
            "SELECT id, workspace_id, name, provider, public_key_hint, created_at
             FROM git_deploy_keys WHERE workspace_id = $1 ORDER BY created_at DESC",
        )
        .bind(sess.workspace.id)
        .fetch_all(pool)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let keys = rows
            .into_iter()
            .map(|r| GitDeployKeyPublic {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                name: r.get("name"),
                provider: r.get("provider"),
                public_key_hint: r.get("public_key_hint"),
                created_at: r.get("created_at"),
            })
            .collect();
        Ok(Json(GitDeployKeysResponse { keys }))
    } else {
        let guard = state.phase5.mem.read().await;
        let keys = guard
            .deploy_keys
            .values()
            .filter(|k| k.public.workspace_id == sess.workspace.id)
            .map(|k| k.public.clone())
            .collect();
        Ok(Json(GitDeployKeysResponse { keys }))
    }
}

pub async fn create_deploy_key(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateGitDeployKeyRequest>,
) -> Result<(StatusCode, Json<GitDeployKeyPublic>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let name = body.name.trim().to_string();
    let private_key = body.private_key.trim().to_string();
    if name.is_empty() || private_key.is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "name and private_key are required",
        ));
    }
    let provider = match body
        .provider
        .as_deref()
        .unwrap_or("generic")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        p @ ("generic" | "gitlab" | "gitea" | "forgejo" | "github") => p.to_string(),
        _ => {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "provider must be generic, gitlab, gitea, forgejo, or github",
            ));
        }
    };
    let id = Uuid::new_v4();
    let aad = format!("{}:{}:git_deploy_key", sess.workspace.id, id);
    let (ciphertext, nonce) = state
        .secrets
        .encrypt(&private_key, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let public = GitDeployKeyPublic {
        id,
        workspace_id: sess.workspace.id,
        name,
        provider,
        public_key_hint: body.public_key_hint.unwrap_or_default().trim().into(),
        created_at: Utc::now(),
    };
    if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "INSERT INTO git_deploy_keys
                (id, workspace_id, name, provider, public_key_hint, private_key_ciphertext, private_key_nonce)
             VALUES ($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(public.id)
        .bind(public.workspace_id)
        .bind(&public.name)
        .bind(&public.provider)
        .bind(&public.public_key_hint)
        .bind(&ciphertext)
        .bind(&nonce)
        .execute(pool)
        .await
        .map_err(|e| err_json(StatusCode::CONFLICT, e.to_string()))?;
    } else {
        state.phase5.mem.write().await.deploy_keys.insert(
            id,
            GitDeployKeyWithSecret {
                public: public.clone(),
                private_key: EncryptedSecret { ciphertext, nonce },
            },
        );
    }
    Ok((StatusCode::CREATED, Json(public)))
}

pub async fn delete_deploy_key(
    AuthUser(sess): AuthUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    if let Some(pool) = &state.phase5.pool {
        let res = sqlx::query("DELETE FROM git_deploy_keys WHERE workspace_id = $1 AND id = $2")
            .bind(sess.workspace.id)
            .bind(id)
            .execute(pool)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if res.rows_affected() == 0 {
            return Err(err_json(StatusCode::NOT_FOUND, "Deploy key not found"));
        }
    } else {
        let mut guard = state.phase5.mem.write().await;
        if guard
            .deploy_keys
            .get(&id)
            .is_none_or(|k| k.public.workspace_id != sess.workspace.id)
        {
            return Err(err_json(StatusCode::NOT_FOUND, "Deploy key not found"));
        }
        guard.deploy_keys.remove(&id);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn decrypt_deploy_key(state: &AppState, workspace_id: Uuid, key_id: Uuid) -> Option<String> {
    let secret = if let Some(pool) = &state.phase5.pool {
        sqlx::query(
            "SELECT private_key_ciphertext, private_key_nonce
             FROM git_deploy_keys WHERE workspace_id = $1 AND id = $2",
        )
        .bind(workspace_id)
        .bind(key_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .map(|r| EncryptedSecret {
            ciphertext: r.get("private_key_ciphertext"),
            nonce: r.get("private_key_nonce"),
        })
    } else {
        state
            .phase5
            .mem
            .read()
            .await
            .deploy_keys
            .get(&key_id)
            .filter(|k| k.public.workspace_id == workspace_id)
            .map(|k| k.private_key.clone())
    }?;
    let aad = format!("{workspace_id}:{key_id}:git_deploy_key");
    state
        .secrets
        .decrypt(&secret.ciphertext, &secret.nonce, &aad)
        .ok()
}

// ---------------------------------------------------------------------------
// Generic GitLab / Gitea / Forgejo Push Webhook Adapter
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct GenericPushPayload {
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    after: Option<String>,
    #[serde(default)]
    commits: Vec<GenericCommit>,
}

#[derive(Debug, Deserialize)]
struct GenericCommit {
    id: Option<String>,
    message: Option<String>,
    #[serde(default)]
    added: Vec<String>,
    #[serde(default)]
    modified: Vec<String>,
    #[serde(default)]
    removed: Vec<String>,
}

pub async fn generic_git_webhook(
    Path((provider, app_id)): Path<(String, Uuid)>,
    headers: HeaderMap,
    State(state): State<AppState>,
    body: Bytes,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiErr> {
    let Some((app, encrypted_secret)) = state
        .repo
        .get_application_for_webhook(app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    else {
        return Err(err_json(StatusCode::NOT_FOUND, "Application not found"));
    };
    let Some(secret_rec) = encrypted_secret else {
        return Err(err_json(
            StatusCode::PRECONDITION_FAILED,
            "Webhook secret is not configured for this application",
        ));
    };
    let aad = format!("{}:{}:webhook_secret", app.workspace_id, app.id);
    let secret = state
        .secrets
        .decrypt(&secret_rec.ciphertext, &secret_rec.nonce, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let valid = match provider.to_ascii_lowercase().as_str() {
        "gitlab" => headers
            .get("x-gitlab-token")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|tok| tok == secret),
        "gitea" | "forgejo" => {
            let sig = headers
                .get("x-gitea-signature")
                .or_else(|| headers.get("x-forgejo-signature"))
                .or_else(|| headers.get("x-hub-signature-256"))
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            let normalized = if sig.starts_with("sha256=") {
                sig.to_string()
            } else {
                format!("sha256={sig}")
            };
            verify_github_signature(&secret, &body, &normalized)
        }
        _ => {
            let sig = headers
                .get("x-hub-signature-256")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            verify_github_signature(&secret, &body, sig)
        }
    };
    if !valid {
        return Err(err_json(StatusCode::UNAUTHORIZED, "Invalid webhook signature"));
    }

    let payload: GenericPushPayload = serde_json::from_slice(&body)
        .map_err(|_| err_json(StatusCode::BAD_REQUEST, "Invalid push webhook payload"))?;
    let expected_ref = format!("refs/heads/{}", app.git_branch.as_deref().unwrap_or("main"));
    if payload.git_ref.as_deref() != Some(expected_ref.as_str()) {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "ignored": true, "reason": "branch_mismatch" })),
        ));
    }
    let changed_files: Vec<String> = payload
        .commits
        .iter()
        .flat_map(|c| c.added.iter().chain(&c.modified).chain(&c.removed).cloned())
        .collect();
    if !matches_watch_paths(&app.watch_paths, &changed_files) {
        return Ok((
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "ignored": true, "reason": "watch_paths_not_matched" })),
        ));
    }
    let commit_sha = payload
        .commits
        .last()
        .and_then(|c| c.id.clone())
        .or(payload.after);
    let commit_message = payload.commits.last().and_then(|c| c.message.clone());

    let dep = dispatch_application_deploy(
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
    .await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({ "provider": provider, "deployment_id": dep.id })),
    ))
}

// ---------------------------------------------------------------------------
// #10 App Migration between Nodes
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct MigrateApplicationRequest {
    pub target_node_id: Uuid,
    #[serde(default = "default_true")]
    pub redeploy: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize)]
pub struct MigrateApplicationResponse {
    pub application: ApplicationRecord,
    pub previous_node_id: Option<Uuid>,
    pub deployment: Option<DeploymentRecord>,
}

pub async fn migrate_application(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<MigrateApplicationRequest>,
) -> Result<Json<MigrateApplicationResponse>, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;
    let previous_node_id = app.node_id;

    let updated = state
        .repo
        .update_application(
            sess.workspace.id,
            app_id,
            Some(Some(body.target_node_id)),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let deployment = if body.redeploy {
        Some(
            dispatch_application_deploy(
                &state,
                &updated,
                DeployDispatchOptions {
                    triggered_by: Some(sess.user.id),
                    commit_sha: None,
                    commit_message: Some(format!(
                        "Migrated application from {:?} to {}",
                        previous_node_id, body.target_node_id
                    )),
                    rollback_from_id: None,
                    preview_pr_number: None,
                    preview_branch: None,
                    preview_domain: None,
                    no_cache: false,
                },
            )
            .await?,
        )
    } else {
        None
    };

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "application.migrated",
            "application",
            app_id.to_string(),
            serde_json::json!({
                "from_node_id": previous_node_id,
                "to_node_id": body.target_node_id,
                "redeployed": body.redeploy,
            }),
        )
        .await;

    Ok(Json(MigrateApplicationResponse {
        application: updated,
        previous_node_id,
        deployment,
    }))
}
