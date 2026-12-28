use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Current wire protocol version shared between `upberth-server` and `upberth-agent`.
pub const PROTOCOL_VERSION: u32 = 1;

/// Messages sent from a remote `upberth-agent` to `upberth-server`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum AgentMessage {
    Hello(AgentHello),
    Heartbeat(AgentHeartbeat),
    DeployLog(DeployLogChunk),
    DeployStatus(DeployStatusUpdate),
    ReconcileRoutesAck(ReconcileRoutesResult),
    ContainerActionResult(ContainerActionResponse),
    HostContainersResult(HostContainersResponse),
    HostListeningPortsResult(HostListeningPortsResponse),
    HostContainerControlResult(HostContainerControlResponse),
    TerminalOutput(TerminalOutputEvent),
    TerminalClosed(TerminalClosedEvent),
    ProvisionServiceResult(ProvisionServiceResponse),
    BackupResult(BackupRunResponse),
    BackupRestoreResult(BackupRestoreResponse),
    DockerPruneResult(DockerPruneResponse),
    ProxyControlResult(ProxyControlResponse),
    FanControlResult(FanControlResponse),
    TailscaleControlResult(TailscaleControlResponse),
    AppTailscaleSidecarResult(AppTailscaleSidecarResponse),
    AgentUpdateResult(AgentUpdateResponse),
    ExecTaskResult(ExecTaskResponse),
    VolumeBackupResult(BackupRunResponse),
    /// Additive container lifecycle update or full snapshot emitted by `upberth-agent`.
    ContainerStatesSnapshot(ContainerStatesSnapshot),
}

