use std::{collections::HashMap, sync::Arc};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use upberth_protocol::{HostMetrics, ManagedServiceKind, TemperatureSensor};
use uuid::Uuid;

use crate::models::{ApplicationServiceLinkRecord, EncryptedSecret};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedServiceRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub project_id: Option<Uuid>,
    pub node_id: Option<Uuid>,
    pub kind: ManagedServiceKind,
    pub slug: String,
    pub name: String,
    pub image: String,
    pub container_name: String,
    pub host_port: u16,
    pub status: String,
    pub username: String,
    pub database_name: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ManagedServiceWithSecrets {
    pub record: ManagedServiceRecord,
    pub credentials: EncryptedSecret,
    pub connection_uri: EncryptedSecret,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ServiceDomain {
    pub service_id: Uuid,
    pub host: String,
    pub bucket: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupPolicyRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub service_id: Uuid,
    pub name: String,
    pub schedule_cron: String,
    pub retention_count: i32,
    pub s3_endpoint: Option<String>,
    pub s3_bucket: String,
    pub s3_prefix: String,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct BackupPolicyWithSecrets {
    pub record: BackupPolicyRecord,
    pub s3_creds: Option<EncryptedSecret>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRunRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub policy_id: Uuid,
    pub service_id: Uuid,
    pub status: String,
    pub object_key: String,
    pub local_path: Option<String>,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub error_message: Option<String>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricSampleRecord {
    pub node_id: Uuid,
    pub cpu_usage_percent: f32,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_total_bytes: u64,
    pub network_rx_bytes_per_sec: u64,
    pub network_tx_bytes_per_sec: u64,
    pub load_avg_1m: f32,
    pub load_avg_5m: f32,
    pub load_avg_15m: f32,
    pub uptime_secs: u64,
    pub running_containers: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_temperature_celsius: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub temperatures: Vec<TemperatureSensor>,
    pub recorded_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertRuleRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub metric: String,
    pub threshold: f32,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AlertEventRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub rule_id: Option<Uuid>,
    pub node_id: Uuid,
    pub node_name: String,
    pub metric: String,
    pub value: f32,
    pub threshold: f32,
    pub message: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AlertDetail {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub event: AlertEventRecord,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub resolved_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerCleanupPolicyRecord {
    pub node_id: Uuid,
    pub workspace_id: Uuid,
    pub enabled: bool,
    pub schedule_cron: String,
    pub threshold_percent: i32,
    pub include_build_cache: bool,
    pub prune_volumes: bool,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_run_status: Option<String>,
    pub last_run_output: Option<String>,
    pub updated_at: DateTime<Utc>,
}

impl DockerCleanupPolicyRecord {
    pub fn default_for(workspace_id: Uuid, node_id: Uuid) -> Self {
        Self {
            node_id,
            workspace_id,
            enabled: false,
            schedule_cron: "0 3 * * *".into(),
            threshold_percent: 80,
            include_build_cache: true,
            prune_volumes: false,
            last_run_at: None,
            last_run_status: None,
            last_run_output: None,
            updated_at: Utc::now(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationChannelPublic {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub kind: String,
    pub enabled: bool,
    pub has_signing_secret: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct NotificationChannelRow {
    pub public: NotificationChannelPublic,
    pub target_url: EncryptedSecret,
    pub signing_secret: Option<EncryptedSecret>,
}

#[derive(Clone)]
pub struct OpsStore {
    backend: OpsBackend,
}

#[derive(Clone)]
enum OpsBackend {
    Postgres(PgPool),
    Memory(Arc<RwLock<MemoryOps>>),
}

#[derive(Clone)]
struct MemoryServiceLink {
    id: Uuid,
    workspace_id: Uuid,
    application_id: Uuid,
    service_id: Uuid,
    env_var_key: String,
    created_at: DateTime<Utc>,
}

#[derive(Default)]
struct MemoryOps {
    services: HashMap<Uuid, ManagedServiceWithSecrets>,
    service_domains: HashMap<Uuid, ServiceDomain>,
    service_links: Vec<MemoryServiceLink>,
    policies: HashMap<Uuid, BackupPolicyRecord>,
    policy_creds: HashMap<Uuid, EncryptedSecret>,
    runs: HashMap<Uuid, BackupRunRecord>,
    metrics: HashMap<Uuid, Vec<MetricSampleRecord>>,
    alert_rules: HashMap<Uuid, AlertRuleRecord>,
    alert_events: Vec<AlertEventRecord>,
    alert_incidents: Vec<AlertDetail>,
    channels: HashMap<Uuid, NotificationChannelRow>,
    cleanup_policies: HashMap<Uuid, DockerCleanupPolicyRecord>,
}

pub struct ServiceConfigUpdate<'a> {
    pub name: &'a str,
    pub image: &'a str,
    pub host_port: u16,
    pub database_name: &'a str,
    pub node_id: Option<Uuid>,
    pub connection_uri: &'a EncryptedSecret,
}

impl OpsStore {
    pub fn from_pool(pool: Option<PgPool>) -> Self {
        match pool {
            Some(p) => Self {
                backend: OpsBackend::Postgres(p),
            },
            None => Self {
                backend: OpsBackend::Memory(Arc::new(RwLock::new(MemoryOps::default()))),
            },
        }
    }

    pub async fn create_service(
        &self,
        record: ManagedServiceRecord,
        credentials: EncryptedSecret,
        connection_uri: EncryptedSecret,
    ) -> Result<ManagedServiceRecord, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO managed_services (
                        id, workspace_id, project_id, node_id, kind, slug, name, image,
                        container_name, host_port, status, username, database_name,
                        credentials_ciphertext, credentials_nonce,
                        connection_uri_ciphertext, connection_uri_nonce
                     ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)",
                )
                .bind(record.id)
                .bind(record.workspace_id)
                .bind(record.project_id)
                .bind(record.node_id)
                .bind(record.kind.as_str())
                .bind(&record.slug)
                .bind(&record.name)
                .bind(&record.image)
                .bind(&record.container_name)
                .bind(i32::from(record.host_port))
                .bind(&record.status)
                .bind(&record.username)
                .bind(&record.database_name)
                .bind(&credentials.ciphertext)
                .bind(&credentials.nonce)
                .bind(&connection_uri.ciphertext)
                .bind(&connection_uri.nonce)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(record)
            }
            OpsBackend::Memory(mem) => {
                mem.write().await.services.insert(
                    record.id,
                    ManagedServiceWithSecrets {
                        record: record.clone(),
                        credentials,
                        connection_uri,
                    },
                );
                Ok(record)
            }
        }
    }

    pub async fn update_service_status(&self, service_id: Uuid, status: &str) -> Result<(), String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query(
                    "UPDATE managed_services SET status = $2, updated_at = now() WHERE id = $1",
                )
                .bind(service_id)
                .bind(status)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            OpsBackend::Memory(mem) => {
                if let Some(svc) = mem.write().await.services.get_mut(&service_id) {
                    svc.record.status = status.into();
                }
                Ok(())
            }
        }
    }

    /// Updates managed services assigned to `node_id` whose container state changed.
    /// Returns `(workspace_id, service_id)` pairs for services whose status actually changed.
    pub async fn reconcile_node_service_statuses(
        &self,
        node_id: Uuid,
        container_statuses: &[(String, &'static str)],
    ) -> Result<Vec<(Uuid, Uuid)>, String> {
        if container_statuses.is_empty() {
            return Ok(Vec::new());
        }
        let status_map: std::collections::HashMap<&str, &str> = container_statuses
            .iter()
            .map(|(name, status)| (name.as_str(), *status))
            .collect();
        let mut changed = Vec::new();

        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, container_name, status
                     FROM managed_services
                     WHERE node_id = $1",
                )
                .bind(node_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                for row in rows {
                    let service_id: Uuid = row.get("id");
                    let workspace_id: Uuid = row.get("workspace_id");
                    let container_name: String = row.get("container_name");
                    let current: String = row.get("status");
                    let Some(&next) = status_map.get(container_name.as_str()) else {
                        continue;
                    };
                    if current == "provisioning" && next != "running" {
                        continue;
                    }
                    if current != next {
                        sqlx::query(
                            "UPDATE managed_services SET status = $2, updated_at = now() WHERE id = $1",
                        )
                        .bind(service_id)
                        .bind(next)
                        .execute(pool)
                        .await
                        .map_err(|e| e.to_string())?;
                        changed.push((workspace_id, service_id));
                    }
                }
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                for svc in guard.services.values_mut() {
                    if svc.record.node_id != Some(node_id) {
                        continue;
                    }
                    let Some(&next) = status_map.get(svc.record.container_name.as_str()) else {
                        continue;
                    };
                    if svc.record.status == "provisioning" && next != "running" {
                        continue;
                    }
                    if svc.record.status != next {
                        svc.record.status = next.into();
                        changed.push((svc.record.workspace_id, svc.record.id));
                    }
                }
            }
        }

        Ok(changed)
    }

    pub async fn list_services(&self, workspace_id: Uuid) -> Result<Vec<ManagedServiceRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, project_id, node_id, kind, slug, name, image,
                            container_name, host_port, status, username, database_name, created_at
                     FROM managed_services
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(row_to_service).collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<ManagedServiceRecord> = guard
                    .services
                    .values()
                    .filter(|s| s.record.workspace_id == workspace_id)
                    .map(|s| s.record.clone())
                    .collect();
                list.sort_by_key(|s| std::cmp::Reverse(s.created_at));
                Ok(list)
            }
        }
    }

    pub async fn get_service_with_secrets(
        &self,
        workspace_id: Uuid,
        service_id: Uuid,
    ) -> Result<Option<ManagedServiceWithSecrets>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, project_id, node_id, kind, slug, name, image,
                            container_name, host_port, status, username, database_name, created_at,
                            credentials_ciphertext, credentials_nonce,
                            connection_uri_ciphertext, connection_uri_nonce
                     FROM managed_services
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(service_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row.map(|r| {
                    let credentials = EncryptedSecret {
                        ciphertext: r.get("credentials_ciphertext"),
                        nonce: r.get("credentials_nonce"),
                    };
                    let connection_uri = EncryptedSecret {
                        ciphertext: r.get("connection_uri_ciphertext"),
                        nonce: r.get("connection_uri_nonce"),
                    };
                    ManagedServiceWithSecrets {
                        record: row_to_service(r),
                        credentials,
                        connection_uri,
                    }
                }))
            }
            OpsBackend::Memory(mem) => Ok(mem
                .read()
                .await
                .services
                .get(&service_id)
                .filter(|s| s.record.workspace_id == workspace_id)
                .cloned()),
        }
    }

    pub async fn update_service(
        &self,
        workspace_id: Uuid,
        service_id: Uuid,
        update: ServiceConfigUpdate<'_>,
    ) -> Result<Option<ManagedServiceRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "UPDATE managed_services
                     SET name = $3,
                         image = $4,
                         host_port = $5,
                         database_name = $6,
                         node_id = $7,
                         connection_uri_ciphertext = $8,
                         connection_uri_nonce = $9,
                         updated_at = now()
                     WHERE workspace_id = $1 AND id = $2
                     RETURNING id, workspace_id, project_id, node_id, kind, slug, name, image,
                               container_name, host_port, status, username, database_name, created_at",
                )
                .bind(workspace_id)
                .bind(service_id)
                .bind(update.name)
                .bind(update.image)
                .bind(update.host_port as i32)
                .bind(update.database_name)
                .bind(update.node_id)
                .bind(&update.connection_uri.ciphertext)
                .bind(&update.connection_uri.nonce)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_service))
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(entry) = guard
                    .services
                    .get_mut(&service_id)
                    .filter(|s| s.record.workspace_id == workspace_id)
                else {
                    return Ok(None);
                };
                entry.record.name = update.name.into();
                entry.record.image = update.image.into();
                entry.record.host_port = update.host_port;
                entry.record.database_name = update.database_name.into();
                entry.record.node_id = update.node_id;
                entry.connection_uri = update.connection_uri.clone();
                Ok(Some(entry.record.clone()))
            }
        }
    }

    pub async fn list_service_domains(&self, workspace_id: Uuid) -> Result<Vec<ServiceDomain>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => sqlx::query_as(
                "SELECT service_id, host, bucket FROM service_domains WHERE workspace_id = $1",
            )
            .bind(workspace_id)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string()),
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard.service_domains.values().filter(|domain| {
                    guard.services.get(&domain.service_id).is_some_and(|service| {
                        service.record.workspace_id == workspace_id
                    })
                }).cloned().collect())
            }
        }
    }

    pub async fn save_service_domain(
        &self, workspace_id: Uuid, domain: ServiceDomain,
    ) -> Result<bool, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let result = sqlx::query(
                    "INSERT INTO service_domains (service_id, workspace_id, host, bucket)
                     SELECT id, workspace_id, $3, $4 FROM managed_services
                     WHERE workspace_id = $1 AND id = $2
                     ON CONFLICT (service_id) DO UPDATE SET host = EXCLUDED.host, bucket = EXCLUDED.bucket",
                )
                .bind(workspace_id)
                .bind(domain.service_id)
                .bind(domain.host)
                .bind(domain.bucket)
                .execute(pool)
                .await;
                match result {
                    Ok(result) => Ok(result.rows_affected() > 0),
                    Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Ok(false),
                    Err(error) => Err(error.to_string()),
                }
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let owned = guard.services.get(&domain.service_id)
                    .is_some_and(|service| service.record.workspace_id == workspace_id);
                if !owned || guard.service_domains.values().any(|other| {
                    other.host == domain.host && other.service_id != domain.service_id
                }) {
                    return Ok(false);
                }
                guard.service_domains.insert(domain.service_id, domain);
                Ok(true)
            }
        }
    }

    pub async fn delete_service_domain(&self, workspace_id: Uuid, service_id: Uuid) -> Result<(), String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query("DELETE FROM service_domains WHERE workspace_id = $1 AND service_id = $2")
                    .bind(workspace_id).bind(service_id).execute(pool).await.map_err(|e| e.to_string())?;
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                if guard.services.get(&service_id).is_some_and(|service| {
                    service.record.workspace_id == workspace_id
                }) {
                    guard.service_domains.remove(&service_id);
                }
            }
        }
        Ok(())
    }

    pub async fn delete_service(&self, workspace_id: Uuid, service_id: Uuid) -> Result<bool, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM managed_services WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(service_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let belongs = guard
                    .services
                    .get(&service_id)
                    .map(|s| s.record.workspace_id == workspace_id)
                    .unwrap_or(false);
                if belongs {
                    guard.services.remove(&service_id);
                    guard.service_domains.remove(&service_id);
                    guard.service_links.retain(|l| l.service_id != service_id);
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub async fn create_backup_policy(
        &self,
        policy: BackupPolicyRecord,
        s3_creds: Option<EncryptedSecret>,
    ) -> Result<BackupPolicyRecord, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO backup_policies (
                        id, workspace_id, service_id, name, schedule_cron, retention_count,
                        s3_endpoint, s3_bucket, s3_prefix, s3_credentials_ciphertext,
                        s3_credentials_nonce, enabled
                     ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
                )
                .bind(policy.id)
                .bind(policy.workspace_id)
                .bind(policy.service_id)
                .bind(&policy.name)
                .bind(&policy.schedule_cron)
                .bind(policy.retention_count)
                .bind(&policy.s3_endpoint)
                .bind(&policy.s3_bucket)
                .bind(&policy.s3_prefix)
                .bind(s3_creds.as_ref().map(|c| c.ciphertext.clone()))
                .bind(s3_creds.as_ref().map(|c| c.nonce.clone()))
                .bind(policy.enabled)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(policy)
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                guard.policies.insert(policy.id, policy.clone());
                if let Some(creds) = s3_creds {
                    guard.policy_creds.insert(policy.id, creds);
                }
                Ok(policy)
            }
        }
    }

    pub async fn list_backup_policies(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<BackupPolicyRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, service_id, name, schedule_cron, retention_count,
                            s3_endpoint, s3_bucket, s3_prefix, enabled, created_at
                     FROM backup_policies
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(row_to_policy).collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<BackupPolicyRecord> = guard
                    .policies
                    .values()
                    .filter(|p| p.workspace_id == workspace_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|p| std::cmp::Reverse(p.created_at));
                Ok(list)
            }
        }
    }

    pub async fn get_backup_policy(
        &self,
        workspace_id: Uuid,
        policy_id: Uuid,
    ) -> Result<Option<BackupPolicyRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, service_id, name, schedule_cron, retention_count,
                            s3_endpoint, s3_bucket, s3_prefix, enabled, created_at
                     FROM backup_policies
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(policy_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_policy))
            }
            OpsBackend::Memory(mem) => Ok(mem
                .read()
                .await
                .policies
                .get(&policy_id)
                .filter(|p| p.workspace_id == workspace_id)
                .cloned()),
        }
    }

    pub async fn get_backup_policy_with_secrets(
        &self,
        workspace_id: Uuid,
        policy_id: Uuid,
    ) -> Result<Option<BackupPolicyWithSecrets>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, service_id, name, schedule_cron, retention_count,
                            s3_endpoint, s3_bucket, s3_prefix, s3_credentials_ciphertext,
                            s3_credentials_nonce, enabled, created_at
                     FROM backup_policies
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(policy_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_policy_with_secrets))
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .policies
                    .get(&policy_id)
                    .filter(|p| p.workspace_id == workspace_id)
                    .cloned()
                    .map(|record| BackupPolicyWithSecrets {
                        s3_creds: guard.policy_creds.get(&policy_id).cloned(),
                        record,
                    }))
            }
        }
    }

    pub async fn get_backup_policy_with_secrets_by_id(
        &self,
        policy_id: Uuid,
    ) -> Result<Option<BackupPolicyWithSecrets>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, service_id, name, schedule_cron, retention_count,
                            s3_endpoint, s3_bucket, s3_prefix, s3_credentials_ciphertext,
                            s3_credentials_nonce, enabled, created_at
                     FROM backup_policies
                     WHERE id = $1",
                )
                .bind(policy_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_policy_with_secrets))
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .policies
                    .get(&policy_id)
                    .cloned()
                    .map(|record| BackupPolicyWithSecrets {
                        s3_creds: guard.policy_creds.get(&policy_id).cloned(),
                        record,
                    }))
            }
        }
    }

    pub async fn list_enabled_backup_policies(
        &self,
    ) -> Result<Vec<(BackupPolicyWithSecrets, Option<DateTime<Utc>>)>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT p.id, p.workspace_id, p.service_id, p.name, p.schedule_cron,
                            p.retention_count, p.s3_endpoint, p.s3_bucket, p.s3_prefix,
                            p.s3_credentials_ciphertext, p.s3_credentials_nonce, p.enabled,
                            p.created_at, MAX(r.started_at) AS last_run_at
                     FROM backup_policies p
                     LEFT JOIN backup_runs r ON r.policy_id = p.id
                     WHERE p.enabled = TRUE
                     GROUP BY p.id",
                )
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows
                    .into_iter()
                    .map(|row| {
                        let last_run_at: Option<DateTime<Utc>> = row.get("last_run_at");
                        (row_to_policy_with_secrets(row), last_run_at)
                    })
                    .collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let out = guard
                    .policies
                    .values()
                    .filter(|p| p.enabled)
                    .map(|p| {
                        let last_run_at = guard
                            .runs
                            .values()
                            .filter(|r| r.policy_id == p.id)
                            .map(|r| r.started_at)
                            .max();
                        (
                            BackupPolicyWithSecrets {
                                record: p.clone(),
                                s3_creds: guard.policy_creds.get(&p.id).cloned(),
                            },
                            last_run_at,
                        )
                    })
                    .collect();
                Ok(out)
            }
        }
    }

    pub async fn delete_backup_policy(
        &self,
        workspace_id: Uuid,
        policy_id: Uuid,
    ) -> Result<bool, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM backup_policies WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(policy_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let belongs = guard
                    .policies
                    .get(&policy_id)
                    .map(|p| p.workspace_id == workspace_id)
                    .unwrap_or(false);
                if belongs {
                    guard.policies.remove(&policy_id);
                    guard.policy_creds.remove(&policy_id);
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub async fn create_backup_run(&self, run: BackupRunRecord) -> Result<BackupRunRecord, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO backup_runs (id, workspace_id, policy_id, service_id, status, object_key, started_at)
                     VALUES ($1,$2,$3,$4,$5,$6,$7)",
                )
                .bind(run.id)
                .bind(run.workspace_id)
                .bind(run.policy_id)
                .bind(run.service_id)
                .bind(&run.status)
                .bind(&run.object_key)
                .bind(run.started_at)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(run)
            }
            OpsBackend::Memory(mem) => {
                mem.write().await.runs.insert(run.id, run.clone());
                Ok(run)
            }
        }
    }

    pub async fn finish_backup_run(
        &self,
        run_id: Uuid,
        success: bool,
        size_bytes: u64,
        sha256: Option<&str>,
        local_path: Option<&str>,
        error_message: Option<&str>,
    ) -> Result<(), String> {
        let status = if success { "succeeded" } else { "failed" };
        let now = Utc::now();
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query(
                    "UPDATE backup_runs
                     SET status = $2, size_bytes = $3, sha256 = $4, local_path = $5,
                         error_message = $6, finished_at = $7
                     WHERE id = $1",
                )
                .bind(run_id)
                .bind(status)
                .bind(size_bytes as i64)
                .bind(sha256)
                .bind(local_path)
                .bind(error_message)
                .bind(now)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            OpsBackend::Memory(mem) => {
                if let Some(run) = mem.write().await.runs.get_mut(&run_id) {
                    run.status = status.into();
                    run.size_bytes = size_bytes;
                    run.sha256 = sha256.map(Into::into);
                    run.local_path = local_path.map(Into::into);
                    run.error_message = error_message.map(Into::into);
                    run.finished_at = Some(now);
                }
                Ok(())
            }
        }
    }

    pub async fn list_backup_runs(&self, workspace_id: Uuid) -> Result<Vec<BackupRunRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, policy_id, service_id, status, object_key,
                            local_path, size_bytes, sha256, error_message, started_at, finished_at
                     FROM backup_runs
                     WHERE workspace_id = $1
                     ORDER BY started_at DESC
                     LIMIT 100",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(row_to_run).collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<BackupRunRecord> = guard
                    .runs
                    .values()
                    .filter(|r| r.workspace_id == workspace_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|r| std::cmp::Reverse(r.started_at));
                list.truncate(100);
                Ok(list)
            }
        }
    }

    pub async fn get_backup_run(
        &self,
        workspace_id: Uuid,
        run_id: Uuid,
    ) -> Result<Option<BackupRunRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, policy_id, service_id, status, object_key,
                            local_path, size_bytes, sha256, error_message, started_at, finished_at
                     FROM backup_runs
                     WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(run_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_run))
            }
            OpsBackend::Memory(mem) => Ok(mem
                .read()
                .await
                .runs
                .get(&run_id)
                .filter(|r| r.workspace_id == workspace_id)
                .cloned()),
        }
    }

    pub async fn get_backup_run_by_id(
        &self,
        run_id: Uuid,
    ) -> Result<Option<BackupRunRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, workspace_id, policy_id, service_id, status, object_key,
                            local_path, size_bytes, sha256, error_message, started_at, finished_at
                     FROM backup_runs
                     WHERE id = $1",
                )
                .bind(run_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.map(row_to_run))
            }
            OpsBackend::Memory(mem) => Ok(mem.read().await.runs.get(&run_id).cloned()),
        }
    }

    pub async fn list_succeeded_backup_runs_for_policy(
        &self,
        policy_id: Uuid,
    ) -> Result<Vec<BackupRunRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, policy_id, service_id, status, object_key,
                            local_path, size_bytes, sha256, error_message, started_at, finished_at
                     FROM backup_runs
                     WHERE policy_id = $1 AND status = 'succeeded'
                     ORDER BY started_at DESC",
                )
                .bind(policy_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(row_to_run).collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<BackupRunRecord> = guard
                    .runs
                    .values()
                    .filter(|r| r.policy_id == policy_id && r.status == "succeeded")
                    .cloned()
                    .collect();
                list.sort_by_key(|r| std::cmp::Reverse(r.started_at));
                Ok(list)
            }
        }
    }

    pub async fn delete_backup_run(&self, run_id: Uuid) -> Result<bool, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let res = sqlx::query("DELETE FROM backup_runs WHERE id = $1")
                    .bind(run_id)
                    .execute(pool)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            OpsBackend::Memory(mem) => Ok(mem.write().await.runs.remove(&run_id).is_some()),
        }
    }

    pub async fn record_metric_sample(
        &self,
        node_id: Uuid,
        metrics: &HostMetrics,
    ) -> Result<(), String> {
        let now = Utc::now();
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let temperatures_json = serde_json::to_value(&metrics.temperatures)
                    .unwrap_or_else(|_| serde_json::Value::Array(Vec::new()));
                sqlx::query(
                    "INSERT INTO node_metrics_samples
                        (node_id, cpu_usage_percent, memory_used_bytes, memory_total_bytes,
                         disk_used_bytes, disk_total_bytes,
                         network_rx_bytes_per_sec, network_tx_bytes_per_sec,
                         load_avg_1m, load_avg_5m, load_avg_15m,
                         uptime_secs, running_containers,
                         max_temperature_celsius, temperatures_json, recorded_at)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
                )
                .bind(node_id)
                .bind(metrics.cpu_usage_percent)
                .bind(metrics.memory_used_bytes as i64)
                .bind(metrics.memory_total_bytes as i64)
                .bind(metrics.disk_used_bytes as i64)
                .bind(metrics.disk_total_bytes as i64)
                .bind(metrics.network_rx_bytes_per_sec as i64)
                .bind(metrics.network_tx_bytes_per_sec as i64)
                .bind(metrics.load_avg_1m)
                .bind(metrics.load_avg_5m)
                .bind(metrics.load_avg_15m)
                .bind(metrics.uptime_secs as i64)
                .bind(metrics.running_containers as i32)
                .bind(metrics.max_temperature_celsius)
                .bind(temperatures_json)
                .bind(now)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let samples = guard.metrics.entry(node_id).or_default();
                samples.push(MetricSampleRecord {
                    node_id,
                    cpu_usage_percent: metrics.cpu_usage_percent,
                    memory_used_bytes: metrics.memory_used_bytes,
                    memory_total_bytes: metrics.memory_total_bytes,
                    disk_used_bytes: metrics.disk_used_bytes,
                    disk_total_bytes: metrics.disk_total_bytes,
                    network_rx_bytes_per_sec: metrics.network_rx_bytes_per_sec,
                    network_tx_bytes_per_sec: metrics.network_tx_bytes_per_sec,
                    load_avg_1m: metrics.load_avg_1m,
                    load_avg_5m: metrics.load_avg_5m,
                    load_avg_15m: metrics.load_avg_15m,
                    uptime_secs: metrics.uptime_secs,
                    running_containers: metrics.running_containers,
                    max_temperature_celsius: metrics.max_temperature_celsius,
                    temperatures: metrics.temperatures.clone(),
                    recorded_at: now,
                });
                if samples.len() > 240 {
                    let drain = samples.len() - 240;
                    samples.drain(0..drain);
                }
                Ok(())
            }
        }
    }

    pub async fn list_metric_samples(
        &self,
        node_id: Uuid,
        limit: usize,
    ) -> Result<Vec<MetricSampleRecord>, String> {
        let limit = limit.clamp(1, 240);
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT node_id, cpu_usage_percent, memory_used_bytes, memory_total_bytes,
                            disk_used_bytes, disk_total_bytes,
                            network_rx_bytes_per_sec, network_tx_bytes_per_sec,
                            load_avg_1m, load_avg_5m, load_avg_15m,
                            uptime_secs, running_containers,
                            max_temperature_celsius, temperatures_json, recorded_at
                     FROM node_metrics_samples
                     WHERE node_id = $1
                     ORDER BY recorded_at DESC
                     LIMIT $2",
                )
                .bind(node_id)
                .bind(limit as i64)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                let mut out: Vec<MetricSampleRecord> = rows
                    .into_iter()
                    .map(|r| {
                        let temperatures: Vec<TemperatureSensor> = r
                            .try_get::<serde_json::Value, _>("temperatures_json")
                            .ok()
                            .and_then(|v| serde_json::from_value(v).ok())
                            .unwrap_or_default();
                        MetricSampleRecord {
                            node_id: r.get("node_id"),
                            cpu_usage_percent: r.get("cpu_usage_percent"),
                            memory_used_bytes: r.get::<i64, _>("memory_used_bytes").max(0) as u64,
                            memory_total_bytes: r.get::<i64, _>("memory_total_bytes").max(0) as u64,
                            disk_used_bytes: r.get::<i64, _>("disk_used_bytes").max(0) as u64,
                            disk_total_bytes: r.get::<i64, _>("disk_total_bytes").max(0) as u64,
                            network_rx_bytes_per_sec: r
                                .get::<i64, _>("network_rx_bytes_per_sec")
                                .max(0) as u64,
                            network_tx_bytes_per_sec: r
                                .get::<i64, _>("network_tx_bytes_per_sec")
                                .max(0) as u64,
                            load_avg_1m: r.get("load_avg_1m"),
                            load_avg_5m: r.get("load_avg_5m"),
                            load_avg_15m: r.get("load_avg_15m"),
                            uptime_secs: r.get::<i64, _>("uptime_secs").max(0) as u64,
                            running_containers: r.get::<i32, _>("running_containers").max(0) as u32,
                            max_temperature_celsius: r.get("max_temperature_celsius"),
                            temperatures,
                            recorded_at: r.get("recorded_at"),
                        }
                    })
                    .collect();
                out.reverse();
                Ok(out)
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let samples = guard.metrics.get(&node_id).cloned().unwrap_or_default();
                let start = samples.len().saturating_sub(limit);
                Ok(samples[start..].to_vec())
            }
        }
    }

    pub async fn create_alert_rule(&self, rule: AlertRuleRecord) -> Result<AlertRuleRecord, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO alert_rules (id, workspace_id, name, metric, threshold, enabled)
                     VALUES ($1,$2,$3,$4,$5,$6)",
                )
                .bind(rule.id)
                .bind(rule.workspace_id)
                .bind(&rule.name)
                .bind(&rule.metric)
                .bind(rule.threshold)
                .bind(rule.enabled)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rule)
            }
            OpsBackend::Memory(mem) => {
                mem.write().await.alert_rules.insert(rule.id, rule.clone());
                Ok(rule)
            }
        }
    }

    pub async fn list_alert_rules(&self, workspace_id: Uuid) -> Result<Vec<AlertRuleRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, name, metric, threshold, enabled, created_at
                     FROM alert_rules
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(row_to_alert_rule).collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<AlertRuleRecord> = guard
                    .alert_rules
                    .values()
                    .filter(|r| r.workspace_id == workspace_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|r| std::cmp::Reverse(r.created_at));
                Ok(list)
            }
        }
    }

    pub async fn list_enabled_alert_rules(&self, workspace_id: Uuid) -> Result<Vec<AlertRuleRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, name, metric, threshold, enabled, created_at
                     FROM alert_rules
                     WHERE enabled = TRUE AND workspace_id = $1",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(row_to_alert_rule).collect())
            }
            OpsBackend::Memory(mem) => Ok(mem
                .read()
                .await
                .alert_rules
                .values()
                .filter(|r| r.enabled && r.workspace_id == workspace_id)
                .cloned()
                .collect()),
        }
    }

    pub async fn delete_alert_rule(
        &self,
        workspace_id: Uuid,
        rule_id: Uuid,
    ) -> Result<bool, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let res =
                    sqlx::query("DELETE FROM alert_rules WHERE workspace_id = $1 AND id = $2")
                        .bind(workspace_id)
                        .bind(rule_id)
                        .execute(pool)
                        .await
                        .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let belongs = guard
                    .alert_rules
                    .get(&rule_id)
                    .map(|r| r.workspace_id == workspace_id)
                    .unwrap_or(false);
                if belongs {
                    guard.alert_rules.remove(&rule_id);
                    for incident in &mut guard.alert_incidents {
                        if incident.event.rule_id == Some(rule_id) { incident.event.rule_id = None; }
                    }
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub async fn observe_alert(&self, event: AlertEventRecord, breached: bool) -> Result<bool, String> {
        let Some(rule_id) = event.rule_id else { return Ok(false) };
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let result = sqlx::query(
                    "UPDATE alert_events
                     SET last_seen_at = $4, value = $5, threshold = $6,
                         resolved_at = CASE WHEN $7 THEN NULL ELSE $4 END
                     WHERE workspace_id = $1 AND rule_id = $2 AND node_id = $3
                       AND last_seen_at IS NOT NULL AND resolved_at IS NULL
                       AND last_seen_at <= $4",
                ).bind(event.workspace_id).bind(rule_id).bind(event.node_id)
                    .bind(event.created_at).bind(event.value).bind(event.threshold).bind(breached)
                    .execute(pool).await.map_err(|error| error.to_string())?;
                if !breached || result.rows_affected() > 0 {
                    return Ok(false);
                }
                let opened = sqlx::query(
                    "INSERT INTO alert_events
                        (id, workspace_id, rule_id, node_id, node_name, metric, value, threshold, message, created_at, last_seen_at)
                     SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$10
                     WHERE EXISTS (SELECT 1 FROM alert_rules WHERE id = $3 AND workspace_id = $2 AND enabled)
                     ON CONFLICT (workspace_id, rule_id, node_id)
                       WHERE last_seen_at IS NOT NULL AND resolved_at IS NULL AND rule_id IS NOT NULL
                     DO NOTHING",
                ).bind(event.id).bind(event.workspace_id).bind(rule_id).bind(event.node_id)
                    .bind(&event.node_name).bind(&event.metric).bind(event.value).bind(event.threshold)
                    .bind(&event.message).bind(event.created_at)
                    .execute(pool).await.map_err(|error| error.to_string())?;
                Ok(opened.rows_affected() > 0)
            }
            OpsBackend::Memory(memory) => {
                let mut store = memory.write().await;
                if let Some(incident) = store.alert_incidents.iter_mut().find(|incident| {
                    incident.event.workspace_id == event.workspace_id &&
                    incident.event.node_id == event.node_id &&
                    incident.event.rule_id == Some(rule_id) &&
                    incident.resolved_at.is_none()
                }) {
                    if incident.last_seen_at.is_none_or(|previous| previous <= event.created_at) {
                        incident.last_seen_at = Some(event.created_at);
                        incident.event.value = event.value;
                        incident.event.threshold = event.threshold;
                        if !breached { incident.resolved_at = Some(event.created_at); }
                    }
                    return Ok(false);
                }
                if !breached || !store.alert_rules.get(&rule_id).is_some_and(|rule| rule.enabled && rule.workspace_id == event.workspace_id) {
                    return Ok(false);
                }
                store.alert_events.push(event.clone());
                if store.alert_events.len() > 200 {
                    let drain = store.alert_events.len() - 200;
                    store.alert_events.drain(..drain);
                }
                store.alert_incidents.push(AlertDetail { last_seen_at: Some(event.created_at), resolved_at: None, event });
                Ok(true)
            }
        }
    }

    pub async fn list_alert_incidents(&self, workspace_id: Uuid) -> Result<Vec<AlertDetail>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => sqlx::query_as(
                "SELECT * FROM alert_events WHERE workspace_id = $1 AND last_seen_at IS NOT NULL
                 ORDER BY (resolved_at IS NULL AND rule_id IS NOT NULL) DESC, last_seen_at DESC LIMIT 200",
            ).bind(workspace_id).fetch_all(pool).await.map_err(|error| error.to_string()),
            OpsBackend::Memory(memory) => {
                let guard = memory.read().await;
                let mut rows: Vec<_> = guard.alert_incidents.iter()
                    .filter(|incident| incident.event.workspace_id == workspace_id).cloned().collect();
                rows.sort_unstable_by_key(|incident| std::cmp::Reverse((incident.resolved_at.is_none() && incident.event.rule_id.is_some(), incident.last_seen_at)));
                rows.truncate(200);
                Ok(rows)
            }
        }
    }

    pub async fn get_alert_detail(&self, workspace_id: Uuid, event_id: Uuid) -> Result<Option<AlertDetail>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => sqlx::query_as(
                "SELECT * FROM alert_events WHERE workspace_id = $1 AND id = $2",
            ).bind(workspace_id).bind(event_id).fetch_optional(pool).await.map_err(|error| error.to_string()),
            OpsBackend::Memory(memory) => Ok(memory.read().await.alert_incidents.iter()
                .find(|incident| incident.event.workspace_id == workspace_id && incident.event.id == event_id).cloned()),
        }
    }

    pub async fn list_alert_events(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<AlertEventRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, rule_id, node_id, node_name, metric, value, threshold, message, created_at
                     FROM alert_events
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC
                     LIMIT 100",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| AlertEventRecord {
                        id: r.get("id"),
                        workspace_id: r.get("workspace_id"),
                        rule_id: r.get("rule_id"),
                        node_id: r.get("node_id"),
                        node_name: r.get("node_name"),
                        metric: r.get("metric"),
                        value: r.get("value"),
                        threshold: r.get("threshold"),
                        message: r.get("message"),
                        created_at: r.get("created_at"),
                    })
                    .collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<AlertEventRecord> = guard
                    .alert_events
                    .iter()
                    .filter(|e| e.workspace_id == workspace_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|e| std::cmp::Reverse(e.created_at));
                list.truncate(100);
                Ok(list)
            }
        }
    }

    pub async fn create_notification_channel(
        &self,
        row: NotificationChannelRow,
    ) -> Result<NotificationChannelPublic, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO notification_channels (
                        id, workspace_id, name, kind, target_url_ciphertext, target_url_nonce,
                        signing_secret_ciphertext, signing_secret_nonce, enabled
                     ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
                )
                .bind(row.public.id)
                .bind(row.public.workspace_id)
                .bind(&row.public.name)
                .bind(&row.public.kind)
                .bind(&row.target_url.ciphertext)
                .bind(&row.target_url.nonce)
                .bind(row.signing_secret.as_ref().map(|s| s.ciphertext.clone()))
                .bind(row.signing_secret.as_ref().map(|s| s.nonce.clone()))
                .bind(row.public.enabled)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row.public)
            }
            OpsBackend::Memory(mem) => {
                let pub_rec = row.public.clone();
                mem.write().await.channels.insert(pub_rec.id, row);
                Ok(pub_rec)
            }
        }
    }

    pub async fn list_notification_channels(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<NotificationChannelRow>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, workspace_id, name, kind, enabled, created_at,
                            target_url_ciphertext, target_url_nonce,
                            signing_secret_ciphertext, signing_secret_nonce
                     FROM notification_channels
                     WHERE workspace_id = $1
                     ORDER BY created_at DESC",
                )
                .bind(workspace_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let sig_ct: Option<Vec<u8>> = r.get("signing_secret_ciphertext");
                        let sig_nonce: Option<Vec<u8>> = r.get("signing_secret_nonce");
                        let signing_secret = match (sig_ct, sig_nonce) {
                            (Some(ciphertext), Some(nonce)) => {
                                Some(EncryptedSecret { ciphertext, nonce })
                            }
                            _ => None,
                        };
                        NotificationChannelRow {
                            public: NotificationChannelPublic {
                                id: r.get("id"),
                                workspace_id: r.get("workspace_id"),
                                name: r.get("name"),
                                kind: r.get("kind"),
                                enabled: r.get("enabled"),
                                has_signing_secret: signing_secret.is_some(),
                                created_at: r.get("created_at"),
                            },
                            target_url: EncryptedSecret {
                                ciphertext: r.get("target_url_ciphertext"),
                                nonce: r.get("target_url_nonce"),
                            },
                            signing_secret,
                        }
                    })
                    .collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut list: Vec<NotificationChannelRow> = guard
                    .channels
                    .values()
                    .filter(|c| c.public.workspace_id == workspace_id)
                    .cloned()
                    .collect();
                list.sort_by_key(|c| std::cmp::Reverse(c.public.created_at));
                Ok(list)
            }
        }
    }

    pub async fn delete_notification_channel(
        &self,
        workspace_id: Uuid,
        channel_id: Uuid,
    ) -> Result<bool, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM notification_channels WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(channel_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let belongs = guard
                    .channels
                    .get(&channel_id)
                    .map(|c| c.public.workspace_id == workspace_id)
                    .unwrap_or(false);
                if belongs {
                    guard.channels.remove(&channel_id);
                    return Ok(true);
                }
                Ok(false)
            }
        }
    }

    pub async fn get_cleanup_policy(
        &self,
        workspace_id: Uuid,
        node_id: Uuid,
    ) -> Result<DockerCleanupPolicyRecord, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT node_id, workspace_id, enabled, schedule_cron, threshold_percent,
                            include_build_cache, prune_volumes, last_run_at, last_run_status,
                            last_run_output, updated_at
                     FROM node_cleanup_policies
                     WHERE node_id = $1 AND workspace_id = $2",
                )
                .bind(node_id)
                .bind(workspace_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;

                Ok(row
                    .map(row_to_cleanup_policy)
                    .unwrap_or_else(|| DockerCleanupPolicyRecord::default_for(workspace_id, node_id)))
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .cleanup_policies
                    .get(&node_id)
                    .filter(|p| p.workspace_id == workspace_id)
                    .cloned()
                    .unwrap_or_else(|| {
                        DockerCleanupPolicyRecord::default_for(workspace_id, node_id)
                    }))
            }
        }
    }

    pub async fn upsert_cleanup_policy(
        &self,
        policy: DockerCleanupPolicyRecord,
    ) -> Result<DockerCleanupPolicyRecord, String> {
        let now = Utc::now();
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "INSERT INTO node_cleanup_policies
                        (node_id, workspace_id, enabled, schedule_cron, threshold_percent,
                         include_build_cache, prune_volumes, updated_at)
                     VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
                     ON CONFLICT (node_id) DO UPDATE SET
                        workspace_id = EXCLUDED.workspace_id,
                        enabled = EXCLUDED.enabled,
                        schedule_cron = EXCLUDED.schedule_cron,
                        threshold_percent = EXCLUDED.threshold_percent,
                        include_build_cache = EXCLUDED.include_build_cache,
                        prune_volumes = EXCLUDED.prune_volumes,
                        updated_at = EXCLUDED.updated_at
                     RETURNING node_id, workspace_id, enabled, schedule_cron, threshold_percent,
                               include_build_cache, prune_volumes, last_run_at, last_run_status,
                               last_run_output, updated_at",
                )
                .bind(policy.node_id)
                .bind(policy.workspace_id)
                .bind(policy.enabled)
                .bind(&policy.schedule_cron)
                .bind(policy.threshold_percent)
                .bind(policy.include_build_cache)
                .bind(policy.prune_volumes)
                .bind(now)
                .fetch_one(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(row_to_cleanup_policy(row))
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let existing = guard.cleanup_policies.get(&policy.node_id).cloned();
                let next = DockerCleanupPolicyRecord {
                    last_run_at: existing.as_ref().and_then(|e| e.last_run_at),
                    last_run_status: existing.as_ref().and_then(|e| e.last_run_status.clone()),
                    last_run_output: existing.as_ref().and_then(|e| e.last_run_output.clone()),
                    updated_at: now,
                    ..policy
                };
                guard.cleanup_policies.insert(next.node_id, next.clone());
                Ok(next)
            }
        }
    }

    pub async fn list_enabled_cleanup_policies(&self) -> Result<Vec<DockerCleanupPolicyRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT node_id, workspace_id, enabled, schedule_cron, threshold_percent,
                            include_build_cache, prune_volumes, last_run_at, last_run_status,
                            last_run_output, updated_at
                     FROM node_cleanup_policies
                     WHERE enabled = TRUE",
                )
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows.into_iter().map(row_to_cleanup_policy).collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                Ok(guard
                    .cleanup_policies
                    .values()
                    .filter(|p| p.enabled)
                    .cloned()
                    .collect())
            }
        }
    }

    pub async fn record_cleanup_run(
        &self,
        workspace_id: Uuid,
        node_id: Uuid,
        status: &str,
        output: Option<&str>,
    ) -> Result<(), String> {
        let now = Utc::now();
        let trimmed_output = output.map(|s| {
            const MAX_CHARS: usize = 16_000;
            let total = s.chars().count();
            if total <= MAX_CHARS {
                s.to_string()
            } else {
                let head: String = s.chars().take(12_000).collect();
                let tail: String = s.chars().skip(total - 3_500).collect();
                format!("{head}\n... (truncated) ...\n{tail}")
            }
        });
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO node_cleanup_policies
                        (node_id, workspace_id, last_run_at, last_run_status, last_run_output, updated_at)
                     VALUES ($1,$2,$3,$4,$5,$3)
                     ON CONFLICT (node_id) DO UPDATE SET
                        last_run_at = EXCLUDED.last_run_at,
                        last_run_status = EXCLUDED.last_run_status,
                        last_run_output = EXCLUDED.last_run_output,
                        updated_at = EXCLUDED.updated_at",
                )
                .bind(node_id)
                .bind(workspace_id)
                .bind(now)
                .bind(status)
                .bind(trimmed_output)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(())
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let entry = guard
                    .cleanup_policies
                    .entry(node_id)
                    .or_insert_with(|| DockerCleanupPolicyRecord::default_for(workspace_id, node_id));
                entry.last_run_at = Some(now);
                entry.last_run_status = Some(status.to_string());
                entry.last_run_output = trimmed_output;
                entry.updated_at = now;
                Ok(())
            }
        }
    }
}

