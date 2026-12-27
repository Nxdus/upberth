use std::{collections::HashMap, sync::Arc};

use chrono::{DateTime, Duration, Utc};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use upberth_protocol::{
    BuildStrategy, DeploymentPhase, LogStream, RouteExposureMode, VolumeMountKind,
};
use uuid::Uuid;

use crate::models::{
    ApplicationRecord, ApplicationVolumeRecord, AuthenticatedSession, ContainerRegistryPublic,
    ContainerRegistryWithSecret, DeploymentLogRecord, DeploymentRecord, EncryptedSecret,
    EnrolledNode, EnvVarRow, EnvironmentRecord, PreviewDeploymentRecord, ProjectRecord,
    ReleaseConfigSnapshot, RouteRecord, SharedEnvVarRow, UserAuthRecord, UserSummary,
    WorkspaceSummary,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteProjectResult {
    Deleted,
    NotFound,
    HasApplications(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteEnvResult {
    Deleted,
    NotFound,
    IsLast,
    HasApplications(usize),
}

#[derive(Clone)]
pub struct Repository {
    backend: Backend,
}

pub struct DeploymentHistoryFilter {
    pub limit: i64,
    pub before: Option<(DateTime<Utc>, Uuid)>,
    pub project_id: Option<Uuid>,
    pub application_id: Option<Uuid>,
    pub environment_id: Option<Uuid>,
    pub status: Option<DeploymentPhase>,
    pub from: Option<DateTime<Utc>>,
    pub until: Option<DateTime<Utc>>,
}

#[derive(Clone)]
enum Backend {
    Postgres(PgPool),
    Memory(Arc<RwLock<MemoryStore>>),
}

type MemoryRecoveryCode = (String, Option<DateTime<Utc>>);
type MemoryPasswordReset = (Uuid, DateTime<Utc>, Option<DateTime<Utc>>);

#[derive(Default)]
struct MemoryStore {
    users: Vec<MemoryUser>,
    workspaces: Vec<MemoryWorkspace>,
    sessions: HashMap<String, MemorySession>,
    enrollment_tokens: HashMap<String, MemoryEnrollmentToken>,
    nodes: HashMap<Uuid, MemoryNode>,
    projects: Vec<ProjectRecord>,
    environments: Vec<EnvironmentRecord>,
    registries: HashMap<Uuid, ContainerRegistryWithSecret>,
    shared_env_vars: Vec<SharedEnvVarRow>,
    applications: HashMap<Uuid, MemoryApplication>,
    volumes: HashMap<Uuid, Vec<ApplicationVolumeRecord>>,
    env_vars: HashMap<Uuid, Vec<EnvVarRow>>,
    routes: HashMap<Uuid, RouteRecord>,
    deployments: HashMap<Uuid, DeploymentRecord>,
    deployment_logs: HashMap<Uuid, Vec<DeploymentLogRecord>>,
    previews: HashMap<(Uuid, i32), PreviewDeploymentRecord>,
    user_totp: HashMap<Uuid, MemoryTotp>,
    recovery_codes: HashMap<Uuid, Vec<MemoryRecoveryCode>>,
    password_resets: HashMap<String, MemoryPasswordReset>,
    mfa_challenges: HashMap<String, (Uuid, Uuid, DateTime<Utc>)>,
    node_cert_fingerprints: HashMap<Uuid, String>,
    user_oauth: HashMap<Uuid, (String, String)>,
}

#[derive(Clone)]
struct MemoryTotp {
    secret: EncryptedSecret,
    enabled: bool,
}

#[derive(Clone)]
struct MemoryUser {
    id: Uuid,
    email: String,
    display_name: String,
    password_hash: String,
    is_instance_admin: bool,
    workspace_id: Uuid,
    role: String,
}

#[derive(Clone)]
struct MemoryWorkspace {
    id: Uuid,
    slug: String,
    name: String,
}

#[derive(Clone)]
struct MemorySession {
    user_id: Uuid,
    workspace_id: Uuid,
    expires_at: DateTime<Utc>,
}

#[derive(Clone)]
struct MemoryEnrollmentToken {
    workspace_id: Uuid,
    node_name_hint: Option<String>,
    expires_at: DateTime<Utc>,
    consumed: bool,
}

#[derive(Clone)]
struct MemoryNode {
    record: EnrolledNode,
    token_hash: Option<String>,
}

#[derive(Clone)]
struct MemoryApplication {
    record: ApplicationRecord,
    webhook_secret: Option<EncryptedSecret>,
}

pub struct CreateApplicationInput {
    pub workspace_id: Uuid,
    pub project_id: Uuid,
    pub environment_id: Uuid,
    pub node_id: Option<Uuid>,
    pub slug: String,
    pub name: String,
    pub build_strategy: BuildStrategy,
    pub git_repository: Option<String>,
    pub git_branch: Option<String>,
    pub github_connection_id: Option<Uuid>,
    pub github_repo_full_name: Option<String>,
    pub image: Option<String>,
    pub dockerfile_path: Option<String>,
    pub compose_path: Option<String>,
    pub inline_compose_yaml: Option<String>,
    pub inline_compose_files_json: Option<String>,
    pub compose_port_overrides_json: Option<String>,
    pub healthcheck_path: Option<String>,
    pub container_port: u16,
    pub webhook_secret: Option<EncryptedSecret>,
}

impl Repository {
    pub fn postgres(pool: PgPool) -> Self {
        Self {
            backend: Backend::Postgres(pool),
        }
    }

    pub fn in_memory() -> Self {
        Self {
            backend: Backend::Memory(Arc::new(RwLock::new(MemoryStore::default()))),
        }
    }

    pub fn is_postgres(&self) -> bool {
        matches!(self.backend, Backend::Postgres(_))
    }

    pub fn pg_pool(&self) -> Option<PgPool> {
        match &self.backend {
            Backend::Postgres(pool) => Some(pool.clone()),
            Backend::Memory(_) => None,
        }
    }

    pub async fn count_users(&self) -> Result<i64, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query("SELECT COUNT(*) AS cnt FROM users")
                    .fetch_one(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(row.get::<i64, _>("cnt"))
            }
            Backend::Memory(mem) => Ok(mem.read().await.users.len() as i64),
        }
    }

    pub async fn bootstrap_admin_and_workspace(
        &self,
        email: &str,
        display_name: &str,
        password_hash: &str,
        workspace_name: &str,
    ) -> Result<AuthenticatedSession, String> {
        let email_norm = email.trim().to_lowercase();
        let ws_slug = slugify(workspace_name);

        match &self.backend {
            Backend::Postgres(pool) => {
                let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

                let existing: i64 = sqlx::query("SELECT COUNT(*) AS cnt FROM users")
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?
                    .get("cnt");
                if existing > 0 {
                    return Err("already_initialized".into());
                }

                let user_id: Uuid = sqlx::query(
                    "INSERT INTO users (email, display_name, password_hash, is_instance_admin)
                     VALUES ($1, $2, $3, TRUE) RETURNING id",
                )
                .bind(&email_norm)
                .bind(display_name)
                .bind(password_hash)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?
                .get("id");

                let ws_id: Uuid = sqlx::query(
                    "INSERT INTO workspaces (slug, name) VALUES ($1, $2) RETURNING id",
                )
                .bind(&ws_slug)
                .bind(workspace_name)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?
                .get("id");

                sqlx::query(
                    "INSERT INTO workspace_members (workspace_id, user_id, role)
                     VALUES ($1, $2, 'owner')",
                )
                .bind(ws_id)
                .bind(user_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

                tx.commit().await.map_err(|e| e.to_string())?;

                Ok(AuthenticatedSession {
                    user: UserSummary {
                        id: user_id,
                        email: email_norm,
                        display_name: display_name.into(),
                        is_instance_admin: true,
                    },
                    workspace: WorkspaceSummary {
                        id: ws_id,
                        slug: ws_slug,
                        name: workspace_name.into(),
                        role: "owner".into(),
                    },
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if !guard.users.is_empty() {
                    return Err("already_initialized".into());
                }
                let user_id = Uuid::new_v4();
                let ws_id = Uuid::new_v4();
                guard.workspaces.push(MemoryWorkspace {
                    id: ws_id,
                    slug: ws_slug.clone(),
                    name: workspace_name.into(),
                });
                guard.users.push(MemoryUser {
                    id: user_id,
                    email: email_norm.clone(),
                    display_name: display_name.into(),
                    password_hash: password_hash.into(),
                    is_instance_admin: true,
                    workspace_id: ws_id,
                    role: "owner".into(),
                });
                Ok(AuthenticatedSession {
                    user: UserSummary {
                        id: user_id,
                        email: email_norm,
                        display_name: display_name.into(),
                        is_instance_admin: true,
                    },
                    workspace: WorkspaceSummary {
                        id: ws_id,
                        slug: ws_slug,
                        name: workspace_name.into(),
                        role: "owner".into(),
                    },
                })
            }
        }
    }

    pub async fn find_user_by_email(&self, email: &str) -> Result<Option<UserAuthRecord>, String> {
        let email_norm = email.trim().to_lowercase();
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT u.id, u.email, u.display_name, u.password_hash, u.is_instance_admin,
                            w.id AS ws_id, w.slug AS ws_slug, w.name AS ws_name, m.role
                     FROM users u
                     JOIN workspace_members m ON m.user_id = u.id
                     JOIN workspaces w ON w.id = m.workspace_id
                     WHERE u.email = $1
                     ORDER BY m.created_at ASC
                     LIMIT 1",
                )
                .bind(&email_norm)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                let Some(row) = row else {
                    return Ok(None);
                };
                let Some(password_hash) = row.get::<Option<String>, _>("password_hash") else {
                    return Ok(None);
                };
                Ok(Some(UserAuthRecord {
                    user: UserSummary {
                        id: row.get("id"),
                        email: row.get("email"),
                        display_name: row.get("display_name"),
                        is_instance_admin: row.get("is_instance_admin"),
                    },
                    password_hash,
                    workspace: WorkspaceSummary {
                        id: row.get("ws_id"),
                        slug: row.get("ws_slug"),
                        name: row.get("ws_name"),
                        role: row.get("role"),
                    },
                }))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let Some(u) = guard.users.iter().find(|u| u.email == email_norm) else {
                    return Ok(None);
                };
                let Some(w) = guard.workspaces.iter().find(|w| w.id == u.workspace_id) else {
                    return Ok(None);
                };
                Ok(Some(UserAuthRecord {
                    user: UserSummary {
                        id: u.id,
                        email: u.email.clone(),
                        display_name: u.display_name.clone(),
                        is_instance_admin: u.is_instance_admin,
                    },
                    password_hash: u.password_hash.clone(),
                    workspace: WorkspaceSummary {
                        id: w.id,
                        slug: w.slug.clone(),
                        name: w.name.clone(),
                        role: u.role.clone(),
                    },
                }))
            }
        }
    }

    pub async fn create_session(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
        token_hash: &str,
        ttl_days: i64,
    ) -> Result<(), String> {
        let expires_at = Utc::now() + Duration::days(ttl_days);
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO sessions (user_id, workspace_id, token_hash, expires_at)
                     VALUES ($1, $2, $3, $4)",
                )
                .bind(user_id)
                .bind(workspace_id)
                .bind(token_hash)
                .bind(expires_at)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                mem.write().await.sessions.insert(
                    token_hash.into(),
                    MemorySession {
                        user_id,
                        workspace_id,
                        expires_at,
                    },
                );
                Ok(())
            }
        }
    }

    pub async fn get_session(
        &self,
        token_hash: &str,
    ) -> Result<Option<AuthenticatedSession>, String> {
        let now = Utc::now();
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT u.id, u.email, u.display_name, u.is_instance_admin,
                            w.id AS ws_id, w.slug AS ws_slug, w.name AS ws_name, m.role
                     FROM sessions s
                     JOIN users u ON u.id = s.user_id
                     JOIN workspaces w ON w.id = s.workspace_id
                     JOIN workspace_members m ON m.user_id = u.id AND m.workspace_id = w.id
                     WHERE s.token_hash = $1 AND s.expires_at > $2",
                )
                .bind(token_hash)
                .bind(now)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row.map(|r| AuthenticatedSession {
                    user: UserSummary {
                        id: r.get("id"),
                        email: r.get("email"),
                        display_name: r.get("display_name"),
                        is_instance_admin: r.get("is_instance_admin"),
                    },
                    workspace: WorkspaceSummary {
                        id: r.get("ws_id"),
                        slug: r.get("ws_slug"),
                        name: r.get("ws_name"),
                        role: r.get("role"),
                    },
                }))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let Some(sess) = guard.sessions.get(token_hash) else {
                    return Ok(None);
                };
                if sess.expires_at <= now {
                    return Ok(None);
                }
                let Some(u) = guard.users.iter().find(|u| u.id == sess.user_id) else {
                    return Ok(None);
                };
                let w = guard
                    .workspaces
                    .iter()
                    .find(|w| w.id == sess.workspace_id)
                    .cloned()
                    .unwrap_or(MemoryWorkspace {
                        id: sess.workspace_id,
                        slug: "workspace".into(),
                        name: "Workspace".into(),
                    });
                Ok(Some(AuthenticatedSession {
                    user: UserSummary {
                        id: u.id,
                        email: u.email.clone(),
                        display_name: u.display_name.clone(),
                        is_instance_admin: u.is_instance_admin,
                    },
                    workspace: WorkspaceSummary {
                        id: w.id,
                        slug: w.slug,
                        name: w.name,
                        role: u.role.clone(),
                    },
                }))
            }
        }
    }

    pub async fn delete_session(&self, token_hash: &str) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
                    .bind(token_hash)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                mem.write().await.sessions.remove(token_hash);
                Ok(())
            }
        }
    }

    pub async fn delete_user_sessions(&self, user_id: Uuid) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query("DELETE FROM sessions WHERE user_id = $1")
                    .bind(user_id)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                mem.write().await.sessions.retain(|_, s| s.user_id != user_id);
                Ok(())
            }
        }
    }

    pub async fn update_user_password(&self, user_id: Uuid, password_hash: &str) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query("UPDATE users SET password_hash = $2, updated_at = now() WHERE id = $1")
                    .bind(user_id)
                    .bind(password_hash)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if let Some(u) = guard.users.iter_mut().find(|u| u.id == user_id) {
                    u.password_hash = password_hash.to_string();
                }
                Ok(())
            }
        }
    }

    pub async fn get_user_totp(
        &self,
        user_id: Uuid,
    ) -> Result<(Option<EncryptedSecret>, bool), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT totp_secret_ciphertext, totp_secret_nonce, totp_enabled
                     FROM users WHERE id = $1",
                )
                .bind(user_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                let Some(row) = row else {
                    return Ok((None, false));
                };
                let ct: Option<Vec<u8>> = row.get("totp_secret_ciphertext");
                let nonce: Option<Vec<u8>> = row.get("totp_secret_nonce");
                let enabled: bool = row.get("totp_enabled");
                let secret = match (ct, nonce) {
                    (Some(ciphertext), Some(nonce)) => Some(EncryptedSecret { ciphertext, nonce }),
                    _ => None,
                };
                Ok((secret, enabled))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(match guard.user_totp.get(&user_id) {
                    Some(t) => (Some(t.secret.clone()), t.enabled),
                    None => (None, false),
                })
            }
        }
    }

    pub async fn set_user_totp(
        &self,
        user_id: Uuid,
        secret: Option<&EncryptedSecret>,
        enabled: bool,
    ) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "UPDATE users
                     SET totp_secret_ciphertext = $2,
                         totp_secret_nonce = $3,
                         totp_enabled = $4,
                         updated_at = now()
                     WHERE id = $1",
                )
                .bind(user_id)
                .bind(secret.map(|s| s.ciphertext.clone()))
                .bind(secret.map(|s| s.nonce.clone()))
                .bind(enabled)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                match secret {
                    Some(s) => {
                        guard.user_totp.insert(
                            user_id,
                            MemoryTotp {
                                secret: s.clone(),
                                enabled,
                            },
                        );
                    }
                    None => {
                        guard.user_totp.remove(&user_id);
                    }
                }
                Ok(())
            }
        }
    }

    pub async fn replace_recovery_codes(
        &self,
        user_id: Uuid,
        code_hashes: &[String],
    ) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
                sqlx::query("DELETE FROM user_recovery_codes WHERE user_id = $1")
                    .bind(user_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;
                for hash in code_hashes {
                    sqlx::query(
                        "INSERT INTO user_recovery_codes (user_id, code_hash) VALUES ($1, $2)",
                    )
                    .bind(user_id)
                    .bind(hash)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;
                }
                tx.commit().await.map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                let entries = code_hashes.iter().map(|h| (h.clone(), None)).collect();
                mem.write().await.recovery_codes.insert(user_id, entries);
                Ok(())
            }
        }
    }

    pub async fn count_unused_recovery_codes(&self, user_id: Uuid) -> Result<usize, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT COUNT(*) AS cnt FROM user_recovery_codes WHERE user_id = $1 AND used_at IS NULL",
                )
                .bind(user_id)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.get::<i64, _>("cnt") as usize)
            }
            Backend::Memory(mem) => Ok(mem
                .read()
                .await
                .recovery_codes
                .get(&user_id)
                .map(|list| list.iter().filter(|(_, used)| used.is_none()).count())
                .unwrap_or(0)),
        }
    }

    pub async fn consume_recovery_code(
        &self,
        user_id: Uuid,
        code_hash: &str,
    ) -> Result<bool, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "UPDATE user_recovery_codes
                     SET used_at = now()
                     WHERE id = (
                         SELECT id FROM user_recovery_codes
                         WHERE user_id = $1 AND code_hash = $2 AND used_at IS NULL
                         LIMIT 1
                     )",
                )
                .bind(user_id)
                .bind(code_hash)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(list) = guard.recovery_codes.get_mut(&user_id) else {
                    return Ok(false);
                };
                if let Some((_, used)) = list
                    .iter_mut()
                    .find(|(h, used)| h == code_hash && used.is_none())
                {
                    *used = Some(Utc::now());
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub async fn create_mfa_challenge(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
        token_hash: &str,
        ttl_mins: i64,
    ) -> Result<(), String> {
        let expires_at = Utc::now() + Duration::minutes(ttl_mins);
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO mfa_challenges (user_id, workspace_id, token_hash, expires_at)
                     VALUES ($1, $2, $3, $4)",
                )
                .bind(user_id)
                .bind(workspace_id)
                .bind(token_hash)
                .bind(expires_at)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                mem.write()
                    .await
                    .mfa_challenges
                    .insert(token_hash.to_string(), (user_id, workspace_id, expires_at));
                Ok(())
            }
        }
    }

    pub async fn peek_mfa_challenge(
        &self,
        token_hash: &str,
    ) -> Result<Option<(Uuid, Uuid)>, String> {
        let now = Utc::now();
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT user_id, workspace_id, expires_at FROM mfa_challenges WHERE token_hash = $1",
                )
                .bind(token_hash)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                let Some(row) = row else {
                    return Ok(None);
                };
                let expires_at: DateTime<Utc> = row.get("expires_at");
                if expires_at < now {
                    return Ok(None);
                }
                Ok(Some((row.get("user_id"), row.get("workspace_id"))))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .mfa_challenges
                    .get(token_hash)
                    .filter(|(_, _, exp)| *exp >= now)
                    .map(|(uid, wid, _)| (*uid, *wid)))
            }
        }
    }

    pub async fn delete_mfa_challenge(&self, token_hash: &str) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query("DELETE FROM mfa_challenges WHERE token_hash = $1")
                    .bind(token_hash)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                mem.write().await.mfa_challenges.remove(token_hash);
                Ok(())
            }
        }
    }

    pub async fn create_password_reset_token(
        &self,
        user_id: Uuid,
        token_hash: &str,
        ttl_mins: i64,
    ) -> Result<DateTime<Utc>, String> {
        let expires_at = Utc::now() + Duration::minutes(ttl_mins);
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO password_reset_tokens (user_id, token_hash, expires_at)
                     VALUES ($1, $2, $3)",
                )
                .bind(user_id)
                .bind(token_hash)
                .bind(expires_at)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(expires_at)
            }
            Backend::Memory(mem) => {
                mem.write()
                    .await
                    .password_resets
                    .insert(token_hash.to_string(), (user_id, expires_at, None));
                Ok(expires_at)
            }
        }
    }

    pub async fn consume_password_reset_token(
        &self,
        token_hash: &str,
    ) -> Result<Option<Uuid>, String> {
        let now = Utc::now();
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "UPDATE password_reset_tokens
                     SET used_at = now()
                     WHERE token_hash = $1 AND used_at IS NULL AND expires_at >= now()
                     RETURNING user_id",
                )
                .bind(token_hash)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(|r| r.get("user_id")))
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some((uid, exp, used)) = guard.password_resets.get_mut(token_hash) else {
                    return Ok(None);
                };
                if used.is_some() || *exp < now {
                    return Ok(None);
                }
                *used = Some(now);
                Ok(Some(*uid))
            }
        }
    }

    pub async fn get_user_session_by_id(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Option<AuthenticatedSession>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT u.id AS user_id, u.email, u.display_name, u.is_instance_admin,
                            w.id AS ws_id, w.slug AS ws_slug, w.name AS ws_name, wm.role
                     FROM users u
                     JOIN workspace_members wm ON wm.user_id = u.id
                     JOIN workspaces w ON w.id = wm.workspace_id
                     WHERE u.id = $1 AND w.id = $2",
                )
                .bind(user_id)
                .bind(workspace_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(|r| AuthenticatedSession {
                    user: UserSummary {
                        id: r.get("user_id"),
                        email: r.get("email"),
                        display_name: r.get("display_name"),
                        is_instance_admin: r.get("is_instance_admin"),
                    },
                    workspace: WorkspaceSummary {
                        id: r.get("ws_id"),
                        slug: r.get("ws_slug"),
                        name: r.get("ws_name"),
                        role: r.get("role"),
                    },
                }))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let Some(u) = guard.users.iter().find(|u| u.id == user_id) else {
                    return Ok(None);
                };
                let Some(w) = guard.workspaces.iter().find(|w| w.id == workspace_id) else {
                    return Ok(None);
                };
                Ok(Some(AuthenticatedSession {
                    user: UserSummary {
                        id: u.id,
                        email: u.email.clone(),
                        display_name: u.display_name.clone(),
                        is_instance_admin: u.is_instance_admin,
                    },
                    workspace: WorkspaceSummary {
                        id: w.id,
                        slug: w.slug.clone(),
                        name: w.name.clone(),
                        role: u.role.clone(),
                    },
                }))
            }
        }
    }

    pub async fn bind_user_oauth(
        &self,
        user_id: Uuid,
        provider: &str,
        subject: &str,
    ) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "UPDATE users SET oauth_provider = $2, oauth_subject = $3, updated_at = now()
                     WHERE id = $1",
                )
                .bind(user_id)
                .bind(provider)
                .bind(subject)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                mem.write()
                    .await
                    .user_oauth
                    .insert(user_id, (provider.to_string(), subject.to_string()));
                Ok(())
            }
        }
    }

    pub async fn create_sso_user(
        &self,
        email: &str,
        display_name: &str,
        provider: &str,
        subject: &str,
    ) -> Result<AuthenticatedSession, String> {
        let email_norm = email.trim().to_lowercase();
        let ws_name = format!("{display_name}'s Workspace");
        let ws_slug = format!("{}-{}", slugify(display_name), &Uuid::new_v4().to_string()[..6]);
        match &self.backend {
            Backend::Postgres(pool) => {
                let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
                let user_id: Uuid = sqlx::query(
                    "INSERT INTO users (email, display_name, oauth_provider, oauth_subject, is_instance_admin)
                     VALUES ($1, $2, $3, $4, FALSE) RETURNING id",
                )
                .bind(&email_norm)
                .bind(display_name)
                .bind(provider)
                .bind(subject)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?
                .get("id");
                let ws_id: Uuid = sqlx::query(
                    "INSERT INTO workspaces (slug, name) VALUES ($1, $2) RETURNING id",
                )
                .bind(&ws_slug)
                .bind(&ws_name)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?
                .get("id");
                sqlx::query(
                    "INSERT INTO workspace_members (workspace_id, user_id, role)
                     VALUES ($1, $2, 'owner')",
                )
                .bind(ws_id)
                .bind(user_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                tx.commit().await.map_err(|e| e.to_string())?;
                Ok(AuthenticatedSession {
                    user: UserSummary {
                        id: user_id,
                        email: email_norm,
                        display_name: display_name.to_string(),
                        is_instance_admin: false,
                    },
                    workspace: WorkspaceSummary {
                        id: ws_id,
                        slug: ws_slug,
                        name: ws_name,
                        role: "owner".to_string(),
                    },
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let user_id = Uuid::new_v4();
                let ws_id = Uuid::new_v4();
                guard.workspaces.push(MemoryWorkspace {
                    id: ws_id,
                    slug: ws_slug.clone(),
                    name: ws_name.clone(),
                });
                guard.users.push(MemoryUser {
                    id: user_id,
                    email: email_norm.clone(),
                    display_name: display_name.to_string(),
                    password_hash: String::new(),
                    is_instance_admin: false,
                    workspace_id: ws_id,
                    role: "owner".to_string(),
                });
                guard
                    .user_oauth
                    .insert(user_id, (provider.to_string(), subject.to_string()));
                Ok(AuthenticatedSession {
                    user: UserSummary {
                        id: user_id,
                        email: email_norm,
                        display_name: display_name.to_string(),
                        is_instance_admin: false,
                    },
                    workspace: WorkspaceSummary {
                        id: ws_id,
                        slug: ws_slug,
                        name: ws_name,
                        role: "owner".to_string(),
                    },
                })
            }
        }
    }

    pub async fn set_node_cert_fingerprint(
        &self,
        workspace_id: Uuid,
        node_id: Uuid,
        fingerprint: Option<&str>,
    ) -> Result<bool, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "UPDATE nodes SET cert_fingerprint_sha256 = $3, updated_at = now()
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(node_id)
                .bind(fingerprint)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let belongs = guard
                    .nodes
                    .get(&node_id)
                    .map(|n| n.record.workspace_id == workspace_id)
                    .unwrap_or(false);
                if !belongs {
                    return Ok(false);
                }
                match fingerprint {
                    Some(fp) => {
                        guard.node_cert_fingerprints.insert(node_id, fp.to_string());
                    }
                    None => {
                        guard.node_cert_fingerprints.remove(&node_id);
                    }
                }
                Ok(true)
            }
        }
    }

    pub async fn get_node_cert_fingerprint(&self, node_id: Uuid) -> Result<Option<String>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT cert_fingerprint_sha256 FROM nodes WHERE id = $1",
                )
                .bind(node_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.and_then(|r| r.get::<Option<String>, _>("cert_fingerprint_sha256")))
            }
            Backend::Memory(mem) => Ok(mem.read().await.node_cert_fingerprints.get(&node_id).cloned()),
        }
    }

    pub async fn update_session_workspace(
        &self,
        token_hash: &str,
        workspace_id: Uuid,
    ) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query("UPDATE sessions SET workspace_id = $2 WHERE token_hash = $1")
                    .bind(token_hash)
                    .bind(workspace_id)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                if let Some(sess) = mem.write().await.sessions.get_mut(token_hash) {
                    sess.workspace_id = workspace_id;
                }
                Ok(())
            }
        }
    }

    pub async fn register_memory_workspace(&self, ws: &WorkspaceSummary) {
        if let Backend::Memory(mem) = &self.backend {
            let mut guard = mem.write().await;
            if !guard.workspaces.iter().any(|w| w.id == ws.id) {
                guard.workspaces.push(MemoryWorkspace {
                    id: ws.id,
                    slug: ws.slug.clone(),
                    name: ws.name.clone(),
                });
            }
        }
    }

    pub async fn register_memory_invited_user(
        &self,
        sess: &AuthenticatedSession,
        password_hash: &str,
    ) {
        if let Backend::Memory(mem) = &self.backend {
            let mut guard = mem.write().await;
            if !guard.workspaces.iter().any(|w| w.id == sess.workspace.id) {
                guard.workspaces.push(MemoryWorkspace {
                    id: sess.workspace.id,
                    slug: sess.workspace.slug.clone(),
                    name: sess.workspace.name.clone(),
                });
            }
            if !guard.users.iter().any(|u| u.id == sess.user.id) {
                guard.users.push(MemoryUser {
                    id: sess.user.id,
                    email: sess.user.email.clone(),
                    display_name: sess.user.display_name.clone(),
                    password_hash: password_hash.into(),
                    is_instance_admin: sess.user.is_instance_admin,
                    workspace_id: sess.workspace.id,
                    role: sess.workspace.role.clone(),
                });
            }
        }
    }

    pub async fn create_enrollment_token(
        &self,
        workspace_id: Uuid,
        created_by: Uuid,
        token_hash: &str,
        node_name_hint: Option<&str>,
        ttl_mins: i64,
    ) -> Result<DateTime<Utc>, String> {
        let expires_at = Utc::now() + Duration::minutes(ttl_mins);
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO node_enrollment_tokens
                        (workspace_id, token_hash, node_name_hint, expires_at, created_by)
                     VALUES ($1, $2, $3, $4, $5)",
                )
                .bind(workspace_id)
                .bind(token_hash)
                .bind(node_name_hint)
                .bind(expires_at)
                .bind(created_by)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(expires_at)
            }
            Backend::Memory(mem) => {
                mem.write().await.enrollment_tokens.insert(
                    token_hash.into(),
                    MemoryEnrollmentToken {
                        workspace_id,
                        node_name_hint: node_name_hint.map(Into::into),
                        expires_at,
                        consumed: false,
                    },
                );
                Ok(expires_at)
            }
        }
    }

    pub async fn enroll_node_with_token(
        &self,
        enroll_token_hash: &str,
        requested_name: Option<&str>,
        hostname: &str,
        os: &str,
        arch: &str,
        node_token_hash: &str,
    ) -> Result<EnrolledNode, String> {
        let now = Utc::now();
        match &self.backend {
            Backend::Postgres(pool) => {
                let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
                let row = sqlx::query(
                    "SELECT id, workspace_id, node_name_hint, expires_at, consumed_at
                     FROM node_enrollment_tokens
                     WHERE token_hash = $1
                     FOR UPDATE",
                )
                .bind(enroll_token_hash)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

                let Some(row) = row else {
                    return Err("invalid_enrollment_token".into());
                };
                if row.get::<Option<DateTime<Utc>>, _>("consumed_at").is_some() {
                    return Err("enrollment_token_used".into());
                }
                if row.get::<DateTime<Utc>, _>("expires_at") <= now {
                    return Err("enrollment_token_expired".into());
                }

                let token_id: Uuid = row.get("id");
                let workspace_id: Uuid = row.get("workspace_id");
                let hint: Option<String> = row.get("node_name_hint");
                let node_name = requested_name
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from)
                    .or(hint)
                    .unwrap_or_else(|| hostname.to_string());

                let node_row = sqlx::query(
                    "INSERT INTO nodes (workspace_id, name, hostname, status, os, arch, node_token_hash)
                     VALUES ($1, $2, $3, 'offline', $4, $5, $6)
                     ON CONFLICT (workspace_id, name) DO UPDATE
                     SET hostname = EXCLUDED.hostname,
                         os = EXCLUDED.os,
                         arch = EXCLUDED.arch,
                         node_token_hash = EXCLUDED.node_token_hash,
                         updated_at = now()
                     RETURNING id, workspace_id, name, hostname, status, agent_version, os, arch, last_heartbeat_at",
                )
                .bind(workspace_id)
                .bind(&node_name)
                .bind(hostname)
                .bind(os)
                .bind(arch)
                .bind(node_token_hash)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

                sqlx::query("UPDATE node_enrollment_tokens SET consumed_at = now() WHERE id = $1")
                    .bind(token_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;

                tx.commit().await.map_err(|e| e.to_string())?;

                Ok(EnrolledNode {
                    id: node_row.get("id"),
                    workspace_id: node_row.get("workspace_id"),
                    name: node_row.get("name"),
                    hostname: node_row.get("hostname"),
                    status: node_row.get("status"),
                    agent_version: node_row.get("agent_version"),
                    os: node_row.get("os"),
                    arch: node_row.get("arch"),
                    last_heartbeat_at: node_row.get("last_heartbeat_at"),
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(tok) = guard.enrollment_tokens.get_mut(enroll_token_hash) else {
                    return Err("invalid_enrollment_token".into());
                };
                if tok.consumed {
                    return Err("enrollment_token_used".into());
                }
                if tok.expires_at <= now {
                    return Err("enrollment_token_expired".into());
                }
                tok.consumed = true;
                let workspace_id = tok.workspace_id;
                let node_name = requested_name
                    .filter(|s| !s.trim().is_empty())
                    .map(String::from)
                    .or_else(|| tok.node_name_hint.clone())
                    .unwrap_or_else(|| hostname.to_string());

                let id = Uuid::new_v4();
                let record = EnrolledNode {
                    id,
                    workspace_id,
                    name: node_name,
                    hostname: hostname.into(),
                    status: "offline".into(),
                    agent_version: String::new(),
                    os: os.into(),
                    arch: arch.into(),
                    last_heartbeat_at: None,
                };
                guard.nodes.insert(
                    id,
                    MemoryNode {
                        record: record.clone(),
                        token_hash: Some(node_token_hash.into()),
                    },
                );
                Ok(record)
            }
        }
    }

    pub async fn verify_node_token(&self, token_hash: &str) -> Result<Option<Uuid>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id FROM nodes WHERE node_token_hash = $1 AND status != 'revoked'",
                )
                .bind(token_hash)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(|r| r.get("id")))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .nodes
                    .values()
                    .find(|n| n.token_hash.as_deref() == Some(token_hash))
                    .map(|n| n.record.id))
            }
        }
    }

    pub async fn update_node_runtime_status(
        &self,
        node_id: Uuid,
        status: &str,
        hostname: Option<&str>,
        agent_version: Option<&str>,
        os: Option<&str>,
        arch: Option<&str>,
    ) -> Result<(), String> {
        let now = Utc::now();
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "UPDATE nodes
                     SET status = $2,
                         hostname = COALESCE($3, hostname),
                         agent_version = COALESCE($4, agent_version),
                         os = COALESCE($5, os),
                         arch = COALESCE($6, arch),
                         last_heartbeat_at = CASE WHEN $2 = 'online' THEN $7 ELSE last_heartbeat_at END,
                         updated_at = $7
                     WHERE id = $1",
                )
                .bind(node_id)
                .bind(status)
                .bind(hostname)
                .bind(agent_version)
                .bind(os)
                .bind(arch)
                .bind(now)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                if let Some(node) = mem.write().await.nodes.get_mut(&node_id) {
                    node.record.status = status.into();
                    if let Some(h) = hostname {
                        node.record.hostname = h.into();
                    }
                    if let Some(v) = agent_version {
                        node.record.agent_version = v.into();
                    }
                    if let Some(o) = os {
                        node.record.os = o.into();
                    }
                    if let Some(a) = arch {
                        node.record.arch = a.into();
                    }
                    if status == "online" {
                        node.record.last_heartbeat_at = Some(now);
                    }
                }
                Ok(())
            }
        }
    }

    pub async fn mark_all_nodes_offline(&self) -> Result<u64, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "UPDATE nodes SET status = 'offline', updated_at = NOW() WHERE status = 'online'",
                )
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected())
            }
            Backend::Memory(_) => Ok(0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn ensure_bootstrap_node(
        &self,
        workspace_id: Uuid,
        node_id: Uuid,
        name: &str,
        hostname: &str,
        agent_version: &str,
        os: &str,
        arch: &str,
    ) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO nodes (id, workspace_id, name, hostname, status, agent_version, os, arch, last_heartbeat_at)
                     VALUES ($1, $2, $3, $4, 'online', $5, $6, $7, NOW())
                     ON CONFLICT DO NOTHING",
                )
                .bind(node_id)
                .bind(workspace_id)
                .bind(name)
                .bind(hostname)
                .bind(agent_version)
                .bind(os)
                .bind(arch)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(_) => Ok(()),
        }
    }

    pub async fn node_workspace_id(&self, node_id: Uuid) -> Result<Option<Uuid>, String> {
        match &self.backend {
            Backend::Postgres(pool) => sqlx::query_scalar("SELECT workspace_id FROM nodes WHERE id = $1 AND status <> 'revoked'")
                .bind(node_id).fetch_optional(pool).await.map_err(|error| error.to_string()),
            Backend::Memory(memory) => Ok(memory.read().await.nodes.get(&node_id)
                .filter(|node| node.record.status != "revoked").map(|node| node.record.workspace_id)),
        }
    }

    pub async fn list_workspace_nodes(&self, workspace_id: Uuid) -> Result<Vec<EnrolledNode>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, name, hostname, status, agent_version, os, arch, last_heartbeat_at
                     FROM nodes
                     WHERE workspace_id = $1
                     ORDER BY name ASC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| EnrolledNode {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        name: r.get("name"),
                        hostname: r.get("hostname"),
                        status: r.get("status"),
                        agent_version: r.get("agent_version"),
                        os: r.get("os"),
                        arch: r.get("arch"),
                        last_heartbeat_at: r.get("last_heartbeat_at"),
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<EnrolledNode> = guard
                    .nodes
                    .values()
                    .filter(|n| n.record.workspace_id == workspace_id)
                    .map(|n| n.record.clone())
                    .collect();
                list.sort_by(|a, b| a.name.cmp(&b.name));
                Ok(list)
            }
        }
    }

    pub async fn list_projects(&self, workspace_id: Uuid) -> Result<Vec<ProjectRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT p.id, p.workspace_id, p.slug, p.name, p.description, p.created_at,
                            (
                                SELECT e.id FROM environments e
                                WHERE e.project_id = p.id
                                ORDER BY (e.name = 'production') DESC, e.created_at ASC
                                LIMIT 1
                            ) AS env_id
                     FROM projects p
                     WHERE p.workspace_id = $1
                     ORDER BY p.created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| ProjectRecord {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        slug: r.get("slug"),
                        name: r.get("name"),
                        description: r.get("description"),
                        default_environment_id: r.get("env_id"),
                        created_at: r.get("created_at"),
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .projects
                    .iter()
                    .filter(|p| p.workspace_id == workspace_id)
                    .cloned()
                    .collect())
            }
        }
    }

    pub async fn create_project(
        &self,
        workspace_id: Uuid,
        name: &str,
        description: &str,
    ) -> Result<ProjectRecord, String> {
        let slug = slugify(name);
        match &self.backend {
            Backend::Postgres(pool) => {
                let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
                let row = sqlx::query(
                    "INSERT INTO projects (workspace_id, slug, name, description)
                     VALUES ($1, $2, $3, $4)
                     RETURNING id, created_at",
                )
                .bind(workspace_id)
                .bind(&slug)
                .bind(name)
                .bind(description)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

                let project_id: Uuid = row.get("id");
                let created_at: DateTime<Utc> = row.get("created_at");

                let env_id: Uuid = sqlx::query(
                    "INSERT INTO environments (project_id, name) VALUES ($1, 'production') RETURNING id",
                )
                .bind(project_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?
                .get("id");

                tx.commit().await.map_err(|e| e.to_string())?;

                Ok(ProjectRecord {
                    id: project_id,
                    workspace_id,
                    slug,
                    name: name.into(),
                    description: description.into(),
                    default_environment_id: env_id,
                    created_at,
                })
            }
            Backend::Memory(mem) => {
                let project_id = Uuid::new_v4();
                let env_id = Uuid::new_v4();
                let now = Utc::now();
                let record = ProjectRecord {
                    id: project_id,
                    workspace_id,
                    slug,
                    name: name.into(),
                    description: description.into(),
                    default_environment_id: env_id,
                    created_at: now,
                };
                let mut guard = mem.write().await;
                guard.projects.push(record.clone());
                guard.environments.push(EnvironmentRecord {
                    id: env_id,
                    project_id,
                    name: "production".into(),
                    created_at: now,
                });
                Ok(record)
            }
        }
    }

    pub async fn get_project(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
    ) -> Result<Option<ProjectRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT p.id, p.workspace_id, p.slug, p.name, p.description, p.created_at,
                            (
                                SELECT e.id FROM environments e
                                WHERE e.project_id = p.id
                                ORDER BY (e.name = 'production') DESC, e.created_at ASC
                                LIMIT 1
                            ) AS env_id
                     FROM projects p
                     WHERE p.workspace_id = $1 AND p.id = $2
                     LIMIT 1",
                )
                .bind(workspace_id)
                .bind(project_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row.map(|r| ProjectRecord {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    slug: r.get("slug"),
                    name: r.get("name"),
                    description: r.get("description"),
                    default_environment_id: r.get("env_id"),
                    created_at: r.get("created_at"),
                }))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .projects
                    .iter()
                    .find(|p| p.workspace_id == workspace_id && p.id == project_id)
                    .cloned())
            }
        }
    }

    pub async fn update_project(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
        name: Option<&str>,
        description: Option<&str>,
    ) -> Result<Option<ProjectRecord>, String> {
        let new_slug = name.map(slugify);
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "UPDATE projects p
                     SET name = COALESCE($3, p.name),
                         slug = COALESCE($4, p.slug),
                         description = COALESCE($5, p.description),
                         updated_at = now()
                     FROM environments e
                     WHERE e.project_id = p.id
                       AND p.workspace_id = $1
                       AND p.id = $2
                     RETURNING p.id, p.workspace_id, p.slug, p.name, p.description, p.created_at,
                               e.id AS env_id",
                )
                .bind(workspace_id)
                .bind(project_id)
                .bind(name)
                .bind(new_slug.as_deref())
                .bind(description)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row.map(|r| ProjectRecord {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    slug: r.get("slug"),
                    name: r.get("name"),
                    description: r.get("description"),
                    default_environment_id: r.get("env_id"),
                    created_at: r.get("created_at"),
                }))
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if let Some(ref slug) = new_slug {
                    let conflict = guard.projects.iter().any(|p| {
                        p.workspace_id == workspace_id && p.id != project_id && p.slug == *slug
                    });
                    if conflict {
                        return Err("A project with that name already exists".into());
                    }
                }
                let Some(project) = guard
                    .projects
                    .iter_mut()
                    .find(|p| p.workspace_id == workspace_id && p.id == project_id)
                else {
                    return Ok(None);
                };
                if let Some(n) = name {
                    project.name = n.into();
                    project.slug = new_slug.unwrap_or_else(|| slugify(n));
                }
                if let Some(d) = description {
                    project.description = d.into();
                }
                Ok(Some(project.clone()))
            }
        }
    }

    pub async fn delete_project(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
    ) -> Result<DeleteProjectResult, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let exists: bool = sqlx::query(
                    "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace_id = $1 AND id = $2) AS exists",
                )
                .bind(workspace_id)
                .bind(project_id)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?
                .get("exists");

                if !exists {
                    return Ok(DeleteProjectResult::NotFound);
                }

                let app_count: i64 = sqlx::query(
                    "SELECT COUNT(*) AS count
                     FROM applications a
                     JOIN environments e ON e.id = a.environment_id
                     WHERE a.workspace_id = $1 AND e.project_id = $2",
                )
                .bind(workspace_id)
                .bind(project_id)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?
                .get("count");

                if app_count > 0 {
                    return Ok(DeleteProjectResult::HasApplications(app_count as usize));
                }

                let res = sqlx::query("DELETE FROM projects WHERE workspace_id = $1 AND id = $2")
                    .bind(workspace_id)
                    .bind(project_id)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;

                if res.rows_affected() > 0 {
                    Ok(DeleteProjectResult::Deleted)
                } else {
                    Ok(DeleteProjectResult::NotFound)
                }
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let exists = guard
                    .projects
                    .iter()
                    .any(|p| p.workspace_id == workspace_id && p.id == project_id);
                if !exists {
                    return Ok(DeleteProjectResult::NotFound);
                }
                let app_count = guard
                    .applications
                    .values()
                    .filter(|a| {
                        a.record.workspace_id == workspace_id && a.record.project_id == project_id
                    })
                    .count();
                if app_count > 0 {
                    return Ok(DeleteProjectResult::HasApplications(app_count));
                }
                guard
                    .projects
                    .retain(|p| !(p.workspace_id == workspace_id && p.id == project_id));
                Ok(DeleteProjectResult::Deleted)
            }
        }
    }

    pub async fn list_applications(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<ApplicationRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT a.id, a.workspace_id, e.project_id, a.environment_id, a.node_id,
                            a.slug, a.name, a.build_strategy, a.git_repository, a.git_branch,
                            a.github_connection_id, a.github_repo_full_name,
                            a.image, a.dockerfile_path, a.compose_path, a.inline_compose_yaml, a.inline_compose_files_json, a.compose_port_overrides_json, a.healthcheck_path,
                            a.container_port, (a.webhook_secret_ciphertext IS NOT NULL) AS has_webhook_secret,
                            a.pr_previews_enabled, a.preview_base_domain,
                            a.active_deployment_id, a.memory_limit_mb, a.cpu_limit, a.pids_limit,
                            a.base_dir, a.watch_paths, a.registry_id,
                            a.git_provider, a.git_deploy_key_id, a.gpu_passthrough, a.gpu_device_path,
                            a.created_at
                     FROM applications a
                     JOIN environments e ON e.id = a.environment_id
                     WHERE a.workspace_id = $1
                     ORDER BY a.created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows.into_iter().map(row_to_application).collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut apps: Vec<ApplicationRecord> = guard
                    .applications
                    .values()
                    .filter(|a| a.record.workspace_id == workspace_id)
                    .map(|a| a.record.clone())
                    .collect();
                apps.sort_by_key(|b| std::cmp::Reverse(b.created_at));
                Ok(apps)
            }
        }
    }

    pub async fn get_application(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
    ) -> Result<Option<ApplicationRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT a.id, a.workspace_id, e.project_id, a.environment_id, a.node_id,
                            a.slug, a.name, a.build_strategy, a.git_repository, a.git_branch,
                            a.github_connection_id, a.github_repo_full_name,
                            a.image, a.dockerfile_path, a.compose_path, a.inline_compose_yaml, a.inline_compose_files_json, a.compose_port_overrides_json, a.healthcheck_path,
                            a.container_port, (a.webhook_secret_ciphertext IS NOT NULL) AS has_webhook_secret,
                            a.pr_previews_enabled, a.preview_base_domain,
                            a.active_deployment_id, a.memory_limit_mb, a.cpu_limit, a.pids_limit,
                            a.base_dir, a.watch_paths, a.registry_id,
                            a.git_provider, a.git_deploy_key_id, a.gpu_passthrough, a.gpu_device_path,
                            a.created_at
                     FROM applications a
                     JOIN environments e ON e.id = a.environment_id
                     WHERE a.workspace_id = $1 AND a.id = $2",
                )
                .bind(workspace_id)
                .bind(app_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row.map(row_to_application))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .applications
                    .get(&app_id)
                    .filter(|a| a.record.workspace_id == workspace_id)
                    .map(|a| a.record.clone()))
            }
        }
    }

    pub async fn get_application_for_webhook(
        &self,
        app_id: Uuid,
    ) -> Result<Option<(ApplicationRecord, Option<EncryptedSecret>)>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT a.id, a.workspace_id, e.project_id, a.environment_id, a.node_id,
                            a.slug, a.name, a.build_strategy, a.git_repository, a.git_branch,
                            a.github_connection_id, a.github_repo_full_name,
                            a.image, a.dockerfile_path, a.compose_path, a.inline_compose_yaml, a.inline_compose_files_json, a.compose_port_overrides_json, a.healthcheck_path,
                            a.container_port, (a.webhook_secret_ciphertext IS NOT NULL) AS has_webhook_secret,
                            a.pr_previews_enabled, a.preview_base_domain,
                            a.webhook_secret_ciphertext, a.webhook_secret_nonce,
                            a.active_deployment_id, a.memory_limit_mb, a.cpu_limit, a.pids_limit,
                            a.base_dir, a.watch_paths, a.registry_id,
                            a.git_provider, a.git_deploy_key_id, a.gpu_passthrough, a.gpu_device_path,
                            a.created_at
                     FROM applications a
                     JOIN environments e ON e.id = a.environment_id
                     WHERE a.id = $1",
                )
                .bind(app_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row.map(|r| {
                    let ct: Option<Vec<u8>> = r.get("webhook_secret_ciphertext");
                    let nonce: Option<Vec<u8>> = r.get("webhook_secret_nonce");
                    let secret = match (ct, nonce) {
                        (Some(ciphertext), Some(nonce)) => Some(EncryptedSecret { ciphertext, nonce }),
                        _ => None,
                    };
                    (row_to_application(r), secret)
                }))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .applications
                    .get(&app_id)
                    .map(|a| (a.record.clone(), a.webhook_secret.clone())))
            }
        }
    }

    pub async fn create_application(
        &self,
        input: CreateApplicationInput,
    ) -> Result<ApplicationRecord, String> {
        let ct = input.webhook_secret.as_ref().map(|s| s.ciphertext.clone());
        let nonce = input.webhook_secret.as_ref().map(|s| s.nonce.clone());
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "INSERT INTO applications (
                        workspace_id, environment_id, node_id, slug, name, build_strategy,
                        git_repository, git_branch, github_connection_id, github_repo_full_name,
                        image, dockerfile_path, compose_path, inline_compose_yaml, inline_compose_files_json, compose_port_overrides_json,
                        healthcheck_path, container_port, webhook_secret_ciphertext, webhook_secret_nonce
                     ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)
                     RETURNING id, created_at",
                )
                .bind(input.workspace_id)
                .bind(input.environment_id)
                .bind(input.node_id)
                .bind(&input.slug)
                .bind(&input.name)
                .bind(input.build_strategy.as_str())
                .bind(&input.git_repository)
                .bind(&input.git_branch)
                .bind(input.github_connection_id)
                .bind(&input.github_repo_full_name)
                .bind(&input.image)
                .bind(&input.dockerfile_path)
                .bind(&input.compose_path)
                .bind(&input.inline_compose_yaml)
                .bind(&input.inline_compose_files_json)
                .bind(&input.compose_port_overrides_json)
                .bind(&input.healthcheck_path)
                .bind(i32::from(input.container_port))
                .bind(ct)
                .bind(nonce)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(ApplicationRecord {
                    id: row.get("id"),
                    workspace_id: input.workspace_id,
                    project_id: input.project_id,
                    environment_id: input.environment_id,
                    node_id: input.node_id,
                    slug: input.slug,
                    name: input.name,
                    build_strategy: input.build_strategy,
                    git_repository: input.git_repository,
                    git_branch: input.git_branch,
                    github_connection_id: input.github_connection_id,
                    github_repo_full_name: input.github_repo_full_name,
                    image: input.image,
                    dockerfile_path: input.dockerfile_path,
                    compose_path: input.compose_path,
                    inline_compose_yaml: input.inline_compose_yaml,
                    inline_compose_files_json: input.inline_compose_files_json,
                    compose_port_overrides_json: input.compose_port_overrides_json,
                    healthcheck_path: input.healthcheck_path,
                    container_port: input.container_port,
                    has_webhook_secret: input.webhook_secret.is_some(),
                    pr_previews_enabled: false,
                    preview_base_domain: None,
                    active_deployment_id: None,
                    memory_limit_mb: None,
                    cpu_limit: None,
                    pids_limit: None,
                    base_dir: None,
                    watch_paths: Vec::new(),
                    registry_id: None,
                    git_provider: Some("github".into()),
                    git_deploy_key_id: None,
                    gpu_passthrough: false,
                    gpu_device_path: None,
                    created_at: row.get("created_at"),
                })
            }
            Backend::Memory(mem) => {
                let id = Uuid::new_v4();
                let record = ApplicationRecord {
                    id,
                    workspace_id: input.workspace_id,
                    project_id: input.project_id,
                    environment_id: input.environment_id,
                    node_id: input.node_id,
                    slug: input.slug,
                    name: input.name,
                    build_strategy: input.build_strategy,
                    git_repository: input.git_repository,
                    git_branch: input.git_branch,
                    github_connection_id: input.github_connection_id,
                    github_repo_full_name: input.github_repo_full_name,
                    image: input.image,
                    dockerfile_path: input.dockerfile_path,
                    compose_path: input.compose_path,
                    inline_compose_yaml: input.inline_compose_yaml,
                    inline_compose_files_json: input.inline_compose_files_json,
                    compose_port_overrides_json: input.compose_port_overrides_json,
                    healthcheck_path: input.healthcheck_path,
                    container_port: input.container_port,
                    has_webhook_secret: input.webhook_secret.is_some(),
                    pr_previews_enabled: false,
                    preview_base_domain: None,
                    active_deployment_id: None,
                    memory_limit_mb: None,
                    cpu_limit: None,
                    pids_limit: None,
                    base_dir: None,
                    watch_paths: Vec::new(),
                    registry_id: None,
                    git_provider: Some("github".into()),
                    git_deploy_key_id: None,
                    gpu_passthrough: false,
                    gpu_device_path: None,
                    created_at: Utc::now(),
                };
                mem.write().await.applications.insert(
                    id,
                    MemoryApplication {
                        record: record.clone(),
                        webhook_secret: input.webhook_secret,
                    },
                );
                Ok(record)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_application(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        node_id: Option<Option<Uuid>>,
        git_branch: Option<String>,
        container_port: Option<u16>,
        healthcheck_path: Option<String>,
        pr_previews_enabled: Option<bool>,
        preview_base_domain: Option<Option<String>>,
        memory_limit_mb: Option<Option<i32>>,
        cpu_limit: Option<Option<f32>>,
        pids_limit: Option<Option<i32>>,
        base_dir: Option<Option<String>>,
        watch_paths: Option<Vec<String>>,
        registry_id: Option<Option<Uuid>>,
        environment_id: Option<Uuid>,
        git_provider: Option<String>,
        git_deploy_key_id: Option<Option<Uuid>>,
        gpu_passthrough: Option<bool>,
        gpu_device_path: Option<Option<String>>,
    ) -> Result<Option<ApplicationRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let current = self.get_application(workspace_id, app_id).await?;
                let Some(mut app) = current else {
                    return Ok(None);
                };
                if let Some(nid) = node_id {
                    app.node_id = nid;
                }
                if let Some(br) = git_branch {
                    app.git_branch = Some(br);
                }
                if let Some(p) = container_port {
                    app.container_port = p.max(1);
                }
                if let Some(hc) = healthcheck_path {
                    app.healthcheck_path = Some(hc);
                }
                if let Some(en) = pr_previews_enabled {
                    app.pr_previews_enabled = en;
                }
                if let Some(dom) = preview_base_domain {
                    app.preview_base_domain = dom;
                }
                if let Some(mem) = memory_limit_mb {
                    app.memory_limit_mb = mem;
                }
                if let Some(cpu) = cpu_limit {
                    app.cpu_limit = cpu;
                }
                if let Some(pids) = pids_limit {
                    app.pids_limit = pids;
                }
                if let Some(bd) = base_dir {
                    app.base_dir = bd;
                }
                if let Some(wp) = watch_paths {
                    app.watch_paths = wp;
                }
                if let Some(rid) = registry_id {
                    app.registry_id = rid;
                }
                if let Some(eid) = environment_id {
                    app.environment_id = eid;
                }
                if let Some(gp) = git_provider {
                    app.git_provider = Some(gp);
                }
                if let Some(dk) = git_deploy_key_id {
                    app.git_deploy_key_id = dk;
                }
                if let Some(gpu) = gpu_passthrough {
                    app.gpu_passthrough = gpu;
                }
                if let Some(dev) = gpu_device_path {
                    app.gpu_device_path = dev;
                }

                sqlx::query(
                    "UPDATE applications
                     SET node_id = $3, git_branch = $4, container_port = $5,
                         healthcheck_path = $6, pr_previews_enabled = $7,
                         preview_base_domain = $8, memory_limit_mb = $9,
                         cpu_limit = $10, pids_limit = $11, base_dir = $12,
                         watch_paths = $13, registry_id = $14, environment_id = $15,
                         git_provider = $16, git_deploy_key_id = $17,
                         gpu_passthrough = $18, gpu_device_path = $19,
                         updated_at = now()
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(app.node_id)
                .bind(&app.git_branch)
                .bind(i32::from(app.container_port))
                .bind(&app.healthcheck_path)
                .bind(app.pr_previews_enabled)
                .bind(&app.preview_base_domain)
                .bind(app.memory_limit_mb)
                .bind(app.cpu_limit)
                .bind(app.pids_limit)
                .bind(&app.base_dir)
                .bind(&app.watch_paths)
                .bind(app.registry_id)
                .bind(app.environment_id)
                .bind(&app.git_provider)
                .bind(app.git_deploy_key_id)
                .bind(app.gpu_passthrough)
                .bind(&app.gpu_device_path)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(Some(app))
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(entry) = guard.applications.get_mut(&app_id) else {
                    return Ok(None);
                };
                if entry.record.workspace_id != workspace_id {
                    return Ok(None);
                }
                if let Some(nid) = node_id {
                    entry.record.node_id = nid;
                }
                if let Some(br) = git_branch {
                    entry.record.git_branch = Some(br);
                }
                if let Some(p) = container_port {
                    entry.record.container_port = p.max(1);
                }
                if let Some(hc) = healthcheck_path {
                    entry.record.healthcheck_path = Some(hc);
                }
                if let Some(en) = pr_previews_enabled {
                    entry.record.pr_previews_enabled = en;
                }
                if let Some(dom) = preview_base_domain {
                    entry.record.preview_base_domain = dom;
                }
                if let Some(m) = memory_limit_mb {
                    entry.record.memory_limit_mb = m;
                }
                if let Some(c) = cpu_limit {
                    entry.record.cpu_limit = c;
                }
                if let Some(p) = pids_limit {
                    entry.record.pids_limit = p;
                }
                if let Some(bd) = base_dir {
                    entry.record.base_dir = bd;
                }
                if let Some(wp) = watch_paths {
                    entry.record.watch_paths = wp;
                }
                if let Some(rid) = registry_id {
                    entry.record.registry_id = rid;
                }
                if let Some(eid) = environment_id {
                    entry.record.environment_id = eid;
                }
                if let Some(gp) = git_provider {
                    entry.record.git_provider = Some(gp);
                }
                if let Some(dk) = git_deploy_key_id {
                    entry.record.git_deploy_key_id = dk;
                }
                if let Some(gpu) = gpu_passthrough {
                    entry.record.gpu_passthrough = gpu;
                }
                if let Some(dev) = gpu_device_path {
                    entry.record.gpu_device_path = dev;
                }
                Ok(Some(entry.record.clone()))
            }
        }
    }

    pub async fn set_application_compose_port_overrides(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        overrides_json: Option<String>,
    ) -> Result<Option<ApplicationRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "UPDATE applications
                     SET compose_port_overrides_json = $3, updated_at = now()
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(&overrides_json)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                if res.rows_affected() == 0 {
                    return Ok(None);
                }
                self.get_application(workspace_id, app_id).await
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(entry) = guard.applications.get_mut(&app_id) else {
                    return Ok(None);
                };
                if entry.record.workspace_id != workspace_id {
                    return Ok(None);
                }
                entry.record.compose_port_overrides_json = overrides_json;
                Ok(Some(entry.record.clone()))
            }
        }
    }

    pub async fn list_application_volumes(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
    ) -> Result<Vec<ApplicationVolumeRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, application_id, kind, name, host_path,
                            mount_path, file_content, read_only, created_at, updated_at
                     FROM application_volumes
                     WHERE workspace_id = $1 AND application_id = $2
                     ORDER BY mount_path ASC",
                )
                .bind(workspace_id)
                .bind(app_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let kind_str: String = r.get("kind");
                        ApplicationVolumeRecord {
                            id: r.get("id"),
                            workspace_id: r.get("workspace_id"),
                            application_id: r.get("application_id"),
                            kind: VolumeMountKind::parse(&kind_str)
                                .unwrap_or(VolumeMountKind::Volume),
                            name: r.get("name"),
                            host_path: r.get("host_path"),
                            mount_path: r.get("mount_path"),
                            file_content: r.get("file_content"),
                            read_only: r.get("read_only"),
                            created_at: r.get("created_at"),
                            updated_at: r.get("updated_at"),
                        }
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<ApplicationVolumeRecord> = guard
                    .volumes
                    .get(&app_id)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|v| v.workspace_id == workspace_id)
                    .collect();
                list.sort_by(|a, b| a.mount_path.cmp(&b.mount_path));
                Ok(list)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_application_volume(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        kind: VolumeMountKind,
        name: String,
        host_path: Option<String>,
        mount_path: String,
        file_content: Option<String>,
        read_only: bool,
    ) -> Result<ApplicationVolumeRecord, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let r = sqlx::query(
                    "INSERT INTO application_volumes
                        (workspace_id, application_id, kind, name, host_path, mount_path, file_content, read_only)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                     ON CONFLICT (application_id, mount_path)
                     DO UPDATE SET
                        kind = EXCLUDED.kind,
                        name = EXCLUDED.name,
                        host_path = EXCLUDED.host_path,
                        file_content = EXCLUDED.file_content,
                        read_only = EXCLUDED.read_only,
                        updated_at = now()
                     RETURNING id, workspace_id, application_id, kind, name, host_path,
                               mount_path, file_content, read_only, created_at, updated_at",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(kind.as_str())
                .bind(&name)
                .bind(&host_path)
                .bind(&mount_path)
                .bind(&file_content)
                .bind(read_only)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                let kind_str: String = r.get("kind");
                Ok(ApplicationVolumeRecord {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    application_id: r.get("application_id"),
                    kind: VolumeMountKind::parse(&kind_str).unwrap_or(kind),
                    name: r.get("name"),
                    host_path: r.get("host_path"),
                    mount_path: r.get("mount_path"),
                    file_content: r.get("file_content"),
                    read_only: r.get("read_only"),
                    created_at: r.get("created_at"),
                    updated_at: r.get("updated_at"),
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let now = Utc::now();
                let list = guard.volumes.entry(app_id).or_default();
                if let Some(existing) = list
                    .iter_mut()
                    .find(|v| v.workspace_id == workspace_id && v.mount_path == mount_path)
                {
                    existing.kind = kind;
                    existing.name = name;
                    existing.host_path = host_path;
                    existing.file_content = file_content;
                    existing.read_only = read_only;
                    existing.updated_at = now;
                    return Ok(existing.clone());
                }
                let rec = ApplicationVolumeRecord {
                    id: Uuid::new_v4(),
                    workspace_id,
                    application_id: app_id,
                    kind,
                    name,
                    host_path,
                    mount_path,
                    file_content,
                    read_only,
                    created_at: now,
                    updated_at: now,
                };
                list.push(rec.clone());
                Ok(rec)
            }
        }
    }

    pub async fn delete_application_volume(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        volume_id: Uuid,
    ) -> Result<bool, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM application_volumes
                     WHERE workspace_id = $1 AND application_id = $2 AND id = $3",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(volume_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(list) = guard.volumes.get_mut(&app_id) else {
                    return Ok(false);
                };
                let before = list.len();
                list.retain(|v| !(v.workspace_id == workspace_id && v.id == volume_id));
                Ok(list.len() < before)
            }
        }
    }

    pub async fn set_application_webhook_secret(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        secret: EncryptedSecret,
    ) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "UPDATE applications
                     SET webhook_secret_ciphertext = $3, webhook_secret_nonce = $4, updated_at = now()
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(&secret.ciphertext)
                .bind(&secret.nonce)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                if let Some(app) = mem.write().await.applications.get_mut(&app_id) {
                    if app.record.workspace_id == workspace_id {
                        app.webhook_secret = Some(secret);
                        app.record.has_webhook_secret = true;
                    }
                }
                Ok(())
            }
        }
    }

    pub async fn delete_application(&self, workspace_id: Uuid, app_id: Uuid) -> Result<bool, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM applications WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(app_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let belongs = guard
                    .applications
                    .get(&app_id)
                    .map(|a| a.record.workspace_id == workspace_id)
                    .unwrap_or(false);
                if belongs {
                    guard.applications.remove(&app_id);
                    guard.env_vars.remove(&app_id);
                    guard.routes.retain(|_, r| r.application_id != app_id);
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub async fn list_env_vars(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
    ) -> Result<Vec<EnvVarRow>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, application_id, key, ciphertext, nonce, is_build_time, is_secret, updated_at
                     FROM env_variables
                     WHERE workspace_id = $1 AND application_id = $2
                     ORDER BY key ASC",
                )
                .bind(workspace_id)
                .bind(app_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| EnvVarRow {
                        id: r.get("id"),
                        application_id: r.get("application_id"),
                        key: r.get("key"),
                        ciphertext: r.get("ciphertext"),
                        nonce: r.get("nonce"),
                        is_build_time: r.get("is_build_time"),
                        is_secret: r.get("is_secret"),
                        updated_at: r.get("updated_at"),
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut vars = guard.env_vars.get(&app_id).cloned().unwrap_or_default();
                vars.sort_by(|a, b| a.key.cmp(&b.key));
                Ok(vars)
            }
        }
    }

    pub async fn upsert_env_var(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        key: &str,
        secret: EncryptedSecret,
        is_build_time: bool,
        is_secret: bool,
    ) -> Result<EnvVarRow, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "INSERT INTO env_variables
                        (workspace_id, application_id, key, ciphertext, nonce, is_build_time, is_secret)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)
                     ON CONFLICT (application_id, key) DO UPDATE
                     SET ciphertext = EXCLUDED.ciphertext,
                         nonce = EXCLUDED.nonce,
                         is_build_time = EXCLUDED.is_build_time,
                         is_secret = EXCLUDED.is_secret,
                         updated_at = now()
                     RETURNING id, updated_at",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(key)
                .bind(&secret.ciphertext)
                .bind(&secret.nonce)
                .bind(is_build_time)
                .bind(is_secret)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(EnvVarRow {
                    id: row.get("id"),
                    application_id: app_id,
                    key: key.into(),
                    ciphertext: secret.ciphertext,
                    nonce: secret.nonce,
                    is_build_time,
                    is_secret,
                    updated_at: row.get("updated_at"),
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let list = guard.env_vars.entry(app_id).or_default();
                let now = Utc::now();
                if let Some(existing) = list.iter_mut().find(|v| v.key == key) {
                    existing.ciphertext = secret.ciphertext;
                    existing.nonce = secret.nonce;
                    existing.is_build_time = is_build_time;
                    existing.is_secret = is_secret;
                    existing.updated_at = now;
                    return Ok(existing.clone());
                }
                let row = EnvVarRow {
                    id: Uuid::new_v4(),
                    application_id: app_id,
                    key: key.into(),
                    ciphertext: secret.ciphertext,
                    nonce: secret.nonce,
                    is_build_time,
                    is_secret,
                    updated_at: now,
                };
                list.push(row.clone());
                Ok(row)
            }
        }
    }

    pub async fn upsert_env_vars_bulk(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        items: Vec<(String, EncryptedSecret, bool, bool)>,
    ) -> Result<Vec<EnvVarRow>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
                let mut rows = Vec::with_capacity(items.len());
                for (key, secret, is_build_time, is_secret) in items {
                    let row = sqlx::query(
                        "INSERT INTO env_variables
                            (workspace_id, application_id, key, ciphertext, nonce, is_build_time, is_secret)
                         VALUES ($1, $2, $3, $4, $5, $6, $7)
                         ON CONFLICT (application_id, key) DO UPDATE
                         SET ciphertext = EXCLUDED.ciphertext,
                             nonce = EXCLUDED.nonce,
                             is_build_time = EXCLUDED.is_build_time,
                             is_secret = EXCLUDED.is_secret,
                             updated_at = now()
                         RETURNING id, updated_at",
                    )
                    .bind(workspace_id)
                    .bind(app_id)
                    .bind(&key)
                    .bind(&secret.ciphertext)
                    .bind(&secret.nonce)
                    .bind(is_build_time)
                    .bind(is_secret)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;

                    rows.push(EnvVarRow {
                        id: row.get("id"),
                        application_id: app_id,
                        key,
                        ciphertext: secret.ciphertext,
                        nonce: secret.nonce,
                        is_build_time,
                        is_secret,
                        updated_at: row.get("updated_at"),
                    });
                }
                tx.commit().await.map_err(|e| e.to_string())?;
                Ok(rows)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let list = guard.env_vars.entry(app_id).or_default();
                let now = Utc::now();
                let mut rows = Vec::with_capacity(items.len());
                for (key, secret, is_build_time, is_secret) in items {
                    if let Some(existing) = list.iter_mut().find(|v| v.key == key) {
                        existing.ciphertext = secret.ciphertext;
                        existing.nonce = secret.nonce;
                        existing.is_build_time = is_build_time;
                        existing.is_secret = is_secret;
                        existing.updated_at = now;
                        rows.push(existing.clone());
                    } else {
                        let row = EnvVarRow {
                            id: Uuid::new_v4(),
                            application_id: app_id,
                            key,
                            ciphertext: secret.ciphertext,
                            nonce: secret.nonce,
                            is_build_time,
                            is_secret,
                            updated_at: now,
                        };
                        list.push(row.clone());
                        rows.push(row);
                    }
                }
                Ok(rows)
            }
        }
    }

    pub async fn delete_env_var(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        key: &str,
    ) -> Result<bool, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM env_variables WHERE workspace_id = $1 AND application_id = $2 AND key = $3",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(key)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(list) = guard.env_vars.get_mut(&app_id) else {
                    return Ok(false);
                };
                let before = list.len();
                list.retain(|v| v.key != key);
                Ok(list.len() < before)
            }
        }
    }

    pub async fn list_routes(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
    ) -> Result<Vec<RouteRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, application_id, host, path_prefix, target_port, compose_service, auto_https, exposure_mode, listen_port, tailscale_funnel, tailscale_protocol, created_at
                     FROM routes
                     WHERE workspace_id = $1 AND application_id = $2
                     ORDER BY host ASC",
                )
                .bind(workspace_id)
                .bind(app_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows.into_iter().map(row_to_route).collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut routes: Vec<RouteRecord> = guard
                    .routes
                    .values()
                    .filter(|r| r.workspace_id == workspace_id && r.application_id == app_id)
                    .cloned()
                    .collect();
                routes.sort_by(|a, b| a.host.cmp(&b.host));
                Ok(routes)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_route(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        host: &str,
        path_prefix: &str,
        target_port: u16,
        auto_https: bool,
        compose_service: Option<String>,
        exposure_mode: RouteExposureMode,
        listen_port: Option<u16>,
        tailscale_funnel: bool,
        tailscale_protocol: upberth_protocol::TailscaleProtocol,
    ) -> Result<RouteRecord, String> {
        let host_norm = host.trim().to_lowercase();
        let prefix = if path_prefix.trim().is_empty() {
            "/"
        } else {
            path_prefix.trim()
        };

        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "INSERT INTO routes (workspace_id, application_id, host, path_prefix, target_port, auto_https, compose_service, exposure_mode, listen_port, tailscale_funnel, tailscale_protocol)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                     RETURNING id, created_at",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(&host_norm)
                .bind(prefix)
                .bind(i32::from(target_port))
                .bind(auto_https)
                .bind(&compose_service)
                .bind(exposure_mode.as_str())
                .bind(listen_port.map(i32::from))
                .bind(tailscale_funnel)
                .bind(tailscale_protocol.as_str())
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(RouteRecord {
                    id: row.get("id"),
                    workspace_id,
                    application_id: app_id,
                    host: host_norm,
                    path_prefix: prefix.into(),
                    target_port,
                    compose_service,
                    auto_https,
                    exposure_mode,
                    listen_port,
                    tailscale_funnel,
                    tailscale_protocol,
                    reconcile_status: None,
                    reconcile_error: None,
                    created_at: row.get("created_at"),
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if guard
                    .routes
                    .values()
                    .any(|r| r.host == host_norm && r.path_prefix == prefix)
                {
                    return Err("route_already_exists".into());
                }
                let id = Uuid::new_v4();
                let record = RouteRecord {
                    id,
                    workspace_id,
                    application_id: app_id,
                    host: host_norm,
                    path_prefix: prefix.into(),
                    target_port,
                    compose_service,
                    auto_https,
                    exposure_mode,
                    listen_port,
                    tailscale_funnel,
                    tailscale_protocol,
                    reconcile_status: None,
                    reconcile_error: None,
                    created_at: Utc::now(),
                };
                guard.routes.insert(id, record.clone());
                Ok(record)
            }
        }
    }

    pub async fn get_route(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        route_id: Uuid,
    ) -> Result<Option<RouteRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, application_id, host, path_prefix, target_port, compose_service, auto_https, exposure_mode, listen_port, tailscale_funnel, tailscale_protocol, created_at
                     FROM routes
                     WHERE workspace_id = $1 AND application_id = $2 AND id = $3",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(route_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_route))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .routes
                    .get(&route_id)
                    .filter(|r| r.workspace_id == workspace_id && r.application_id == app_id)
                    .cloned())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_route(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        route_id: Uuid,
        host: &str,
        path_prefix: &str,
        target_port: u16,
        auto_https: bool,
        compose_service: Option<String>,
        listen_port: Option<u16>,
        tailscale_funnel: bool,
        tailscale_protocol: upberth_protocol::TailscaleProtocol,
    ) -> Result<Option<RouteRecord>, String> {
        let host_norm = host.trim().to_lowercase();
        let prefix = if path_prefix.trim().is_empty() {
            "/"
        } else {
            path_prefix.trim()
        };

        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "UPDATE routes
                     SET host = $4,
                         path_prefix = $5,
                         target_port = $6,
                         auto_https = $7,
                         compose_service = $8,
                         listen_port = $9,
                         tailscale_funnel = $10,
                         tailscale_protocol = $11
                     WHERE workspace_id = $1 AND application_id = $2 AND id = $3
                     RETURNING id, workspace_id, application_id, host, path_prefix, target_port, compose_service, auto_https, exposure_mode, listen_port, tailscale_funnel, tailscale_protocol, created_at",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(route_id)
                .bind(&host_norm)
                .bind(prefix)
                .bind(i32::from(target_port))
                .bind(auto_https)
                .bind(&compose_service)
                .bind(listen_port.map(i32::from))
                .bind(tailscale_funnel)
                .bind(tailscale_protocol.as_str())
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_route))
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if guard.routes.values().any(|r| {
                    r.id != route_id && r.host == host_norm && r.path_prefix == prefix
                }) {
                    return Err("route_already_exists".into());
                }
                let Some(record) = guard.routes.get_mut(&route_id) else {
                    return Ok(None);
                };
                if record.workspace_id != workspace_id || record.application_id != app_id {
                    return Ok(None);
                }
                record.host = host_norm;
                record.path_prefix = prefix.into();
                record.target_port = target_port;
                record.auto_https = auto_https;
                record.compose_service = compose_service;
                record.listen_port = listen_port;
                record.tailscale_funnel = tailscale_funnel;
                record.tailscale_protocol = tailscale_protocol;
                Ok(Some(record.clone()))
            }
        }
    }

    pub async fn list_node_workspace_ids(&self, node_id: Uuid) -> Result<Vec<Uuid>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT DISTINCT workspace_id FROM applications WHERE node_id = $1",
                )
                .bind(node_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(|r| r.get("workspace_id")).collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut ids: Vec<Uuid> = guard
                    .applications
                    .values()
                    .filter(|a| a.record.node_id == Some(node_id))
                    .map(|a| a.record.workspace_id)
                    .collect();
                ids.sort();
                ids.dedup();
                Ok(ids)
            }
        }
    }

    pub async fn delete_route(
        &self,
        workspace_id: Uuid,
        app_id: Uuid,
        route_id: Uuid,
    ) -> Result<bool, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM routes WHERE workspace_id = $1 AND application_id = $2 AND id = $3",
                )
                .bind(workspace_id)
                .bind(app_id)
                .bind(route_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let matches = guard
                    .routes
                    .get(&route_id)
                    .map(|r| r.workspace_id == workspace_id && r.application_id == app_id)
                    .unwrap_or(false);
                if matches {
                    guard.routes.remove(&route_id);
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_deployment(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        node_id: Option<Uuid>,
        triggered_by: Option<Uuid>,
        commit_sha: Option<String>,
        commit_message: Option<String>,
        config_snapshot: Option<ReleaseConfigSnapshot>,
        env_keys: Vec<String>,
        rollback_from_id: Option<Uuid>,
        preview_pr_number: Option<i32>,
        preview_domain: Option<String>,
    ) -> Result<DeploymentRecord, String> {
        let snapshot_json = config_snapshot
            .as_ref()
            .and_then(|s| serde_json::to_value(s).ok());
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "INSERT INTO deployments
                        (workspace_id, application_id, node_id, status, commit_sha, commit_message,
                         triggered_by, config_snapshot, env_keys, rollback_from_id,
                         preview_pr_number, preview_domain)
                     VALUES ($1, $2, $3, 'queued', $4, $5, $6, $7, $8, $9, $10, $11)
                     RETURNING id, created_at",
                )
                .bind(workspace_id)
                .bind(application_id)
                .bind(node_id)
                .bind(&commit_sha)
                .bind(&commit_message)
                .bind(triggered_by)
                .bind(&snapshot_json)
                .bind(&env_keys)
                .bind(rollback_from_id)
                .bind(preview_pr_number)
                .bind(&preview_domain)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(DeploymentRecord {
                    id: row.get("id"),
                    workspace_id,
                    application_id,
                    node_id,
                    status: DeploymentPhase::Queued,
                    commit_sha,
                    commit_message,
                    image_tag: None,
                    container_name: None,
                    config_snapshot,
                    env_keys,
                    rollback_from_id,
                    preview_pr_number,
                    preview_domain,
                    started_at: None,
                    finished_at: None,
                    created_at: row.get("created_at"),
                })
            }
            Backend::Memory(mem) => {
                let id = Uuid::new_v4();
                let record = DeploymentRecord {
                    id,
                    workspace_id,
                    application_id,
                    node_id,
                    status: DeploymentPhase::Queued,
                    commit_sha,
                    commit_message,
                    image_tag: None,
                    container_name: None,
                    config_snapshot,
                    env_keys,
                    rollback_from_id,
                    preview_pr_number,
                    preview_domain,
                    started_at: None,
                    finished_at: None,
                    created_at: Utc::now(),
                };
                mem.write().await.deployments.insert(id, record.clone());
                Ok(record)
            }
        }
    }

    pub async fn update_deployment_status(
        &self,
        deployment_id: Uuid,
        phase: DeploymentPhase,
        image_tag: Option<&str>,
        container_name: Option<&str>,
    ) -> Result<(), String> {
        let now = Utc::now();
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "UPDATE deployments
                     SET status = $2,
                         image_tag = COALESCE($3, image_tag),
                         container_name = COALESCE($4, container_name),
                         started_at = CASE WHEN started_at IS NULL AND $2 != 'queued' THEN $5 ELSE started_at END,
                         finished_at = CASE WHEN $6 THEN $5 ELSE finished_at END
                     WHERE id = $1",
                )
                .bind(deployment_id)
                .bind(phase.as_str())
                .bind(image_tag)
                .bind(container_name)
                .bind(now)
                .bind(phase.is_terminal())
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;

                if phase == DeploymentPhase::Running {
                    sqlx::query(
                        "UPDATE applications
                         SET active_deployment_id = $1, updated_at = now()
                         WHERE id = (
                             SELECT application_id FROM deployments
                             WHERE id = $1 AND preview_pr_number IS NULL
                         )",
                    )
                    .bind(deployment_id)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                }
                if let Some(cname) = container_name {
                    sqlx::query(
                        "UPDATE preview_deployments
                         SET container_name = $2, updated_at = now()
                         WHERE deployment_id = $1",
                    )
                    .bind(deployment_id)
                    .bind(cname)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                }
                Ok(())
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let mut app_id_to_activate = None;
                if let Some(dep) = guard.deployments.get_mut(&deployment_id) {
                    dep.status = phase;
                    if let Some(tag) = image_tag {
                        dep.image_tag = Some(tag.into());
                    }
                    if let Some(cname) = container_name {
                        dep.container_name = Some(cname.into());
                    }
                    if dep.started_at.is_none() && phase != DeploymentPhase::Queued {
                        dep.started_at = Some(now);
                    }
                    if phase.is_terminal() {
                        dep.finished_at = Some(now);
                    }
                    if phase == DeploymentPhase::Running && dep.preview_pr_number.is_none() {
                        app_id_to_activate = Some(dep.application_id);
                    }
                }
                if let Some(cname) = container_name {
                    for preview in guard.previews.values_mut() {
                        if preview.deployment_id == Some(deployment_id) {
                            preview.container_name = Some(cname.into());
                            preview.updated_at = now;
                        }
                    }
                }
                if let Some(app_id) = app_id_to_activate {
                    if let Some(app) = guard.applications.get_mut(&app_id) {
                        app.record.active_deployment_id = Some(deployment_id);
                    }
                }
                Ok(())
            }
        }
    }

    pub async fn upsert_preview_deployment(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        pr_number: i32,
        branch: &str,
        domain: &str,
        deployment_id: Uuid,
    ) -> Result<PreviewDeploymentRecord, String> {
        let now = Utc::now();
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "INSERT INTO preview_deployments
                        (workspace_id, application_id, pr_number, branch, domain, deployment_id, status)
                     VALUES ($1, $2, $3, $4, $5, $6, 'active')
                     ON CONFLICT (application_id, pr_number) DO UPDATE
                     SET branch = EXCLUDED.branch,
                         domain = EXCLUDED.domain,
                         deployment_id = EXCLUDED.deployment_id,
                         status = 'active',
                         updated_at = now()
                     RETURNING id, container_name, created_at, updated_at",
                )
                .bind(workspace_id)
                .bind(application_id)
                .bind(pr_number)
                .bind(branch)
                .bind(domain)
                .bind(deployment_id)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(PreviewDeploymentRecord {
                    id: row.get("id"),
                    workspace_id,
                    application_id,
                    pr_number,
                    branch: branch.into(),
                    domain: domain.into(),
                    deployment_id: Some(deployment_id),
                    container_name: row.get("container_name"),
                    status: "active".into(),
                    created_at: row.get("created_at"),
                    updated_at: row.get("updated_at"),
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let entry = guard
                    .previews
                    .entry((application_id, pr_number))
                    .and_modify(|p| {
                        p.branch = branch.into();
                        p.domain = domain.into();
                        p.deployment_id = Some(deployment_id);
                        p.status = "active".into();
                        p.updated_at = now;
                    })
                    .or_insert_with(|| PreviewDeploymentRecord {
                        id: Uuid::new_v4(),
                        workspace_id,
                        application_id,
                        pr_number,
                        branch: branch.into(),
                        domain: domain.into(),
                        deployment_id: Some(deployment_id),
                        container_name: None,
                        status: "active".into(),
                        created_at: now,
                        updated_at: now,
                    });
                Ok(entry.clone())
            }
        }
    }

    pub async fn close_preview_deployment(
        &self,
        application_id: Uuid,
        pr_number: i32,
    ) -> Result<Option<PreviewDeploymentRecord>, String> {
        let now = Utc::now();
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "UPDATE preview_deployments
                     SET status = 'closed', updated_at = now()
                     WHERE application_id = $1 AND pr_number = $2
                     RETURNING id, workspace_id, application_id, pr_number, branch, domain,
                               deployment_id, container_name, status, created_at, updated_at",
                )
                .bind(application_id)
                .bind(pr_number)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row.map(|r| PreviewDeploymentRecord {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    application_id: r.get("application_id"),
                    pr_number: r.get("pr_number"),
                    branch: r.get("branch"),
                    domain: r.get("domain"),
                    deployment_id: r.get("deployment_id"),
                    container_name: r.get("container_name"),
                    status: r.get("status"),
                    created_at: r.get("created_at"),
                    updated_at: r.get("updated_at"),
                }))
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if let Some(p) = guard.previews.get_mut(&(application_id, pr_number)) {
                    p.status = "closed".into();
                    p.updated_at = now;
                    return Ok(Some(p.clone()));
                }
                Ok(None)
            }
        }
    }

    pub async fn list_preview_deployments(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Vec<PreviewDeploymentRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, application_id, pr_number, branch, domain,
                            deployment_id, container_name, status, created_at, updated_at
                     FROM preview_deployments
                     WHERE workspace_id = $1 AND application_id = $2
                     ORDER BY updated_at DESC",
                )
                .bind(workspace_id)
                .bind(application_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| PreviewDeploymentRecord {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        application_id: r.get("application_id"),
                        pr_number: r.get("pr_number"),
                        branch: r.get("branch"),
                        domain: r.get("domain"),
                        deployment_id: r.get("deployment_id"),
                        container_name: r.get("container_name"),
                        status: r.get("status"),
                        created_at: r.get("created_at"),
                        updated_at: r.get("updated_at"),
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<PreviewDeploymentRecord> = guard
                    .previews
                    .values()
                    .filter(|p| p.workspace_id == workspace_id && p.application_id == application_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|p| std::cmp::Reverse(p.updated_at));
                Ok(list)
            }
        }
    }

    pub async fn list_deployments(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Vec<DeploymentRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, application_id, node_id, status, commit_sha,
                            commit_message, image_tag, container_name, config_snapshot, env_keys,
                            rollback_from_id, preview_pr_number, preview_domain,
                            started_at, finished_at, created_at
                     FROM deployments
                     WHERE workspace_id = $1 AND application_id = $2
                     ORDER BY created_at DESC
                     LIMIT 50",
                )
                .bind(workspace_id)
                .bind(application_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows.into_iter().map(row_to_deployment).collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<DeploymentRecord> = guard
                    .deployments
                    .values()
                    .filter(|d| d.workspace_id == workspace_id && d.application_id == application_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|b| std::cmp::Reverse(b.created_at));
                list.truncate(50);
                Ok(list)
            }
        }
    }

    pub async fn list_recent_deployments(
        &self,
        workspace_id: Uuid,
        limit: i64,
    ) -> Result<Vec<DeploymentRecord>, String> {
        let clamped = limit.clamp(1, 50);
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, application_id, node_id, status, commit_sha,
                            commit_message, image_tag, container_name, config_snapshot, env_keys,
                            rollback_from_id, preview_pr_number, preview_domain,
                            started_at, finished_at, created_at
                     FROM deployments
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC
                     LIMIT $2",
                )
                .bind(workspace_id)
                .bind(clamped)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows.into_iter().map(row_to_deployment).collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<DeploymentRecord> = guard
                    .deployments
                    .values()
                    .filter(|d| d.workspace_id == workspace_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|b| std::cmp::Reverse(b.created_at));
                list.truncate(clamped as usize);
                Ok(list)
            }
        }
    }

    pub async fn list_deployment_history(
        &self,
        workspace_id: Uuid,
        filter: &DeploymentHistoryFilter,
    ) -> Result<Vec<DeploymentRecord>, String> {
        let limit = filter.limit.clamp(1, 50) + 1;
        match &self.backend {
            Backend::Postgres(pool) => {
                let (before_time, before_id) = filter.before.unzip();
                let rows = sqlx::query(
                    "SELECT d.* FROM deployments d
                     JOIN applications a ON a.id = d.application_id AND a.workspace_id = d.workspace_id
                     JOIN environments e ON e.id = a.environment_id
                     WHERE d.workspace_id = $1
                       AND ($2::uuid IS NULL OR e.project_id = $2)
                       AND ($3::uuid IS NULL OR d.application_id = $3)
                       AND ($4::uuid IS NULL OR a.environment_id = $4)
                       AND ($5::text IS NULL OR d.status = $5)
                       AND ($6::timestamptz IS NULL OR d.created_at >= $6)
                       AND ($7::timestamptz IS NULL OR d.created_at < $7)
                       AND ($8::timestamptz IS NULL OR (d.created_at, d.id) < ($8, $9::uuid))
                     ORDER BY d.created_at DESC, d.id DESC
                     LIMIT $10",
                )
                .bind(workspace_id)
                .bind(filter.project_id)
                .bind(filter.application_id)
                .bind(filter.environment_id)
                .bind(filter.status.as_ref().map(DeploymentPhase::as_str))
                .bind(filter.from)
                .bind(filter.until)
                .bind(before_time)
                .bind(before_id)
                .bind(limit)
                .fetch_all(pool)
                .await
                .map_err(|error| error.to_string())?;
                Ok(rows.into_iter().map(row_to_deployment).collect())
            }
            Backend::Memory(memory) => {
                let store = memory.read().await;
                let mut rows: Vec<_> = store
                    .deployments
                    .values()
                    .filter(|dep| dep.workspace_id == workspace_id)
                    .filter(|dep| {
                        let Some(app) = store.applications.get(&dep.application_id) else {
                            return false;
                        };
                        filter.project_id.is_none_or(|id| id == app.record.project_id)
                            && filter.application_id.is_none_or(|id| id == dep.application_id)
                            && filter.environment_id.is_none_or(|id| id == app.record.environment_id)
                            && filter.status.as_ref().is_none_or(|status| status == &dep.status)
                            && filter.from.is_none_or(|date| dep.created_at >= date)
                            && filter.until.is_none_or(|date| dep.created_at < date)
                            && filter.before.is_none_or(|key| (dep.created_at, dep.id) < key)
                    })
                    .cloned()
                    .collect();
                rows.sort_unstable_by_key(|dep| std::cmp::Reverse((dep.created_at, dep.id)));
                rows.truncate(limit as usize);
                Ok(rows)
            }
        }
    }

    pub async fn get_deployment(
        &self,
        workspace_id: Uuid,
        deployment_id: Uuid,
    ) -> Result<Option<DeploymentRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, application_id, node_id, status, commit_sha,
                            commit_message, image_tag, container_name, config_snapshot, env_keys,
                            rollback_from_id, preview_pr_number, preview_domain,
                            started_at, finished_at, created_at
                     FROM deployments
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(deployment_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_deployment))
            }
            Backend::Memory(mem) => Ok(mem
                .read()
                .await
                .deployments
                .get(&deployment_id)
                .filter(|d| d.workspace_id == workspace_id)
                .cloned()),
        }
    }

    pub async fn append_deployment_log(&self, log: DeploymentLogRecord) -> Result<(), String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO deployment_logs (deployment_id, sequence, stream, line, created_at)
                     VALUES ($1, $2, $3, $4, $5)",
                )
                .bind(log.deployment_id)
                .bind(log.sequence as i64)
                .bind(log.stream.as_str())
                .bind(&log.line)
                .bind(log.timestamp)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            Backend::Memory(mem) => {
                mem.write()
                    .await
                    .deployment_logs
                    .entry(log.deployment_id)
                    .or_default()
                    .push(log);
                Ok(())
            }
        }
    }

    pub async fn list_deployment_logs(
        &self,
        deployment_id: Uuid,
    ) -> Result<Vec<DeploymentLogRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT deployment_id, sequence, stream, line, created_at
                     FROM deployment_logs
                     WHERE deployment_id = $1
                     ORDER BY sequence ASC
                     LIMIT 2000",
                )
                .bind(deployment_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| DeploymentLogRecord {
                        deployment_id: r.get("deployment_id"),
                        sequence: r.get::<i64, _>("sequence").max(0) as u64,
                        stream: LogStream::parse(r.get("stream")),
                        line: r.get("line"),
                        timestamp: r.get("created_at"),
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .deployment_logs
                    .get(&deployment_id)
                    .cloned()
                    .unwrap_or_default())
            }
        }
    }

    pub async fn list_environments(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
    ) -> Result<Vec<EnvironmentRecord>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT e.id, e.project_id, e.name, e.created_at
                     FROM environments e
                     JOIN projects p ON p.id = e.project_id
                     WHERE p.workspace_id = $1 AND e.project_id = $2
                     ORDER BY (e.name = 'production') DESC, e.created_at ASC",
                )
                .bind(workspace_id)
                .bind(project_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows
                    .into_iter()
                    .map(|r| EnvironmentRecord {
                        id: r.get("id"),
                        project_id: r.get("project_id"),
                        name: r.get("name"),
                        created_at: r.get("created_at"),
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                if !guard
                    .projects
                    .iter()
                    .any(|p| p.workspace_id == workspace_id && p.id == project_id)
                {
                    return Ok(Vec::new());
                }
                let mut list: Vec<EnvironmentRecord> = guard
                    .environments
                    .iter()
                    .filter(|e| e.project_id == project_id)
                    .cloned()
                    .collect();
                list.sort_by(|a, b| {
                    let a_prod = a.name == "production";
                    let b_prod = b.name == "production";
                    b_prod.cmp(&a_prod).then_with(|| a.created_at.cmp(&b.created_at))
                });
                Ok(list)
            }
        }
    }

    pub async fn create_environment(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
        name: &str,
    ) -> Result<EnvironmentRecord, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let exists = sqlx::query(
                    "SELECT id FROM projects WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(project_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                if exists.is_none() {
                    return Err("Project not found".into());
                }
                let row = sqlx::query(
                    "INSERT INTO environments (project_id, name) VALUES ($1, $2)
                     RETURNING id, project_id, name, created_at",
                )
                .bind(project_id)
                .bind(name)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(EnvironmentRecord {
                    id: row.get("id"),
                    project_id: row.get("project_id"),
                    name: row.get("name"),
                    created_at: row.get("created_at"),
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if !guard
                    .projects
                    .iter()
                    .any(|p| p.workspace_id == workspace_id && p.id == project_id)
                {
                    return Err("Project not found".into());
                }
                if guard
                    .environments
                    .iter()
                    .any(|e| e.project_id == project_id && e.name == name)
                {
                    return Err(format!("Environment '{name}' already exists"));
                }
                let rec = EnvironmentRecord {
                    id: Uuid::new_v4(),
                    project_id,
                    name: name.to_string(),
                    created_at: Utc::now(),
                };
                guard.environments.push(rec.clone());
                Ok(rec)
            }
        }
    }

    pub async fn delete_environment(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
        env_id: Uuid,
    ) -> Result<DeleteEnvResult, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let count_envs: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM environments e
                     JOIN projects p ON p.id = e.project_id
                     WHERE p.workspace_id = $1 AND e.project_id = $2",
                )
                .bind(workspace_id)
                .bind(project_id)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(
                        SELECT 1 FROM environments e
                        JOIN projects p ON p.id = e.project_id
                        WHERE p.workspace_id = $1 AND e.project_id = $2 AND e.id = $3
                    )",
                )
                .bind(workspace_id)
                .bind(project_id)
                .bind(env_id)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                if !exists {
                    return Ok(DeleteEnvResult::NotFound);
                }
                if count_envs <= 1 {
                    return Ok(DeleteEnvResult::IsLast);
                }
                let app_count: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM applications WHERE workspace_id = $1 AND environment_id = $2",
                )
                .bind(workspace_id)
                .bind(env_id)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                if app_count > 0 {
                    return Ok(DeleteEnvResult::HasApplications(app_count as usize));
                }
                sqlx::query("DELETE FROM environments WHERE id = $1 AND project_id = $2")
                    .bind(env_id)
                    .bind(project_id)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(DeleteEnvResult::Deleted)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if !guard
                    .projects
                    .iter()
                    .any(|p| p.workspace_id == workspace_id && p.id == project_id)
                {
                    return Ok(DeleteEnvResult::NotFound);
                }
                let env_count = guard
                    .environments
                    .iter()
                    .filter(|e| e.project_id == project_id)
                    .count();
                if !guard
                    .environments
                    .iter()
                    .any(|e| e.project_id == project_id && e.id == env_id)
                {
                    return Ok(DeleteEnvResult::NotFound);
                }
                if env_count <= 1 {
                    return Ok(DeleteEnvResult::IsLast);
                }
                let app_count = guard
                    .applications
                    .values()
                    .filter(|a| a.record.workspace_id == workspace_id && a.record.environment_id == env_id)
                    .count();
                if app_count > 0 {
                    return Ok(DeleteEnvResult::HasApplications(app_count));
                }
                guard
                    .environments
                    .retain(|e| !(e.project_id == project_id && e.id == env_id));
                guard
                    .shared_env_vars
                    .retain(|v| v.environment_id != Some(env_id));
                Ok(DeleteEnvResult::Deleted)
            }
        }
    }

    pub async fn list_registries(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<ContainerRegistryPublic>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, name, server, username, created_at, updated_at
                     FROM container_registries
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows
                    .into_iter()
                    .map(|r| ContainerRegistryPublic {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        name: r.get("name"),
                        server: r.get("server"),
                        username: r.get("username"),
                        created_at: r.get("created_at"),
                        updated_at: r.get("updated_at"),
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<ContainerRegistryPublic> = guard
                    .registries
                    .values()
                    .filter(|r| r.public.workspace_id == workspace_id)
                    .map(|r| r.public.clone())
                    .collect();
                list.sort_by_key(|b| std::cmp::Reverse(b.created_at));
                Ok(list)
            }
        }
    }

    pub async fn create_registry(
        &self,
        id: Uuid,
        workspace_id: Uuid,
        name: String,
        server: String,
        username: String,
        secret: EncryptedSecret,
    ) -> Result<ContainerRegistryPublic, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let r = sqlx::query(
                    "INSERT INTO container_registries
                        (id, workspace_id, name, server, username, secret_ciphertext, secret_nonce)
                     VALUES ($1, $2, $3, $4, $5, $6, $7)
                     RETURNING id, workspace_id, name, server, username, created_at, updated_at",
                )
                .bind(id)
                .bind(workspace_id)
                .bind(&name)
                .bind(&server)
                .bind(&username)
                .bind(&secret.ciphertext)
                .bind(&secret.nonce)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(ContainerRegistryPublic {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    name: r.get("name"),
                    server: r.get("server"),
                    username: r.get("username"),
                    created_at: r.get("created_at"),
                    updated_at: r.get("updated_at"),
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                if guard.registries.values().any(|r| {
                    r.public.workspace_id == workspace_id
                        && r.public.server == server
                        && r.public.username == username
                }) {
                    return Err("Registry credentials for this server and username already exist".into());
                }
                let now = Utc::now();
                let public = ContainerRegistryPublic {
                    id,
                    workspace_id,
                    name,
                    server,
                    username,
                    created_at: now,
                    updated_at: now,
                };
                guard.registries.insert(
                    id,
                    ContainerRegistryWithSecret {
                        public: public.clone(),
                        secret,
                    },
                );
                Ok(public)
            }
        }
    }

    pub async fn get_registry_with_secret(
        &self,
        workspace_id: Uuid,
        registry_id: Uuid,
    ) -> Result<Option<ContainerRegistryWithSecret>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, name, server, username, secret_ciphertext, secret_nonce,
                            created_at, updated_at
                     FROM container_registries
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(registry_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(|r| ContainerRegistryWithSecret {
                    public: ContainerRegistryPublic {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        name: r.get("name"),
                        server: r.get("server"),
                        username: r.get("username"),
                        created_at: r.get("created_at"),
                        updated_at: r.get("updated_at"),
                    },
                    secret: EncryptedSecret {
                        ciphertext: r.get("secret_ciphertext"),
                        nonce: r.get("secret_nonce"),
                    },
                }))
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .registries
                    .get(&registry_id)
                    .filter(|r| r.public.workspace_id == workspace_id)
                    .cloned())
            }
        }
    }

    pub async fn delete_registry(
        &self,
        workspace_id: Uuid,
        registry_id: Uuid,
    ) -> Result<bool, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM container_registries WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(registry_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let belongs = guard
                    .registries
                    .get(&registry_id)
                    .map(|r| r.public.workspace_id == workspace_id)
                    .unwrap_or(false);
                if belongs {
                    guard.registries.remove(&registry_id);
                    for app in guard.applications.values_mut() {
                        if app.record.registry_id == Some(registry_id) {
                            app.record.registry_id = None;
                        }
                    }
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub async fn list_shared_env_vars(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
    ) -> Result<Vec<SharedEnvVarRow>, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, project_id, environment_id, key,
                            ciphertext, nonce, is_build_time, is_secret, updated_at
                     FROM project_env_variables
                     WHERE workspace_id = $1 AND project_id = $2
                     ORDER BY environment_id NULLS FIRST, key ASC",
                )
                .bind(workspace_id)
                .bind(project_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows
                    .into_iter()
                    .map(|r| SharedEnvVarRow {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        project_id: r.get("project_id"),
                        environment_id: r.get("environment_id"),
                        key: r.get("key"),
                        ciphertext: r.get("ciphertext"),
                        nonce: r.get("nonce"),
                        is_build_time: r.get("is_build_time"),
                        is_secret: r.get("is_secret"),
                        updated_at: r.get("updated_at"),
                    })
                    .collect())
            }
            Backend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<SharedEnvVarRow> = guard
                    .shared_env_vars
                    .iter()
                    .filter(|v| v.workspace_id == workspace_id && v.project_id == project_id)
                    .cloned()
                    .collect();
                list.sort_by(|a, b| a.environment_id.cmp(&b.environment_id).then_with(|| a.key.cmp(&b.key)));
                Ok(list)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_shared_env_var(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
        environment_id: Option<Uuid>,
        key: String,
        secret: EncryptedSecret,
        is_build_time: bool,
        is_secret: bool,
    ) -> Result<SharedEnvVarRow, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let r = sqlx::query(
                    "INSERT INTO project_env_variables
                        (workspace_id, project_id, environment_id, key, ciphertext, nonce, is_build_time, is_secret)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                     ON CONFLICT (
                        project_id,
                        COALESCE(environment_id, '00000000-0000-0000-0000-000000000000'::uuid),
                        key
                     )
                     DO UPDATE SET
                        ciphertext = EXCLUDED.ciphertext,
                        nonce = EXCLUDED.nonce,
                        is_build_time = EXCLUDED.is_build_time,
                        is_secret = EXCLUDED.is_secret,
                        updated_at = now()
                     RETURNING id, workspace_id, project_id, environment_id, key,
                               ciphertext, nonce, is_build_time, is_secret, updated_at",
                )
                .bind(workspace_id)
                .bind(project_id)
                .bind(environment_id)
                .bind(&key)
                .bind(&secret.ciphertext)
                .bind(&secret.nonce)
                .bind(is_build_time)
                .bind(is_secret)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(SharedEnvVarRow {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    project_id: r.get("project_id"),
                    environment_id: r.get("environment_id"),
                    key: r.get("key"),
                    ciphertext: r.get("ciphertext"),
                    nonce: r.get("nonce"),
                    is_build_time: r.get("is_build_time"),
                    is_secret: r.get("is_secret"),
                    updated_at: r.get("updated_at"),
                })
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let now = Utc::now();
                if let Some(existing) = guard.shared_env_vars.iter_mut().find(|v| {
                    v.workspace_id == workspace_id
                        && v.project_id == project_id
                        && v.environment_id == environment_id
                        && v.key == key
                }) {
                    existing.ciphertext = secret.ciphertext;
                    existing.nonce = secret.nonce;
                    existing.is_build_time = is_build_time;
                    existing.is_secret = is_secret;
                    existing.updated_at = now;
                    return Ok(existing.clone());
                }
                let row = SharedEnvVarRow {
                    id: Uuid::new_v4(),
                    workspace_id,
                    project_id,
                    environment_id,
                    key,
                    ciphertext: secret.ciphertext,
                    nonce: secret.nonce,
                    is_build_time,
                    is_secret,
                    updated_at: now,
                };
                guard.shared_env_vars.push(row.clone());
                Ok(row)
            }
        }
    }

    pub async fn delete_shared_env_var(
        &self,
        workspace_id: Uuid,
        project_id: Uuid,
        env_var_id: Uuid,
    ) -> Result<bool, String> {
        match &self.backend {
            Backend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM project_env_variables
                     WHERE workspace_id = $1 AND project_id = $2 AND id = $3",
                )
                .bind(workspace_id)
                .bind(project_id)
                .bind(env_var_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            Backend::Memory(mem) => {
                let mut guard = mem.write().await;
                let before = guard.shared_env_vars.len();
                guard.shared_env_vars.retain(|v| {
                    !(v.workspace_id == workspace_id
                        && v.project_id == project_id
                        && v.id == env_var_id)
                });
                Ok(guard.shared_env_vars.len() < before)
            }
        }
    }
}

