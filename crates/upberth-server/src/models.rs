use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use upberth_protocol::{BuildStrategy, DeploymentPhase, LogStream, RouteExposureMode};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSummary {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub is_instance_admin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSummary {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub role: String,
}

#[derive(Debug, Clone)]
pub struct AuthenticatedSession {
    pub user: UserSummary,
    pub workspace: WorkspaceSummary,
}

#[derive(Debug, Clone)]
pub struct UserAuthRecord {
    pub user: UserSummary,
    pub password_hash: String,
    pub workspace: WorkspaceSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub default_environment_id: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentRecord {
    pub id: Uuid,
    pub project_id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerRegistryPublic {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub server: String,
    pub username: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ContainerRegistryWithSecret {
    pub public: ContainerRegistryPublic,
    pub secret: EncryptedSecret,
}

#[derive(Debug, Clone)]
pub struct SharedEnvVarRow {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub project_id: Uuid,
    pub environment_id: Option<Uuid>,
    pub key: String,
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub is_build_time: bool,
    pub is_secret: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedEnvVarPublic {
    pub id: Uuid,
    pub project_id: Uuid,
    pub environment_id: Option<Uuid>,
    pub key: String,
    pub value: Option<String>,
    pub is_build_time: bool,
    pub is_secret: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationRecord {
    pub id: Uuid,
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
    #[serde(default)]
    pub inline_compose_yaml: Option<String>,
    #[serde(default)]
    pub inline_compose_files_json: Option<String>,
    #[serde(default)]
    pub compose_port_overrides_json: Option<String>,
    pub healthcheck_path: Option<String>,
    pub container_port: u16,
    pub has_webhook_secret: bool,
    pub pr_previews_enabled: bool,
    pub preview_base_domain: Option<String>,
    pub active_deployment_id: Option<Uuid>,
    #[serde(default)]
    pub memory_limit_mb: Option<i32>,
    #[serde(default)]
    pub cpu_limit: Option<f32>,
    #[serde(default)]
    pub pids_limit: Option<i32>,
    #[serde(default)]
    pub base_dir: Option<String>,
    #[serde(default)]
    pub watch_paths: Vec<String>,
    #[serde(default)]
    pub registry_id: Option<Uuid>,
    #[serde(default)]
    pub git_provider: Option<String>,
    #[serde(default)]
    pub git_deploy_key_id: Option<Uuid>,
    #[serde(default)]
    pub gpu_passthrough: bool,
    #[serde(default)]
    pub gpu_device_path: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationVolumeRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub kind: upberth_protocol::VolumeMountKind,
    pub name: String,
    pub host_path: Option<String>,
    pub mount_path: String,
    pub file_content: Option<String>,
    pub read_only: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationServiceLinkRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub service_id: Uuid,
    pub env_var_key: String,
    pub service_name: String,
    pub service_slug: String,
    pub service_kind: upberth_protocol::ManagedServiceKind,
    pub service_status: String,
    pub service_project_id: Option<Uuid>,
    pub service_node_id: Option<Uuid>,
    pub container_name: String,
    pub host_port: u16,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReleaseConfigSnapshot {
    pub build_strategy: String,
    pub git_repository: Option<String>,
    pub git_branch: Option<String>,
    pub image: Option<String>,
    pub dockerfile_path: Option<String>,
    pub compose_path: Option<String>,
    #[serde(default)]
    pub inline_compose_sha256: Option<String>,
    pub healthcheck_path: Option<String>,
    pub container_port: u16,
    pub domains: Vec<String>,
    #[serde(default)]
    pub memory_limit_mb: Option<i32>,
    #[serde(default)]
    pub cpu_limit: Option<f32>,
    #[serde(default)]
    pub pids_limit: Option<i32>,
    #[serde(default)]
    pub volumes: Vec<String>,
    #[serde(default)]
    pub base_dir: Option<String>,
    #[serde(default)]
    pub watch_paths: Vec<String>,
    #[serde(default)]
    pub registry_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldDiff {
    pub field: String,
    pub previous: Option<String>,
    pub current: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreDeployDiffResponse {
    pub active_deployment_id: Option<Uuid>,
    pub has_changes: bool,
    pub changed_fields: Vec<FieldDiff>,
    pub added_env_keys: Vec<String>,
    pub removed_env_keys: Vec<String>,
    pub current_env_count: usize,
}

#[derive(Debug, Clone)]
pub struct EncryptedSecret {
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct EnvVarRow {
    pub id: Uuid,
    pub application_id: Uuid,
    pub key: String,
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub is_build_time: bool,
    pub is_secret: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvVarPublic {
    pub id: Uuid,
    pub key: String,
    pub value: Option<String>,
    pub is_build_time: bool,
    pub is_secret: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub host: String,
    pub path_prefix: String,
    pub target_port: u16,
    pub compose_service: Option<String>,
    pub auto_https: bool,
    pub exposure_mode: RouteExposureMode,
    pub listen_port: Option<u16>,
    pub tailscale_funnel: bool,
    #[serde(default)]
    pub tailscale_protocol: upberth_protocol::TailscaleProtocol,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconcile_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reconcile_error: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub node_id: Option<Uuid>,
    pub status: DeploymentPhase,
    pub commit_sha: Option<String>,
    pub commit_message: Option<String>,
    pub image_tag: Option<String>,
    pub container_name: Option<String>,
    pub config_snapshot: Option<ReleaseConfigSnapshot>,
    pub env_keys: Vec<String>,
    pub rollback_from_id: Option<Uuid>,
    pub preview_pr_number: Option<i32>,
    pub preview_domain: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewDeploymentRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub pr_number: i32,
    pub branch: String,
    pub domain: String,
    pub deployment_id: Option<Uuid>,
    pub container_name: Option<String>,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentLogRecord {
    pub deployment_id: Uuid,
    pub sequence: u64,
    pub stream: LogStream,
    pub line: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnrolledNode {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub hostname: String,
    pub status: String,
    pub agent_version: String,
    pub os: String,
    pub arch: String,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
}