fn row_to_cleanup_policy(r: sqlx::postgres::PgRow) -> DockerCleanupPolicyRecord {
    DockerCleanupPolicyRecord {
        node_id: r.get("node_id"),
        workspace_id: r.get("workspace_id"),
        enabled: r.get("enabled"),
        schedule_cron: r.get("schedule_cron"),
        threshold_percent: r.get("threshold_percent"),
        include_build_cache: r.get("include_build_cache"),
        prune_volumes: r.get("prune_volumes"),
        last_run_at: r.get("last_run_at"),
        last_run_status: r.get("last_run_status"),
        last_run_output: r.get("last_run_output"),
        updated_at: r.get("updated_at"),
    }
}

fn row_to_service(r: sqlx::postgres::PgRow) -> ManagedServiceRecord {
    let kind_str: String = r.get("kind");
    ManagedServiceRecord {
        id: r.get("id"),
        workspace_id: r.get("workspace_id"),
        project_id: r.get("project_id"),
        node_id: r.get("node_id"),
        kind: ManagedServiceKind::parse(&kind_str).unwrap_or(ManagedServiceKind::Postgres),
        slug: r.get("slug"),
        name: r.get("name"),
        image: r.get("image"),
        container_name: r.get("container_name"),
        host_port: r.get::<i32, _>("host_port").clamp(1, 65535) as u16,
        status: r.get("status"),
        username: r.get("username"),
        database_name: r.get("database_name"),
        created_at: r.get("created_at"),
    }
}

