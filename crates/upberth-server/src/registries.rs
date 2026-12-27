use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    models::{
        ContainerRegistryPublic, EncryptedSecret, EnvironmentRecord, SharedEnvVarPublic,
    },
    repo::DeleteEnvResult,
    state::AppState,
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

// ---------------------------------------------------------------------------
// Container Registries (private image pulls: GHCR, Docker Hub, ECR, Harbor)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct RegistriesResponse {
    pub registries: Vec<ContainerRegistryPublic>,
}

#[derive(Debug, Deserialize)]
pub struct CreateRegistryRequest {
    pub name: String,
    pub server: String,
    pub username: String,
    pub password: String,
}

fn normalize_registry_server(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(&trimmed);
    without_scheme.trim_end_matches('/').to_string()
}

pub async fn list_registries(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<RegistriesResponse>, ApiErr> {
    let registries = state
        .repo
        .list_registries(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(RegistriesResponse { registries }))
}

pub async fn create_registry(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateRegistryRequest>,
) -> Result<(StatusCode, Json<ContainerRegistryPublic>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let name = body.name.trim().to_string();
    let server = normalize_registry_server(&body.server);
    let username = body.username.trim().to_string();
    if name.is_empty() || server.is_empty() || username.is_empty() || body.password.is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "name, server, username, and password/token are required",
        ));
    }

    let registry_id = Uuid::new_v4();
    let aad = format!("{}:{}:registry_secret", sess.workspace.id, registry_id);
    let (ciphertext, nonce) = state
        .secrets
        .encrypt(&body.password, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let created = state
        .repo
        .create_registry(
            registry_id,
            sess.workspace.id,
            name,
            server,
            username,
            EncryptedSecret { ciphertext, nonce },
        )
        .await
        .map_err(|e| err_json(StatusCode::CONFLICT, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "registry.created",
            "registry",
            created.id.to_string(),
            serde_json::json!({ "name": created.name, "server": created.server, "username": created.username }),
        )
        .await;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_registry(
    AuthUser(sess): AuthUser,
    Path(registry_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let deleted = state
        .repo
        .delete_registry(sess.workspace.id, registry_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Registry not found"));
    }
    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "registry.deleted",
            "registry",
            registry_id.to_string(),
            serde_json::json!({}),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Multi-Environment per Project (`production`, `staging`, `dev`, ...)
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct EnvironmentsResponse {
    pub environments: Vec<EnvironmentRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateEnvironmentRequest {
    pub name: String,
}

pub async fn list_environments(
    AuthUser(sess): AuthUser,
    Path(project_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<EnvironmentsResponse>, ApiErr> {
    let _project = state
        .repo
        .get_project(sess.workspace.id, project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Project not found"))?;
    let environments = state
        .repo
        .list_environments(sess.workspace.id, project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(EnvironmentsResponse { environments }))
}

pub async fn create_environment(
    AuthUser(sess): AuthUser,
    Path(project_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateEnvironmentRequest>,
) -> Result<(StatusCode, Json<EnvironmentRecord>), ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let _project = state
        .repo
        .get_project(sess.workspace.id, project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Project not found"))?;

    let name = body.name.trim().to_ascii_lowercase();
    if name.is_empty()
        || name.len() > 48
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Environment name must be 1-48 lowercase letters, digits, '-' or '_'",
        ));
    }

    let created = state
        .repo
        .create_environment(sess.workspace.id, project_id, &name)
        .await
        .map_err(|e| err_json(StatusCode::CONFLICT, e))?;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_environment(
    AuthUser(sess): AuthUser,
    Path((project_id, env_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    match state
        .repo
        .delete_environment(sess.workspace.id, project_id, env_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
    {
        DeleteEnvResult::Deleted => Ok(StatusCode::NO_CONTENT),
        DeleteEnvResult::NotFound => Err(err_json(StatusCode::NOT_FOUND, "Environment not found")),
        DeleteEnvResult::IsLast => Err(err_json(
            StatusCode::CONFLICT,
            "Cannot delete the last environment in a project",
        )),
        DeleteEnvResult::HasApplications(count) => Err(err_json(
            StatusCode::CONFLICT,
            format!("Move or delete the {count} application(s) in this environment first"),
        )),
    }
}

// ---------------------------------------------------------------------------
// Shared Project / Environment Variables
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct RevealSharedQuery {
    #[serde(default)]
    pub reveal: bool,
}

#[derive(Debug, Serialize)]
pub struct SharedEnvVarsResponse {
    pub env_vars: Vec<SharedEnvVarPublic>,
}

#[derive(Debug, Deserialize)]
pub struct UpsertSharedEnvRequest {
    pub environment_id: Option<Uuid>,
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub is_build_time: bool,
    #[serde(default = "default_true")]
    pub is_secret: bool,
}

fn default_true() -> bool {
    true
}

pub fn shared_env_aad(
    workspace_id: Uuid,
    project_id: Uuid,
    environment_id: Option<Uuid>,
    key: &str,
) -> String {
    let scope = environment_id
        .map(|id| id.to_string())
        .unwrap_or_else(|| "all".into());
    format!("{workspace_id}:{project_id}:{scope}:shared:{key}")
}

pub async fn list_shared_env_vars(
    AuthUser(sess): AuthUser,
    Path(project_id): Path<Uuid>,
    Query(query): Query<RevealSharedQuery>,
    State(state): State<AppState>,
) -> Result<Json<SharedEnvVarsResponse>, ApiErr> {
    let _project = state
        .repo
        .get_project(sess.workspace.id, project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Project not found"))?;

    let rows = state
        .repo
        .list_shared_env_vars(sess.workspace.id, project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let mut env_vars = Vec::with_capacity(rows.len());
    for row in rows {
        let value = if !row.is_secret || query.reveal {
            let aad = shared_env_aad(sess.workspace.id, project_id, row.environment_id, &row.key);
            Some(
                state
                    .secrets
                    .decrypt(&row.ciphertext, &row.nonce, &aad)
                    .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?,
            )
        } else {
            None
        };
        env_vars.push(SharedEnvVarPublic {
            id: row.id,
            project_id: row.project_id,
            environment_id: row.environment_id,
            key: row.key,
            value,
            is_build_time: row.is_build_time,
            is_secret: row.is_secret,
            updated_at: row.updated_at,
        });
    }
    Ok(Json(SharedEnvVarsResponse { env_vars }))
}

pub async fn upsert_shared_env_var(
    AuthUser(sess): AuthUser,
    Path(project_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpsertSharedEnvRequest>,
) -> Result<Json<SharedEnvVarPublic>, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let _project = state
        .repo
        .get_project(sess.workspace.id, project_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Project not found"))?;

    if let Some(env_id) = body.environment_id {
        let envs = state
            .repo
            .list_environments(sess.workspace.id, project_id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        if !envs.iter().any(|e| e.id == env_id) {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "Environment does not belong to this project",
            ));
        }
    }

    let key = body.key.trim().to_string();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Key must contain only ASCII letters, digits, or underscores",
        ));
    }

    let aad = shared_env_aad(sess.workspace.id, project_id, body.environment_id, &key);
    let (ciphertext, nonce) = state
        .secrets
        .encrypt(&body.value, &aad)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let row = state
        .repo
        .upsert_shared_env_var(
            sess.workspace.id,
            project_id,
            body.environment_id,
            key,
            EncryptedSecret { ciphertext, nonce },
            body.is_build_time,
            body.is_secret,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(SharedEnvVarPublic {
        id: row.id,
        project_id: row.project_id,
        environment_id: row.environment_id,
        key: row.key,
        value: if row.is_secret {
            None
        } else {
            Some(body.value)
        },
        is_build_time: row.is_build_time,
        is_secret: row.is_secret,
        updated_at: row.updated_at,
    }))
}

pub async fn delete_shared_env_var(
    AuthUser(sess): AuthUser,
    Path((project_id, env_var_id)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    crate::phase3::require_infrastructure_editor(&sess.workspace.role)?;
    let deleted = state
        .repo
        .delete_shared_env_var(sess.workspace.id, project_id, env_var_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !deleted {
        return Err(err_json(StatusCode::NOT_FOUND, "Shared env var not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_registry_servers() {
        assert_eq!(normalize_registry_server("https://GHCR.IO/"), "ghcr.io");
        assert_eq!(
            normalize_registry_server("http://registry.local:5000/"),
            "registry.local:5000"
        );
        assert_eq!(normalize_registry_server("docker.io"), "docker.io");
    }

    #[tokio::test]
    async fn repo_registry_and_multi_env_lifecycle() {
        let repo = crate::repo::Repository::in_memory();
        let ws_id = Uuid::new_v4();
        let proj = repo.create_project(ws_id, "Core", "").await.unwrap();

        let envs = repo.list_environments(ws_id, proj.id).await.unwrap();
        assert_eq!(envs.len(), 1);
        assert_eq!(envs[0].name, "production");

        let staging = repo
            .create_environment(ws_id, proj.id, "staging")
            .await
            .unwrap();
        assert_eq!(repo.list_environments(ws_id, proj.id).await.unwrap().len(), 2);

        // Cannot delete last remaining env after deleting staging
        assert_eq!(
            repo.delete_environment(ws_id, proj.id, staging.id)
                .await
                .unwrap(),
            DeleteEnvResult::Deleted
        );
        assert_eq!(
            repo.delete_environment(ws_id, proj.id, envs[0].id)
                .await
                .unwrap(),
            DeleteEnvResult::IsLast
        );

        let reg = repo
            .create_registry(
                Uuid::new_v4(),
                ws_id,
                "GHCR".into(),
                "ghcr.io".into(),
                "nxdus".into(),
                EncryptedSecret {
                    ciphertext: vec![1, 2, 3],
                    nonce: vec![4, 5, 6],
                },
            )
            .await
            .unwrap();
        assert_eq!(repo.list_registries(ws_id).await.unwrap().len(), 1);
        assert!(repo.delete_registry(ws_id, reg.id).await.unwrap());
        assert!(repo.list_registries(ws_id).await.unwrap().is_empty());
    }
}