/// Messages sent from `upberth-server` to a connected `upberth-agent`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome(ServerWelcome),
    HeartbeatAck(HeartbeatAck),
    Deploy(Box<DeployCommand>),
    ReconcileRoutes(ReconcileRoutesCommand),
    DetectComposeServices {
        request_id: Uuid,
        project: ComposeProject,
        #[serde(default)]
        include_stopped: bool,
    },
    ContainerAction(ContainerActionCommand),
    ListHostContainers { request_id: Uuid },
    ListHostListeningPorts { request_id: Uuid },
    HostContainerControl(HostContainerControlCommand),
    TerminalOpen(TerminalOpenCommand),
    TerminalInput(TerminalInputCommand),
    TerminalClose(TerminalCloseCommand),
    ProvisionService(Box<ProvisionServiceCommand>),
    RunBackup(Box<BackupRunCommand>),
    RestoreBackup(Box<BackupRestoreCommand>),
    DockerPrune(DockerPruneCommand),
    ProxyControl(ProxyControlCommand),
    FanControl(FanControlCommand),
    TailscaleControl(TailscaleControlCommand),
    AppTailscaleSidecar(AppTailscaleSidecarCommand),
    UpdateAgent(AgentUpdateCommand),
    ExecTask(ExecTaskCommand),
    RunVolumeBackup(Box<VolumeBackupCommand>),
    Error { code: String, message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentHello {
    pub protocol_version: u32,
    pub node_id: Uuid,
    pub node_name: String,
    pub hostname: String,
    pub agent_version: String,
    pub os: String,
    pub arch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_mode: Option<String>,
    pub capabilities: NodeCapabilities,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NodeCapabilities {
    pub docker: bool,
    pub compose: bool,
    pub caddy: bool,
    #[serde(default)]
    pub tailscale: bool,
    #[serde(default)]
    pub service_domains: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TailscaleStatus {
    pub installed: bool,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tailscale_ips: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailnet_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub https_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub funnel_capable: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub health: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TailscaleProtocol {
    #[default]
    Https,
    Tcp,
}

impl TailscaleProtocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Https => "https",
            Self::Tcp => "tcp",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "https" | "http" | "" => Some(Self::Https),
            "tcp" => Some(Self::Tcp),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerWelcome {
    pub protocol_version: u32,
    pub server_version: String,
    pub heartbeat_interval_secs: u64,
    pub accepted_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentHeartbeat {
    pub node_id: Uuid,
    pub sent_at: DateTime<Utc>,
    pub metrics: HostMetrics,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HeartbeatAck {
    pub received_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TemperatureSensor {
    pub label: String,
    pub temperature_celsius: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_celsius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critical_celsius: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HostMetrics {
    pub cpu_usage_percent: f32,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    #[serde(default)]
    pub disk_used_bytes: u64,
    #[serde(default)]
    pub disk_total_bytes: u64,
    #[serde(default)]
    pub network_rx_bytes_per_sec: u64,
    #[serde(default)]
    pub network_tx_bytes_per_sec: u64,
    #[serde(default)]
    pub load_avg_1m: f32,
    #[serde(default)]
    pub load_avg_5m: f32,
    #[serde(default)]
    pub load_avg_15m: f32,
    pub uptime_secs: u64,
    pub running_containers: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_temperature_celsius: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub temperatures: Vec<TemperatureSensor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fans: Vec<FanSensor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpus: Vec<GpuSensor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lan_ips: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tailscale: Option<TailscaleStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GpuSensor {
    pub index: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utilization_percent: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_used_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_total_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature_celsius: Option<f32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BuildStrategy {
    Dockerfile,
    Compose,
    PrebuiltImage,
    Nixpacks,
    Railpack,
}

impl BuildStrategy {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dockerfile => "dockerfile",
            Self::Compose => "compose",
            Self::PrebuiltImage => "prebuilt_image",
            Self::Nixpacks => "nixpacks",
            Self::Railpack => "railpack",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "dockerfile" => Some(Self::Dockerfile),
            "compose" => Some(Self::Compose),
            "prebuilt_image" => Some(Self::PrebuiltImage),
            "nixpacks" => Some(Self::Nixpacks),
            "railpack" => Some(Self::Railpack),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeployCommand {
    pub deployment_id: Uuid,
    pub application_id: Uuid,
    pub app_slug: String,
    pub strategy: BuildStrategy,
    pub git_url: Option<String>,
    pub git_ref: Option<String>,
    #[serde(default)]
    pub git_token: Option<String>,
    pub image: Option<String>,
    pub dockerfile_path: Option<String>,
    pub compose_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inline_compose: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inline_compose_files: Vec<InlineComposeFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_override_yaml: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_dir: Option<String>,
    pub healthcheck_path: Option<String>,
    pub container_port: u16,
    #[serde(default)]
    pub build_env: BTreeMap<String, String>,
    #[serde(default)]
    pub runtime_env: BTreeMap<String, String>,
    #[serde(default)]
    pub routes: Vec<CaddyRouteSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tls_certs: Vec<CustomTlsCert>,
    #[serde(default)]
    pub previous_container_name: Option<String>,
    #[serde(default)]
    pub compose_project: Option<ComposeProject>,
    #[serde(default)]
    pub preview_pr_number: Option<u32>,
    #[serde(default)]
    pub no_cache: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volumes: Vec<VolumeMountSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_limits: Option<ResourceLimits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docker_network: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_networks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_auth: Option<RegistryAuthSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh_private_key: Option<String>,
    #[serde(default)]
    pub gpu_passthrough: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_device_path: Option<String>,
}

pub fn deployment_container_name(app_slug: &str, deployment_id: Uuid, preview: Option<u32>) -> String {
    let deployment = deployment_id.simple().to_string();
    let short_id = &deployment[..8];
    match preview {
        Some(pr) => format!("{app_slug}-pr{pr}-{short_id}"),
        None => format!("{app_slug}-{short_id}"),
    }
}

/// Sidecar configuration file written alongside an inline Compose stack template.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InlineComposeFile {
    pub path: String,
    pub content: String,
}

/// Ephemeral container registry credentials sent to an agent only during a single deploy pull.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RegistryAuthSpec {
    pub server: String,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for RegistryAuthSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistryAuthSpec")
            .field("server", &self.server)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VolumeMountKind {
    Volume,
    Bind,
    File,
}

impl VolumeMountKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Volume => "volume",
            Self::Bind => "bind",
            Self::File => "file",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "volume" => Some(Self::Volume),
            "bind" => Some(Self::Bind),
            "file" => Some(Self::File),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VolumeMountSpec {
    pub id: Uuid,
    pub kind: VolumeMountKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_path: Option<String>,
    pub mount_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_content: Option<String>,
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ResourceLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_limit_mb: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_limit: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pids_limit: Option<u32>,
}

impl ResourceLimits {
    pub fn is_empty(&self) -> bool {
        self.memory_limit_mb.is_none() && self.cpu_limit.is_none() && self.pids_limit.is_none()
    }
}

/// Deterministic Docker bridge network name shared by apps and managed services in a project
/// (or workspace-wide when a service is not scoped to a project).
pub fn docker_network_name(workspace_id: Uuid, project_id: Option<Uuid>) -> String {
    match project_id {
        Some(pid) => format!("upberth-proj-{}", &pid.simple().to_string()[..12]),
        None => format!("upberth-ws-{}", &workspace_id.simple().to_string()[..12]),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeployLogChunk {
    pub deployment_id: Uuid,
    pub sequence: u64,
    pub stream: LogStream,
    pub line: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LogStream {
    Stdout,
    Stderr,
    System,
}

impl LogStream {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
            Self::System => "system",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "stdout" => Self::Stdout,
            "stderr" => Self::Stderr,
            _ => Self::System,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentPhase {
    Queued,
    Building,
    Healthchecking,
    Switching,
    Running,
    Failed,
    RolledBack,
}

impl DeploymentPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Building => "building",
            Self::Healthchecking => "healthchecking",
            Self::Switching => "switching",
            Self::Running => "running",
            Self::Failed => "failed",
            Self::RolledBack => "rolled_back",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "building" => Some(Self::Building),
            "healthchecking" => Some(Self::Healthchecking),
            "switching" => Some(Self::Switching),
            "running" => Some(Self::Running),
            "failed" => Some(Self::Failed),
            "rolled_back" => Some(Self::RolledBack),
            _ => None,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Running | Self::Failed | Self::RolledBack)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeployStatusUpdate {
    pub deployment_id: Uuid,
    pub phase: DeploymentPhase,
    pub message: Option<String>,
    pub image_tag: Option<String>,
    #[serde(default)]
    pub container_name: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RouteExposureMode {
    #[default]
    Domain,
    LocalPort,
    LocalDomain,
    Tailscale,
}

impl RouteExposureMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Domain => "domain",
            Self::LocalPort => "local_port",
            Self::LocalDomain => "local_domain",
            Self::Tailscale => "tailscale",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "domain" => Some(Self::Domain),
            "local_port" => Some(Self::LocalPort),
            "local_domain" => Some(Self::LocalDomain),
            "tailscale" => Some(Self::Tailscale),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CaddyRouteSpec {
    pub route_id: Uuid,
    pub host: String,
    pub path_prefix: String,
    pub upstream: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_target: Option<ComposeRouteTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_bucket: Option<ServiceBucketTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_target: Option<ContainerRouteTarget>,
    pub auto_https: bool,
    #[serde(default)]
    pub exposure_mode: RouteExposureMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen_port: Option<u16>,
    #[serde(default)]
    pub tailscale_funnel: bool,
    #[serde(default)]
    pub tailscale_protocol: TailscaleProtocol,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServiceBucketTarget {
    pub container_name: String,
    pub bucket: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContainerRouteTarget {
    pub application_id: Uuid,
    pub container_name: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomTlsCert {
    pub id: String,
    pub domains: Vec<String>,
    pub cert_pem: String,
    pub key_pem: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReconcileRoutesCommand {
    #[serde(default)]
    pub request_id: Option<Uuid>,
    pub routes: Vec<CaddyRouteSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tls_certs: Vec<CustomTlsCert>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReconcileRoutesResult {
    #[serde(default)]
    pub request_id: Option<Uuid>,
    pub success: bool,
    pub applied_routes: usize,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub route_errors: BTreeMap<Uuid, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TailscaleControlAction {
    Status,
    Up {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth_key: Option<String>,
    },
    Down,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TailscaleControlCommand {
    pub request_id: Uuid,
    pub action: TailscaleControlAction,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TailscaleControlResponse {
    pub request_id: Uuid,
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<TailscaleStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_url: Option<String>,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppTailscaleSidecarConfig {
    pub application_id: Uuid,
    pub hostname: String,
    pub upstream: String,
    #[serde(default = "default_sidecar_listen_port")]
    pub listen_port: u16,
    #[serde(default)]
    pub funnel: bool,
    #[serde(default)]
    pub protocol: TailscaleProtocol,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_target: Option<ComposeRouteTarget>,
}

fn default_sidecar_listen_port() -> u16 {
    443
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AppTailscaleSidecarAction {
    Status {
        application_id: Uuid,
    },
    Upsert {
        config: Box<AppTailscaleSidecarConfig>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth_key: Option<String>,
    },
    Remove {
        application_id: Uuid,
        #[serde(default)]
        purge_state: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppTailscaleSidecarCommand {
    pub request_id: Uuid,
    pub action: AppTailscaleSidecarAction,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppTailscaleSidecarStatus {
    pub application_id: Uuid,
    pub container_name: String,
    pub running: bool,
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tailscale_ips: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub https_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub funnel_capable: Option<bool>,
    #[serde(default)]
    pub serving: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppTailscaleSidecarResponse {
    pub request_id: Uuid,
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<AppTailscaleSidecarStatus>,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProxyAction {
    Start,
    Restart,
    Stop,
    Status,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProxyControlCommand {
    pub request_id: Uuid,
    pub action: ProxyAction,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProxyControlResponse {
    pub request_id: Uuid,
    pub success: bool,
    pub running: bool,
    pub admin_reachable: bool,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FanControlMode {
    Auto,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FanSensor {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpm: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duty_percent: Option<u8>,
    pub mode: FanControlMode,
    pub controllable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FanControlAction {
    Status,
    Set {
        fan_id: String,
        mode: FanControlMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duty_percent: Option<u8>,
    },
    ResetAll,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FanControlCommand {
    pub request_id: Uuid,
    #[serde(flatten)]
    pub action: FanControlAction,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FanControlResponse {
    pub request_id: Uuid,
    pub success: bool,
    pub supported: bool,
    #[serde(default)]
    pub fans: Vec<FanSensor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContainerActionKind {
    Restart,
    Stop,
    Start,
    Inspect,
    Logs,
    Stats,
}

impl ContainerActionKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "restart" => Some(Self::Restart),
            "stop" => Some(Self::Stop),
            "start" => Some(Self::Start),
            "inspect" => Some(Self::Inspect),
            "logs" => Some(Self::Logs),
            "stats" => Some(Self::Stats),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContainerActionCommand {
    pub request_id: Uuid,
    pub container_name: String,
    pub action: ContainerActionKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContainerActionResponse {
    pub request_id: Uuid,
    pub success: bool,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostContainerMount {
    pub mount_type: String,
    pub source: String,
    pub destination: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub rw: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostContainerPort {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_port: Option<u16>,
    pub container_port: u16,
    pub protocol: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostContainerInfo {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_service: Option<String>,
    #[serde(default)]
    pub ports: Vec<HostContainerPort>,
    #[serde(default)]
    pub mounts: Vec<HostContainerMount>,
    #[serde(default)]
    pub is_core_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostContainersResponse {
    pub request_id: Uuid,
    pub success: bool,
    #[serde(default)]
    pub containers: Vec<HostContainerInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostListeningPort {
    pub protocol: String,
    pub local_ip: String,
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostListeningPortsResponse {
    pub request_id: Uuid,
    pub success: bool,
    #[serde(default)]
    pub ports: Vec<HostListeningPort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComposePortOverride {
    pub service: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_ip: Option<String>,
    pub container_port: u16,
    pub protocol: String,
    pub host_port: u16,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HostContainerControlAction {
    Start,
    Stop,
    Restart,
    Logs,
    Remove,
}

impl HostContainerControlAction {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "start" => Some(Self::Start),
            "stop" => Some(Self::Stop),
            "restart" => Some(Self::Restart),
            "logs" => Some(Self::Logs),
            "remove" => Some(Self::Remove),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Logs => "logs",
            Self::Remove => "remove",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostContainerControlTarget {
    Container { container_name: String },
    ComposeProject { project_name: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostContainerControlCommand {
    pub request_id: Uuid,
    pub target: HostContainerControlTarget,
    pub action: HostContainerControlAction,
    #[serde(default)]
    pub remove_volumes: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HostContainerControlResponse {
    pub request_id: Uuid,
    pub success: bool,
    pub output: String,
    #[serde(default)]
    pub removed_containers: Vec<String>,
    #[serde(default)]
    pub removed_volumes: Vec<String>,
    #[serde(default)]
    pub skipped_volumes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TerminalOpenCommand {
    pub session_id: Uuid,
    pub container_name: String,
    pub shell: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TerminalInputCommand {
    pub session_id: Uuid,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TerminalCloseCommand {
    pub session_id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TerminalOutputEvent {
    pub session_id: Uuid,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TerminalClosedEvent {
    pub session_id: Uuid,
    pub exit_code: Option<i32>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ManagedServiceKind {
    Postgres,
    Redis,
    Seaweedfs,
    Mysql,
    Mariadb,
    Mongodb,
    Valkey,
    Meilisearch,
}

impl ManagedServiceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Redis => "redis",
            Self::Seaweedfs => "seaweedfs",
            Self::Mysql => "mysql",
            Self::Mariadb => "mariadb",
            Self::Mongodb => "mongodb",
            Self::Valkey => "valkey",
            Self::Meilisearch => "meilisearch",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "postgres" => Some(Self::Postgres),
            "redis" => Some(Self::Redis),
            "seaweedfs" => Some(Self::Seaweedfs),
            "mysql" => Some(Self::Mysql),
            "mariadb" => Some(Self::Mariadb),
            "mongodb" => Some(Self::Mongodb),
            "valkey" => Some(Self::Valkey),
            "meilisearch" => Some(Self::Meilisearch),
            _ => None,
        }
    }

    pub fn default_port(&self) -> u16 {
        match self {
            Self::Postgres => 5432,
            Self::Redis => 6379,
            Self::Seaweedfs => 8333,
            Self::Mysql => 3306,
            Self::Mariadb => 3306,
            Self::Mongodb => 27017,
            Self::Valkey => 6379,
            Self::Meilisearch => 7700,
        }
    }

    pub fn default_image(&self) -> &'static str {
        match self {
            Self::Postgres => "postgres:17-alpine",
            Self::Redis => "redis:7-alpine",
            Self::Seaweedfs => "chrislusf/seaweedfs:latest",
            Self::Mysql => "mysql:8.4",
            Self::Mariadb => "mariadb:11",
            Self::Mongodb => "mongo:8",
            Self::Valkey => "valkey/valkey:8-alpine",
            Self::Meilisearch => "getmeili/meilisearch:v1.12",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecTaskCommand {
    pub run_id: Uuid,
    pub container_name: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_bytes: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecTaskResponse {
    pub run_id: Uuid,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub output: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr: Option<String>,
    #[serde(default)]
    pub stdout_truncated: bool,
    #[serde(default)]
    pub stderr_truncated: bool,
    #[serde(default)]
    pub timed_out: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VolumeBackupCommand {
    pub run_id: Uuid,
    pub volume_name: String,
    pub object_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProvisionServiceCommand {
    pub request_id: Uuid,
    pub service_id: Uuid,
    pub kind: ManagedServiceKind,
    pub slug: String,
    pub image: String,
    pub host_port: u16,
    pub username: String,
    pub password: String,
    pub database_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docker_network: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProvisionServiceResponse {
    pub request_id: Uuid,
    pub service_id: Uuid,
    pub success: bool,
    pub container_name: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BackupRunCommand {
    pub run_id: Uuid,
    pub service_kind: ManagedServiceKind,
    pub container_name: String,
    pub username: String,
    pub database_name: String,
    pub object_key: String,
    pub upload_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BackupRunResponse {
    pub run_id: Uuid,
    pub success: bool,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub local_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BackupRestoreCommand {
    pub request_id: Uuid,
    pub run_id: Uuid,
    pub service_kind: ManagedServiceKind,
    pub container_name: String,
    pub username: String,
    pub database_name: String,
    pub local_path: Option<String>,
    pub download_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BackupRestoreResponse {
    pub request_id: Uuid,
    pub success: bool,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DockerPruneCommand {
    pub request_id: Uuid,
    pub include_build_cache: bool,
    #[serde(default)]
    pub prune_volumes: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DockerPruneResponse {
    pub request_id: Uuid,
    pub success: bool,
    pub output: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComposeProject {
    pub name: String,
    // Legacy project names are based on slugs and can overlap across workspaces.
    pub legacy_deployments: Option<Vec<Uuid>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComposeRouteTarget {
    pub application_id: Uuid,
    pub project: ComposeProject,
    pub service: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentUpdateCommand {
    pub request_id: Uuid,
    pub target_version: String,
    pub download_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default)]
    pub restart: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default)]
    pub require_sha256: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentUpdateResponse {
    pub request_id: Uuid,
    pub success: bool,
    pub previous_version: String,
    pub target_version: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposeService {
    pub name: String,
    pub container_id: Option<String>,
    pub ports: Vec<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContainerStateSnapshot {
    pub container_name: String,
    /// Raw Docker container state (`running`, `restarting`, `exited`, `dead`, `created`, `paused`, etc.).
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub oom_killed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContainerStatesSnapshot {
    pub node_id: Uuid,
    #[serde(default)]
    pub full_snapshot: bool,
    #[serde(default)]
    pub containers: Vec<ContainerStateSnapshot>,
}

/// Maps Docker container runtime state to Upberth's managed service status values.
pub fn map_docker_state_to_service_status(
    status: &str,
    health: Option<&str>,
    exit_code: Option<i32>,
    oom_killed: bool,
) -> &'static str {
    let normalized_state = status.trim().to_ascii_lowercase();
    let normalized_health = health.map(|h| h.trim().to_ascii_lowercase());

    match normalized_state.as_str() {
        "running" => match normalized_health.as_deref() {
            Some("unhealthy") => "unhealthy",
            _ => "running",
        },
        "restarting" => "restarting",
        "exited" | "dead" if oom_killed || exit_code.unwrap_or(0) != 0 => "failed",
        _ => "stopped",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_agent_hello_and_heartbeat() {
        let node_id = Uuid::new_v4();
        let hello = AgentMessage::Hello(AgentHello {
            protocol_version: PROTOCOL_VERSION,
            node_id,
            node_name: "labit-01".into(),
            hostname: "labit".into(),
            agent_version: "0.1.0".into(),
            os: "linux".into(),
            arch: "x86_64".into(),
            runtime_mode: Some("binary".into()),
            capabilities: NodeCapabilities {
                docker: true,
                compose: true,
                caddy: true,
                tailscale: true,
                service_domains: false,
            },
        });

        let json = serde_json::to_string(&hello).expect("serialize AgentHello");
        let parsed: AgentMessage = serde_json::from_str(&json).expect("deserialize AgentHello");
        assert_eq!(hello, parsed);

        let hb = AgentMessage::Heartbeat(AgentHeartbeat {
            node_id,
            sent_at: Utc::now(),
            metrics: HostMetrics {
                cpu_usage_percent: 12.5,
                memory_used_bytes: 2 * 1024 * 1024 * 1024,
                memory_total_bytes: 16 * 1024 * 1024 * 1024,
                disk_used_bytes: 40 * 1024 * 1024 * 1024,
                disk_total_bytes: 200 * 1024 * 1024 * 1024,
                network_rx_bytes_per_sec: 128_000,
                network_tx_bytes_per_sec: 64_000,
                load_avg_1m: 0.42,
                load_avg_5m: 0.35,
                load_avg_15m: 0.28,
                uptime_secs: 3600,
                running_containers: 7,
                max_temperature_celsius: Some(54.5),
                temperatures: vec![TemperatureSensor {
                    label: "CPU Package".into(),
                    temperature_celsius: 54.5,
                    max_celsius: Some(62.0),
                    critical_celsius: Some(100.0),
                }],
                fans: vec![],
                gpus: vec![],
                lan_ips: vec!["192.168.1.50".into()],
                tailscale: Some(TailscaleStatus {
                    installed: true,
                    connected: true,
                    backend_state: Some("Running".into()),
                    tailscale_ip: Some("100.64.0.10".into()),
                    tailscale_ips: vec!["100.64.0.10".into()],
                    dns_name: Some("labit.tail1234.ts.net".into()),
                    tailnet_name: Some("tail1234.ts.net".into()),
                    auth_url: None,
                    https_enabled: Some(true),
                    funnel_capable: Some(true),
                    health: vec![],
                }),
            },
        });
        let hb_json = serde_json::to_string(&hb).expect("serialize Heartbeat");
        let hb_parsed: AgentMessage =
            serde_json::from_str(&hb_json).expect("deserialize Heartbeat");
        assert_eq!(hb, hb_parsed);
    }

    #[test]
    fn roundtrip_deploy_command_and_caddy_routes() {
        let mut runtime_env = BTreeMap::new();
        runtime_env.insert("PORT".into(), "3000".into());

        let deploy = ServerMessage::Deploy(Box::new(DeployCommand {
            deployment_id: Uuid::new_v4(),
            application_id: Uuid::new_v4(),
            app_slug: "web-app".into(),
            strategy: BuildStrategy::Dockerfile,
            git_url: Some("https://github.com/Nxdus/example.git".into()),
            git_ref: Some("main".into()),
            git_token: None,
            image: None,
            dockerfile_path: Some("Dockerfile".into()),
            compose_path: None,
            inline_compose: None,
            inline_compose_files: vec![],
            compose_override_yaml: None,
            base_dir: Some("apps/web".into()),
            healthcheck_path: Some("/health".into()),
            container_port: 3000,
            build_env: BTreeMap::new(),
            runtime_env,
            routes: vec![CaddyRouteSpec {
                route_id: Uuid::new_v4(),
                host: "app.example.com".into(),
                path_prefix: "/".into(),
                upstream: "127.0.0.1:41234".into(),
                compose_target: None,
                container_target: None,
                service_bucket: None,
                auto_https: true,
                exposure_mode: RouteExposureMode::Domain,
                listen_port: None,
                tailscale_funnel: false,
                tailscale_protocol: TailscaleProtocol::Https,
            }],
            tls_certs: vec![],
            compose_project: None,
            previous_container_name: Some("upberth-web-app-old12345".into()),
            preview_pr_number: Some(42),
            no_cache: true,
            volumes: vec![],
            resource_limits: None,
            docker_network: Some("upberth-proj-abcdef123456".into()),
            extra_networks: vec![],
            registry_auth: None,
            ssh_private_key: None,
            gpu_passthrough: false,
            gpu_device_path: None,
        }));

        let json = serde_json::to_string(&deploy).expect("serialize DeployCommand");
        let parsed: ServerMessage = serde_json::from_str(&json).expect("deserialize DeployCommand");
        assert_eq!(deploy, parsed);

        let ack = AgentMessage::ReconcileRoutesAck(ReconcileRoutesResult {
            request_id: None,
            success: true,
            applied_routes: 1,
            error: None,
            route_errors: BTreeMap::new(),
        });
        let ack_json = serde_json::to_string(&ack).expect("serialize ReconcileRoutesAck");
        let ack_parsed: AgentMessage =
            serde_json::from_str(&ack_json).expect("deserialize ReconcileRoutesAck");
        assert_eq!(ack, ack_parsed);
    }

    #[test]
    fn roundtrip_container_action_and_terminal_messages() {
        let req_id = Uuid::new_v4();
        let act = ServerMessage::ContainerAction(ContainerActionCommand {
            request_id: req_id,
            container_name: "upberth-api-12345678".into(),
            action: ContainerActionKind::Restart,
        });
        let act_parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&act).unwrap()).unwrap();
        assert_eq!(act, act_parsed);

        let sess_id = Uuid::new_v4();
        let term_open = ServerMessage::TerminalOpen(TerminalOpenCommand {
            session_id: sess_id,
            container_name: "upberth-api-12345678".into(),
            shell: "/bin/sh".into(),
        });
        let term_parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&term_open).unwrap()).unwrap();
        assert_eq!(term_open, term_parsed);

        let term_out = AgentMessage::TerminalOutput(TerminalOutputEvent {
            session_id: sess_id,
            data: "root@container:/#\n".into(),
        });
        let out_parsed: AgentMessage =
            serde_json::from_str(&serde_json::to_string(&term_out).unwrap()).unwrap();
        assert_eq!(term_out, out_parsed);
    }

    #[test]
    fn roundtrip_phase3_ops_messages() {
        let prov = ServerMessage::ProvisionService(Box::new(ProvisionServiceCommand {
            request_id: Uuid::new_v4(),
            service_id: Uuid::new_v4(),
            kind: ManagedServiceKind::Postgres,
            slug: "main-db".into(),
            image: "postgres:17-alpine".into(),
            host_port: 15432,
            username: "upberth".into(),
            password: "secret".into(),
            database_name: "appdb".into(),
            docker_network: Some("upberth-proj-abcdef123456".into()),
        }));
        let parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&prov).unwrap()).unwrap();
        assert_eq!(prov, parsed);

        let prune = ServerMessage::DockerPrune(DockerPruneCommand {
            request_id: Uuid::new_v4(),
            include_build_cache: true,
            prune_volumes: false,
        });
        let prune_parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&prune).unwrap()).unwrap();
        assert_eq!(prune, prune_parsed);

        let proxy = ServerMessage::ProxyControl(ProxyControlCommand {
            request_id: Uuid::new_v4(),
            action: ProxyAction::Start,
        });
        let proxy_parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&proxy).unwrap()).unwrap();
        assert_eq!(proxy, proxy_parsed);
    }

    #[test]
    fn host_container_messages_roundtrip_serde() {
        assert_eq!(PROTOCOL_VERSION, 1);
        let req_id = Uuid::new_v4();

        let list = ServerMessage::ListHostContainers { request_id: req_id };
        let list_parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&list).unwrap()).unwrap();
        assert_eq!(list, list_parsed);

        let list_resp = AgentMessage::HostContainersResult(HostContainersResponse {
            request_id: req_id,
            success: true,
            containers: vec![HostContainerInfo {
                id: "abc123def456".into(),
                name: "langkruabiz-app-cb6b2626-seaweedfs-1".into(),
                image: "chrislusf/seaweedfs:latest".into(),
                state: "running".into(),
                status: "Up 9 hours (healthy)".into(),
                health: Some("healthy".into()),
                created_at: Some("2026-12-26T09:00:00Z".into()),
                compose_project: Some("langkruabiz-app-cb6b2626".into()),
                compose_service: Some("seaweedfs".into()),
                ports: vec![HostContainerPort {
                    host_ip: Some("0.0.0.0".into()),
                    host_port: Some(8333),
                    container_port: 8333,
                    protocol: "tcp".into(),
                }],
                mounts: vec![
                    HostContainerMount {
                        mount_type: "bind".into(),
                        source: "/data/langkruabiz-seaweedfs".into(),
                        destination: "/data".into(),
                        name: None,
                        rw: true,
                    },
                    HostContainerMount {
                        mount_type: "volume".into(),
                        source: "/var/lib/docker/volumes/pg_data/_data".into(),
                        destination: "/var/lib/postgresql/data".into(),
                        name: Some("pg_data".into()),
                        rw: true,
                    },
                ],
                is_core_protected: false,
            }],
            error: None,
        });
        let list_resp_parsed: AgentMessage =
            serde_json::from_str(&serde_json::to_string(&list_resp).unwrap()).unwrap();
        assert_eq!(list_resp, list_resp_parsed);

        let ctrl_container = ServerMessage::HostContainerControl(HostContainerControlCommand {
            request_id: req_id,
            target: HostContainerControlTarget::Container {
                container_name: "langkrua-app-8fd9b833".into(),
            },
            action: HostContainerControlAction::Stop,
            remove_volumes: false,
        });
        let ctrl_parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&ctrl_container).unwrap()).unwrap();
        assert_eq!(ctrl_container, ctrl_parsed);

        let raw_default_remove = serde_json::json!({
            "type": "host_container_control",
            "payload": {
                "request_id": req_id,
                "target": {
                    "kind": "compose_project",
                    "project_name": "langkruabiz-app-cb6b2626"
                },
                "action": "remove"
            }
        });
        let parsed_default: ServerMessage = serde_json::from_value(raw_default_remove).unwrap();
        assert_eq!(
            parsed_default,
            ServerMessage::HostContainerControl(HostContainerControlCommand {
                request_id: req_id,
                target: HostContainerControlTarget::ComposeProject {
                    project_name: "langkruabiz-app-cb6b2626".into(),
                },
                action: HostContainerControlAction::Remove,
                remove_volumes: false,
            })
        );

        let ctrl_resp = AgentMessage::HostContainerControlResult(HostContainerControlResponse {
            request_id: req_id,
            success: true,
            output: "Removed 4 containers".into(),
            removed_containers: vec!["langkruabiz-app-cb6b2626-seaweedfs-1".into()],
            removed_volumes: vec!["langkruabiz-app-cb6b2626_postgres_data".into()],
            skipped_volumes: vec!["shared_vol".into()],
            error: None,
        });
        let ctrl_resp_parsed: AgentMessage =
            serde_json::from_str(&serde_json::to_string(&ctrl_resp).unwrap()).unwrap();
        assert_eq!(ctrl_resp, ctrl_resp_parsed);
    }

    #[test]
    fn container_states_snapshot_round_trips_and_maps_service_status() {
        let node_id = Uuid::new_v4();
        let msg = AgentMessage::ContainerStatesSnapshot(ContainerStatesSnapshot {
            node_id,
            full_snapshot: true,
            containers: vec![ContainerStateSnapshot {
                container_name: "upberth-svc-pg-123".into(),
                status: "running".into(),
                health: Some("healthy".into()),
                exit_code: Some(0),
                oom_killed: false,
            }],
        });
        let parsed: AgentMessage =
            serde_json::from_str(&serde_json::to_string(&msg).unwrap()).unwrap();
        assert_eq!(msg, parsed);

        assert_eq!(
            map_docker_state_to_service_status("running", Some("healthy"), Some(0), false),
            "running"
        );
        assert_eq!(
            map_docker_state_to_service_status("running", None, None, false),
            "running"
        );
        assert_eq!(
            map_docker_state_to_service_status("running", Some("starting"), None, false),
            "running"
        );
        assert_eq!(
            map_docker_state_to_service_status("running", Some("unhealthy"), None, false),
            "unhealthy"
        );
        assert_eq!(
            map_docker_state_to_service_status("restarting", None, Some(1), false),
            "restarting"
        );
        assert_eq!(
            map_docker_state_to_service_status("exited", None, Some(0), false),
            "stopped"
        );
        assert_eq!(
            map_docker_state_to_service_status("exited", None, Some(137), false),
            "failed"
        );
        assert_eq!(
            map_docker_state_to_service_status("exited", None, Some(0), true),
            "failed"
        );
        assert_eq!(
            map_docker_state_to_service_status("dead", None, None, true),
            "failed"
        );
        assert_eq!(
            map_docker_state_to_service_status("created", None, None, false),
            "stopped"
        );
        assert_eq!(
            map_docker_state_to_service_status("paused", None, None, false),
            "stopped"
        );
    }
}