fn row_to_application(r: sqlx::postgres::PgRow) -> ApplicationRecord {
    let strategy_str: String = r.get("build_strategy");
    ApplicationRecord {
        id: r.get("id"),
        workspace_id: r.get("workspace_id"),
        project_id: r.get("project_id"),
        environment_id: r.get("environment_id"),
        node_id: r.get("node_id"),
        slug: r.get("slug"),
        name: r.get("name"),
        build_strategy: BuildStrategy::parse(&strategy_str).unwrap_or(BuildStrategy::Dockerfile),
        git_repository: r.get("git_repository"),
        git_branch: r.get("git_branch"),
        github_connection_id: r.get("github_connection_id"),
        github_repo_full_name: r.get("github_repo_full_name"),
        image: r.get("image"),
        dockerfile_path: r.get("dockerfile_path"),
        compose_path: r.get("compose_path"),
        inline_compose_yaml: r.get("inline_compose_yaml"),
        inline_compose_files_json: r.get("inline_compose_files_json"),
        compose_port_overrides_json: r.get("compose_port_overrides_json"),
        healthcheck_path: r.get("healthcheck_path"),
        container_port: r.get::<i32, _>("container_port").clamp(1, 65535) as u16,
        has_webhook_secret: r.get("has_webhook_secret"),
        pr_previews_enabled: r.get("pr_previews_enabled"),
        preview_base_domain: r.get("preview_base_domain"),
        active_deployment_id: r.get("active_deployment_id"),
        memory_limit_mb: r.get("memory_limit_mb"),
        cpu_limit: r.get("cpu_limit"),
        pids_limit: r.get("pids_limit"),
        base_dir: r.get("base_dir"),
        watch_paths: r.get("watch_paths"),
        registry_id: r.get("registry_id"),
        git_provider: r.get("git_provider"),
        git_deploy_key_id: r.get("git_deploy_key_id"),
        gpu_passthrough: r.get("gpu_passthrough"),
        gpu_device_path: r.get("gpu_device_path"),
        created_at: r.get("created_at"),
    }
}

