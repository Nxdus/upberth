use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::{
    models::{AuthenticatedSession, UserSummary, WorkspaceSummary},
    repo::slugify,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceMemberRecord {
    pub workspace_id: Uuid,
    pub user_id: Uuid,
    pub email: String,
    pub display_name: String,
    pub role: String,
    pub joined_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvitationRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub email: String,
    pub role: String,
    pub expires_at: DateTime<Utc>,
    pub accepted_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyPublic {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub key_prefix: String,
    pub role: String,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub actor_user_id: Option<Uuid>,
    pub action: String,
    pub target_type: String,
    pub target_id: String,
    pub metadata: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct TeamStore {
    backend: TeamBackend,
}

#[derive(Clone)]
enum TeamBackend {
    Postgres(PgPool),
    Memory(Arc<RwLock<MemoryTeam>>),
}

#[derive(Default)]
struct MemoryTeam {
    extra_workspaces: HashMap<Uuid, WorkspaceSummary>,
    completed_onboarding: HashSet<Uuid>,
    memberships: Vec<WorkspaceMemberRecord>,
    invitations: HashMap<String, (InvitationRecord, Uuid)>,
    api_keys: HashMap<String, MemoryApiKey>,
    audit_logs: Vec<AuditLogRecord>,
}

#[derive(Clone)]
struct MemoryApiKey {
    public: ApiKeyPublic,
    user: UserSummary,
    workspace: WorkspaceSummary,
}

pub fn role_rank(role: &str) -> u8 {
    match role {
        "owner" => 4,
        "admin" => 3,
        "developer" => 2,
        "viewer" => 1,
        _ => 0,
    }
}

pub fn is_valid_role(role: &str) -> bool {
    matches!(role, "owner" | "admin" | "developer" | "viewer")
}

impl TeamStore {
    pub fn from_pool(pool: Option<PgPool>) -> Self {
        match pool {
            Some(p) => Self {
                backend: TeamBackend::Postgres(p),
            },
            None => Self {
                backend: TeamBackend::Memory(Arc::new(RwLock::new(MemoryTeam::default()))),
            },
        }
    }

    pub async fn onboarding_completed(&self, workspace_id: Uuid) -> Result<bool, String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                sqlx::query_scalar(
                    "SELECT onboarding_completed FROM workspaces WHERE id = $1",
                )
                .bind(workspace_id)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())
            }
            TeamBackend::Memory(mem) => {
                Ok(mem.read().await.completed_onboarding.contains(&workspace_id))
            }
        }
    }

    pub async fn complete_onboarding(&self, workspace_id: Uuid) -> Result<(), String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                sqlx::query(
                    "UPDATE workspaces SET onboarding_completed = TRUE
                     WHERE id = $1 AND onboarding_completed = FALSE",
                )
                .bind(workspace_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
            }
            TeamBackend::Memory(mem) => {
                mem.write().await.completed_onboarding.insert(workspace_id);
            }
        }
        Ok(())
    }

    pub async fn ensure_memory_membership(
        &self,
        workspace: &WorkspaceSummary,
        user: &UserSummary,
    ) {
        if let TeamBackend::Memory(mem) = &self.backend {
            let mut guard = mem.write().await;
            guard
                .extra_workspaces
                .entry(workspace.id)
                .or_insert_with(|| workspace.clone());
            if !guard
                .memberships
                .iter()
                .any(|m| m.workspace_id == workspace.id && m.user_id == user.id)
            {
                guard.memberships.push(WorkspaceMemberRecord {
                    workspace_id: workspace.id,
                    user_id: user.id,
                    email: user.email.clone(),
                    display_name: user.display_name.clone(),
                    role: workspace.role.clone(),
                    joined_at: Utc::now(),
                });
            }
        }
    }

    pub async fn list_user_workspaces(
        &self,
        user_id: Uuid,
        fallback_current: &WorkspaceSummary,
    ) -> Result<Vec<WorkspaceSummary>, String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT w.id, w.slug, w.name, m.role
                     FROM workspaces w
                     JOIN workspace_members m ON m.workspace_id = w.id
                     WHERE m.user_id = $1
                     ORDER BY w.created_at ASC",
                )
                .bind(user_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| WorkspaceSummary {
                        id: r.get("id"),
                        slug: r.get("slug"),
                        name: r.get("name"),
                        role: r.get("role"),
                    })
                    .collect())
            }
            TeamBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<WorkspaceSummary> = guard
                    .memberships
                    .iter()
                    .filter(|m| m.user_id == user_id)
                    .filter_map(|m| {
                        guard.extra_workspaces.get(&m.workspace_id).map(|w| {
                            WorkspaceSummary {
                                id: w.id,
                                slug: w.slug.clone(),
                                name: w.name.clone(),
                                role: m.role.clone(),
                            }
                        })
                    })
                    .collect();
                if !list.iter().any(|w| w.id == fallback_current.id) {
                    list.insert(0, fallback_current.clone());
                }
                Ok(list)
            }
        }
    }

    pub async fn create_workspace(
        &self,
        user: &UserSummary,
        name: &str,
    ) -> Result<WorkspaceSummary, String> {
        let id = Uuid::new_v4();
        let slug = format!("{}-{}", slugify(name), &id.to_string()[..6]);
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
                sqlx::query("INSERT INTO workspaces (id, slug, name) VALUES ($1, $2, $3)")
                    .bind(id)
                    .bind(&slug)
                    .bind(name)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?;
                sqlx::query(
                    "INSERT INTO workspace_members (workspace_id, user_id, role)
                     VALUES ($1, $2, 'owner')",
                )
                .bind(id)
                .bind(user.id)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
                tx.commit().await.map_err(|e| e.to_string())?;
                Ok(WorkspaceSummary {
                    id,
                    slug,
                    name: name.into(),
                    role: "owner".into(),
                })
            }
            TeamBackend::Memory(mem) => {
                let ws = WorkspaceSummary {
                    id,
                    slug,
                    name: name.into(),
                    role: "owner".into(),
                };
                let mut guard = mem.write().await;
                guard.extra_workspaces.insert(id, ws.clone());
                guard.memberships.push(WorkspaceMemberRecord {
                    workspace_id: id,
                    user_id: user.id,
                    email: user.email.clone(),
                    display_name: user.display_name.clone(),
                    role: "owner".into(),
                    joined_at: Utc::now(),
                });
                Ok(ws)
            }
        }
    }

    pub async fn get_membership(
        &self,
        workspace_id: Uuid,
        user_id: Uuid,
    ) -> Result<Option<WorkspaceSummary>, String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT w.id, w.slug, w.name, m.role
                     FROM workspaces w
                     JOIN workspace_members m ON m.workspace_id = w.id
                     WHERE w.id = $1 AND m.user_id = $2",
                )
                .bind(workspace_id)
                .bind(user_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row.map(|r| WorkspaceSummary {
                    id: r.get("id"),
                    slug: r.get("slug"),
                    name: r.get("name"),
                    role: r.get("role"),
                }))
            }
            TeamBackend::Memory(mem) => {
                let guard = mem.read().await;
                let Some(m) = guard
                    .memberships
                    .iter()
                    .find(|m| m.workspace_id == workspace_id && m.user_id == user_id)
                else {
                    return Ok(None);
                };
                Ok(guard.extra_workspaces.get(&workspace_id).map(|w| {
                    WorkspaceSummary {
                        id: w.id,
                        slug: w.slug.clone(),
                        name: w.name.clone(),
                        role: m.role.clone(),
                    }
                }))
            }
        }
    }

    pub async fn list_members(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<WorkspaceMemberRecord>, String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT m.workspace_id, u.id AS user_id, u.email, u.display_name, m.role, m.created_at
                     FROM workspace_members m
                     JOIN users u ON u.id = m.user_id
                     WHERE m.workspace_id = $1
                     ORDER BY m.created_at ASC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| WorkspaceMemberRecord {
                        workspace_id: r.get("workspace_id"),
                        user_id: r.get("user_id"),
                        email: r.get("email"),
                        display_name: r.get("display_name"),
                        role: r.get("role"),
                        joined_at: r.get("created_at"),
                    })
                    .collect())
            }
            TeamBackend::Memory(mem) => Ok(mem
                .read()
                .await
                .memberships
                .iter()
                .filter(|m| m.workspace_id == workspace_id)
                .cloned()
                .collect()),
        }
    }

    pub async fn update_member_role(
        &self,
        workspace_id: Uuid,
        target_user_id: Uuid,
        new_role: &str,
    ) -> Result<bool, String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let res = sqlx::query(
                    "UPDATE workspace_members SET role = $3
                     WHERE workspace_id = $1 AND user_id = $2",
                )
                .bind(workspace_id)
                .bind(target_user_id)
                .bind(new_role)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            TeamBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                if let Some(m) = guard
                    .memberships
                    .iter_mut()
                    .find(|m| m.workspace_id == workspace_id && m.user_id == target_user_id)
                {
                    m.role = new_role.into();
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub async fn remove_member(
        &self,
        workspace_id: Uuid,
        target_user_id: Uuid,
    ) -> Result<bool, String> {
        let members = self.list_members(workspace_id).await?;
        let owner_count = members.iter().filter(|m| m.role == "owner").count();
        let target_is_owner = members
            .iter()
            .any(|m| m.user_id == target_user_id && m.role == "owner");
        if target_is_owner && owner_count <= 1 {
            return Err("cannot_remove_last_owner".into());
        }

        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM workspace_members WHERE workspace_id = $1 AND user_id = $2",
                )
                .bind(workspace_id)
                .bind(target_user_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            TeamBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let before = guard.memberships.len();
                guard
                    .memberships
                    .retain(|m| !(m.workspace_id == workspace_id && m.user_id == target_user_id));
                Ok(guard.memberships.len() < before)
            }
        }
    }

    pub async fn create_invitation(
        &self,
        workspace_id: Uuid,
        invited_by: Uuid,
        email: &str,
        role: &str,
        token_hash: &str,
    ) -> Result<InvitationRecord, String> {
        let id = Uuid::new_v4();
        let now = Utc::now();
        let expires_at = now + Duration::days(7);
        let email_norm = email.trim().to_lowercase();

        match &self.backend {
            TeamBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO workspace_invitations
                        (id, workspace_id, email, role, token_hash, invited_by, expires_at)
                     VALUES ($1,$2,$3,$4,$5,$6,$7)",
                )
                .bind(id)
                .bind(workspace_id)
                .bind(&email_norm)
                .bind(role)
                .bind(token_hash)
                .bind(invited_by)
                .bind(expires_at)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
            }
            TeamBackend::Memory(mem) => {
                let rec = InvitationRecord {
                    id,
                    workspace_id,
                    email: email_norm.clone(),
                    role: role.into(),
                    expires_at,
                    accepted_at: None,
                    created_at: now,
                };
                mem.write()
                    .await
                    .invitations
                    .insert(token_hash.into(), (rec, invited_by));
            }
        }

        Ok(InvitationRecord {
            id,
            workspace_id,
            email: email_norm,
            role: role.into(),
            expires_at,
            accepted_at: None,
            created_at: now,
        })
    }

    pub async fn list_invitations(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<InvitationRecord>, String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, email, role, expires_at, accepted_at, created_at
                     FROM workspace_invitations
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| InvitationRecord {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        email: r.get("email"),
                        role: r.get("role"),
                        expires_at: r.get("expires_at"),
                        accepted_at: r.get("accepted_at"),
                        created_at: r.get("created_at"),
                    })
                    .collect())
            }
            TeamBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<InvitationRecord> = guard
                    .invitations
                    .values()
                    .filter(|(inv, _)| inv.workspace_id == workspace_id)
                    .map(|(inv, _)| inv.clone())
                    .collect();
                list.sort_by_key(|i| std::cmp::Reverse(i.created_at));
                Ok(list)
            }
        }
    }

    pub async fn accept_invitation(
        &self,
        token_hash: &str,
        display_name: &str,
        password_hash: &str,
    ) -> Result<AuthenticatedSession, String> {
        let now = Utc::now();
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
                let row = sqlx::query(
                    "SELECT i.id, i.workspace_id, i.email, i.role, i.expires_at, i.accepted_at,
                            w.slug AS ws_slug, w.name AS ws_name
                     FROM workspace_invitations i
                     JOIN workspaces w ON w.id = i.workspace_id
                     WHERE i.token_hash = $1
                     FOR UPDATE",
                )
                .bind(token_hash)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

                let Some(row) = row else {
                    return Err("invalid_invitation".into());
                };
                if row.get::<Option<DateTime<Utc>>, _>("accepted_at").is_some() {
                    return Err("invitation_already_accepted".into());
                }
                if row.get::<DateTime<Utc>, _>("expires_at") <= now {
                    return Err("invitation_expired".into());
                }

                let inv_id: Uuid = row.get("id");
                let ws_id: Uuid = row.get("workspace_id");
                let email: String = row.get("email");
                let role: String = row.get("role");
                let ws_slug: String = row.get("ws_slug");
                let ws_name: String = row.get("ws_name");

                let user_row = sqlx::query(
                    "INSERT INTO users (email, display_name, password_hash, is_instance_admin)
                     VALUES ($1, $2, $3, FALSE)
                     ON CONFLICT (email) DO UPDATE SET updated_at = now()
                     RETURNING id, display_name, is_instance_admin",
                )
                .bind(&email)
                .bind(display_name)
                .bind(password_hash)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

                let user_id: Uuid = user_row.get("id");
                let actual_name: String = user_row.get("display_name");
                let is_admin: bool = user_row.get("is_instance_admin");

                sqlx::query(
                    "INSERT INTO workspace_members (workspace_id, user_id, role)
                     VALUES ($1, $2, $3)
                     ON CONFLICT (workspace_id, user_id) DO UPDATE SET role = EXCLUDED.role",
                )
                .bind(ws_id)
                .bind(user_id)
                .bind(&role)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

                sqlx::query(
                    "UPDATE workspace_invitations SET accepted_at = now() WHERE id = $1",
                )
                .bind(inv_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

                tx.commit().await.map_err(|e| e.to_string())?;

                Ok(AuthenticatedSession {
                    user: UserSummary {
                        id: user_id,
                        email,
                        display_name: actual_name,
                        is_instance_admin: is_admin,
                    },
                    workspace: WorkspaceSummary {
                        id: ws_id,
                        slug: ws_slug,
                        name: ws_name,
                        role,
                    },
                })
            }
            TeamBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some((inv, _)) = guard.invitations.get_mut(token_hash) else {
                    return Err("invalid_invitation".into());
                };
                if inv.accepted_at.is_some() {
                    return Err("invitation_already_accepted".into());
                }
                if inv.expires_at <= now {
                    return Err("invitation_expired".into());
                }
                inv.accepted_at = Some(now);
                let ws_id = inv.workspace_id;
                let email = inv.email.clone();
                let role = inv.role.clone();

                let user_id = Uuid::new_v4();
                let ws = guard
                    .extra_workspaces
                    .get(&ws_id)
                    .cloned()
                    .unwrap_or(WorkspaceSummary {
                        id: ws_id,
                        slug: "workspace".into(),
                        name: "Workspace".into(),
                        role: role.clone(),
                    });
                guard.memberships.push(WorkspaceMemberRecord {
                    workspace_id: ws_id,
                    user_id,
                    email: email.clone(),
                    display_name: display_name.into(),
                    role: role.clone(),
                    joined_at: now,
                });

                Ok(AuthenticatedSession {
                    user: UserSummary {
                        id: user_id,
                        email,
                        display_name: display_name.into(),
                        is_instance_admin: false,
                    },
                    workspace: WorkspaceSummary {
                        id: ws.id,
                        slug: ws.slug,
                        name: ws.name,
                        role,
                    },
                })
            }
        }
    }

    pub async fn create_api_key(
        &self,
        sess: &AuthenticatedSession,
        name: &str,
        key_prefix: &str,
        key_hash: &str,
        role: &str,
    ) -> Result<ApiKeyPublic, String> {
        let id = Uuid::new_v4();
        let now = Utc::now();
        let public = ApiKeyPublic {
            id,
            workspace_id: sess.workspace.id,
            user_id: sess.user.id,
            name: name.into(),
            key_prefix: key_prefix.into(),
            role: role.into(),
            last_used_at: None,
            revoked_at: None,
            created_at: now,
        };

        match &self.backend {
            TeamBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO api_keys (id, workspace_id, user_id, name, key_prefix, key_hash, role)
                     VALUES ($1,$2,$3,$4,$5,$6,$7)",
                )
                .bind(id)
                .bind(sess.workspace.id)
                .bind(sess.user.id)
                .bind(name)
                .bind(key_prefix)
                .bind(key_hash)
                .bind(role)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
            }
            TeamBackend::Memory(mem) => {
                let mut ws = sess.workspace.clone();
                ws.role = role.into();
                mem.write().await.api_keys.insert(
                    key_hash.into(),
                    MemoryApiKey {
                        public: public.clone(),
                        user: sess.user.clone(),
                        workspace: ws,
                    },
                );
            }
        }
        Ok(public)
    }

    pub async fn authenticate_api_key(
        &self,
        key_hash: &str,
    ) -> Result<Option<AuthenticatedSession>, String> {
        let now = Utc::now();
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT k.id, k.role, u.id AS user_id, u.email, u.display_name, u.is_instance_admin,
                            w.id AS ws_id, w.slug AS ws_slug, w.name AS ws_name
                     FROM api_keys k
                     JOIN users u ON u.id = k.user_id
                     JOIN workspaces w ON w.id = k.workspace_id
                     WHERE k.key_hash = $1
                       AND k.revoked_at IS NULL
                       AND (k.expires_at IS NULL OR k.expires_at > $2)",
                )
                .bind(key_hash)
                .bind(now)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                let Some(r) = row else {
                    return Ok(None);
                };
                let key_id: Uuid = r.get("id");
                let _ = sqlx::query("UPDATE api_keys SET last_used_at = $2 WHERE id = $1")
                    .bind(key_id)
                    .bind(now)
                    .execute(pool)
                    .await;

                Ok(Some(AuthenticatedSession {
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
            TeamBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(entry) = guard.api_keys.get_mut(key_hash) else {
                    return Ok(None);
                };
                if entry.public.revoked_at.is_some() {
                    return Ok(None);
                }
                entry.public.last_used_at = Some(now);
                Ok(Some(AuthenticatedSession {
                    user: entry.user.clone(),
                    workspace: entry.workspace.clone(),
                }))
            }
        }
    }

    pub async fn list_api_keys(&self, workspace_id: Uuid) -> Result<Vec<ApiKeyPublic>, String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, user_id, name, key_prefix, role, last_used_at, revoked_at, created_at
                     FROM api_keys
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| ApiKeyPublic {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        user_id: r.get("user_id"),
                        name: r.get("name"),
                        key_prefix: r.get("key_prefix"),
                        role: r.get("role"),
                        last_used_at: r.get("last_used_at"),
                        revoked_at: r.get("revoked_at"),
                        created_at: r.get("created_at"),
                    })
                    .collect())
            }
            TeamBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<ApiKeyPublic> = guard
                    .api_keys
                    .values()
                    .filter(|k| k.public.workspace_id == workspace_id)
                    .map(|k| k.public.clone())
                    .collect();
                list.sort_by_key(|k| std::cmp::Reverse(k.created_at));
                Ok(list)
            }
        }
    }

    pub async fn revoke_api_key(&self, workspace_id: Uuid, key_id: Uuid) -> Result<bool, String> {
        let now = Utc::now();
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let res = sqlx::query(
                    "UPDATE api_keys SET revoked_at = $3
                     WHERE workspace_id = $1 AND id = $2 AND revoked_at IS NULL",
                )
                .bind(workspace_id)
                .bind(key_id)
                .bind(now)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            TeamBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                for entry in guard.api_keys.values_mut() {
                    if entry.public.workspace_id == workspace_id && entry.public.id == key_id {
                        entry.public.revoked_at = Some(now);
                        return Ok(true);
                    }
                }
                Ok(false)
            }
        }
    }

    pub async fn write_audit_log(&self, entry: AuditLogRecord) -> Result<(), String> {
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO audit_logs
                        (id, workspace_id, actor_user_id, action, target_type, target_id, metadata, created_at)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
                )
                .bind(entry.id)
                .bind(entry.workspace_id)
                .bind(entry.actor_user_id)
                .bind(&entry.action)
                .bind(&entry.target_type)
                .bind(&entry.target_id)
                .bind(&entry.metadata)
                .bind(entry.created_at)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            TeamBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                guard.audit_logs.push(entry);
                if guard.audit_logs.len() > 500 {
                    let drain = guard.audit_logs.len() - 500;
                    guard.audit_logs.drain(0..drain);
                }
                Ok(())
            }
        }
    }

    pub async fn list_audit_logs(
        &self,
        workspace_id: Uuid,
        action_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<AuditLogRecord>, String> {
        let limit = limit.clamp(1, 500);
        match &self.backend {
            TeamBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, actor_user_id, action, target_type, target_id, metadata, created_at
                     FROM audit_logs
                     WHERE workspace_id = $1
                       AND ($2::TEXT IS NULL OR action = $2)
                     ORDER BY created_at DESC
                     LIMIT $3",
                )
                .bind(workspace_id)
                .bind(action_filter)
                .bind(limit as i64)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| AuditLogRecord {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        actor_user_id: r.get("actor_user_id"),
                        action: r.get("action"),
                        target_type: r.get("target_type"),
                        target_id: r.get("target_id"),
                        metadata: r.get("metadata"),
                        created_at: r.get("created_at"),
                    })
                    .collect())
            }
            TeamBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<AuditLogRecord> = guard
                    .audit_logs
                    .iter()
                    .filter(|l| {
                        l.workspace_id == workspace_id
                            && action_filter.map(|f| l.action == f).unwrap_or(true)
                    })
                    .cloned()
                    .collect();
                list.sort_by_key(|l| std::cmp::Reverse(l.created_at));
                list.truncate(limit);
                Ok(list)
            }
        }
    }
}