fn row_to_policy(r: sqlx::postgres::PgRow) -> BackupPolicyRecord {
    BackupPolicyRecord {
        id: r.get("id"),
        workspace_id: r.get("workspace_id"),
        service_id: r.get("service_id"),
        name: r.get("name"),
        schedule_cron: r.get("schedule_cron"),
        retention_count: r.get("retention_count"),
        s3_endpoint: r.get("s3_endpoint"),
        s3_bucket: r.get("s3_bucket"),
        s3_prefix: r.get("s3_prefix"),
        enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}

fn row_to_policy_with_secrets(r: sqlx::postgres::PgRow) -> BackupPolicyWithSecrets {
    let ct: Option<Vec<u8>> = r.get("s3_credentials_ciphertext");
    let nonce: Option<Vec<u8>> = r.get("s3_credentials_nonce");
    let s3_creds = match (ct, nonce) {
        (Some(ciphertext), Some(nonce)) => Some(EncryptedSecret { ciphertext, nonce }),
        _ => None,
    };
    BackupPolicyWithSecrets {
        record: row_to_policy(r),
        s3_creds,
    }
}

fn row_to_run(r: sqlx::postgres::PgRow) -> BackupRunRecord {
    BackupRunRecord {
        id: r.get("id"),
        workspace_id: r.get("workspace_id"),
        policy_id: r.get("policy_id"),
        service_id: r.get("service_id"),
        status: r.get("status"),
        object_key: r.get("object_key"),
        local_path: r.get("local_path"),
        size_bytes: r.get::<i64, _>("size_bytes").max(0) as u64,
        sha256: r.get("sha256"),
        error_message: r.get("error_message"),
        started_at: r.get("started_at"),
        finished_at: r.get("finished_at"),
    }
}

fn row_to_alert_rule(r: sqlx::postgres::PgRow) -> AlertRuleRecord {
    AlertRuleRecord {
        id: r.get("id"),
        workspace_id: r.get("workspace_id"),
        name: r.get("name"),
        metric: r.get("metric"),
        threshold: r.get("threshold"),
        enabled: r.get("enabled"),
        created_at: r.get("created_at"),
    }
}

impl OpsStore {
    pub async fn list_service_links(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Vec<ApplicationServiceLinkRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT l.id, l.workspace_id, l.application_id, l.service_id, l.env_var_key, l.created_at,
                            s.name AS service_name, s.slug AS service_slug, s.kind AS service_kind,
                            s.status AS service_status, s.project_id AS service_project_id,
                            s.node_id AS service_node_id, s.container_name, s.host_port
                     FROM application_service_links l
                     JOIN managed_services s ON s.id = l.service_id
                     WHERE l.workspace_id = $1 AND l.application_id = $2
                     ORDER BY l.created_at ASC",
                )
                .bind(workspace_id)
                .bind(application_id)
                .fetch_all(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(rows
                    .into_iter()
                    .map(|r| {
                        let kind_str: String = r.get("service_kind");
                        ApplicationServiceLinkRecord {
                            id: r.get("id"),
                            workspace_id: r.get("workspace_id"),
                            application_id: r.get("application_id"),
                            service_id: r.get("service_id"),
                            env_var_key: r.get("env_var_key"),
                            service_name: r.get("service_name"),
                            service_slug: r.get("service_slug"),
                            service_kind: ManagedServiceKind::parse(&kind_str)
                                .unwrap_or(ManagedServiceKind::Postgres),
                            service_status: r.get("service_status"),
                            service_project_id: r.get("service_project_id"),
                            service_node_id: r.get("service_node_id"),
                            container_name: r.get("container_name"),
                            host_port: r.get::<i32, _>("host_port").clamp(1, 65535) as u16,
                            created_at: r.get("created_at"),
                        }
                    })
                    .collect())
            }
            OpsBackend::Memory(mem) => {
                let guard = mem.read().await;
                let mut out = Vec::new();
                for link in &guard.service_links {
                    if link.workspace_id != workspace_id || link.application_id != application_id {
                        continue;
                    }
                    if let Some(svc) = guard.services.get(&link.service_id) {
                        out.push(ApplicationServiceLinkRecord {
                            id: link.id,
                            workspace_id: link.workspace_id,
                            application_id: link.application_id,
                            service_id: link.service_id,
                            env_var_key: link.env_var_key.clone(),
                            service_name: svc.record.name.clone(),
                            service_slug: svc.record.slug.clone(),
                            service_kind: svc.record.kind,
                            service_status: svc.record.status.clone(),
                            service_project_id: svc.record.project_id,
                            service_node_id: svc.record.node_id,
                            container_name: svc.record.container_name.clone(),
                            host_port: svc.record.host_port,
                            created_at: link.created_at,
                        });
                    }
                }
                Ok(out)
            }
        }
    }

    pub async fn upsert_service_link(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        service_id: Uuid,
        env_var_key: String,
    ) -> Result<Option<ApplicationServiceLinkRecord>, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let exists = sqlx::query(
                    "SELECT id FROM managed_services WHERE workspace_id = $1 AND id = $2",
                )
                .bind(workspace_id)
                .bind(service_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| e.to_string())?;
                if exists.is_none() {
                    return Ok(None);
                }

                sqlx::query(
                    "INSERT INTO application_service_links
                        (workspace_id, application_id, service_id, env_var_key)
                     VALUES ($1, $2, $3, $4)
                     ON CONFLICT (application_id, service_id)
                     DO UPDATE SET env_var_key = EXCLUDED.env_var_key",
                )
                .bind(workspace_id)
                .bind(application_id)
                .bind(service_id)
                .bind(&env_var_key)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;

                let list = self.list_service_links(workspace_id, application_id).await?;
                Ok(list.into_iter().find(|l| l.service_id == service_id))
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let Some(svc) = guard
                    .services
                    .get(&service_id)
                    .filter(|s| s.record.workspace_id == workspace_id)
                    .map(|s| s.record.clone())
                else {
                    return Ok(None);
                };
                if let Some(existing) = guard.service_links.iter_mut().find(|l| {
                    l.workspace_id == workspace_id
                        && l.application_id == application_id
                        && l.service_id == service_id
                }) {
                    existing.env_var_key = env_var_key.clone();
                    return Ok(Some(ApplicationServiceLinkRecord {
                        id: existing.id,
                        workspace_id,
                        application_id,
                        service_id,
                        env_var_key,
                        service_name: svc.name,
                        service_slug: svc.slug,
                        service_kind: svc.kind,
                        service_status: svc.status,
                        service_project_id: svc.project_id,
                        service_node_id: svc.node_id,
                        container_name: svc.container_name,
                        host_port: svc.host_port,
                        created_at: existing.created_at,
                    }));
                }
                let id = Uuid::new_v4();
                let created_at = Utc::now();
                guard.service_links.push(MemoryServiceLink {
                    id,
                    workspace_id,
                    application_id,
                    service_id,
                    env_var_key: env_var_key.clone(),
                    created_at,
                });
                Ok(Some(ApplicationServiceLinkRecord {
                    id,
                    workspace_id,
                    application_id,
                    service_id,
                    env_var_key,
                    service_name: svc.name,
                    service_slug: svc.slug,
                    service_kind: svc.kind,
                    service_status: svc.status,
                    service_project_id: svc.project_id,
                    service_node_id: svc.node_id,
                    container_name: svc.container_name,
                    host_port: svc.host_port,
                    created_at,
                }))
            }
        }
    }

    pub async fn delete_service_link(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        service_id: Uuid,
    ) -> Result<bool, String> {
        match &self.backend {
            OpsBackend::Postgres(pool) => {
                let res = sqlx::query(
                    "DELETE FROM application_service_links
                     WHERE workspace_id = $1 AND application_id = $2 AND service_id = $3",
                )
                .bind(workspace_id)
                .bind(application_id)
                .bind(service_id)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
                Ok(res.rows_affected() > 0)
            }
            OpsBackend::Memory(mem) => {
                let mut guard = mem.write().await;
                let before = guard.service_links.len();
                guard.service_links.retain(|l| {
                    !(l.workspace_id == workspace_id
                        && l.application_id == application_id
                        && l.service_id == service_id)
                });
                Ok(guard.service_links.len() < before)
            }
        }
    }
}