fn row_to_route(r: sqlx::postgres::PgRow) -> RouteRecord {
    let exposure_mode_str: String = r.get("exposure_mode");
    let ts_proto_str: String = r.get("tailscale_protocol");
    RouteRecord {
        id: r.get("id"),
        workspace_id: r.get("workspace_id"),
        application_id: r.get("application_id"),
        host: r.get("host"),
        path_prefix: r.get("path_prefix"),
        target_port: r.get::<i32, _>("target_port").clamp(1, 65535) as u16,
        auto_https: r.get("auto_https"),
        compose_service: r.get("compose_service"),
        exposure_mode: RouteExposureMode::parse(&exposure_mode_str).unwrap_or_default(),
        listen_port: r
            .get::<Option<i32>, _>("listen_port")
            .map(|p| p.clamp(1, 65535) as u16),
        tailscale_funnel: r.get("tailscale_funnel"),
        tailscale_protocol: upberth_protocol::TailscaleProtocol::parse(&ts_proto_str)
            .unwrap_or_default(),
        reconcile_status: None,
        reconcile_error: None,
        created_at: r.get("created_at"),
    }
}

fn row_to_deployment(r: sqlx::postgres::PgRow) -> DeploymentRecord {
    let status_str: String = r.get("status");
    let config_snapshot = r
        .get::<Option<serde_json::Value>, _>("config_snapshot")
        .and_then(|v| serde_json::from_value(v).ok());
    DeploymentRecord {
        id: r.get("id"),
        workspace_id: r.get("workspace_id"),
        application_id: r.get("application_id"),
        node_id: r.get("node_id"),
        status: DeploymentPhase::parse(&status_str).unwrap_or(DeploymentPhase::Failed),
        commit_sha: r.get("commit_sha"),
        commit_message: r.get("commit_message"),
        image_tag: r.get("image_tag"),
        container_name: r.get("container_name"),
        config_snapshot,
        env_keys: r.get::<Vec<String>, _>("env_keys"),
        rollback_from_id: r.get("rollback_from_id"),
        preview_pr_number: r.get("preview_pr_number"),
        preview_domain: r.get("preview_domain"),
        started_at: r.get("started_at"),
        finished_at: r.get("finished_at"),
        created_at: r.get("created_at"),
    }
}

pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        format!("item-{}", &Uuid::new_v4().to_string()[..8])
    } else {
        trimmed
    }
}
