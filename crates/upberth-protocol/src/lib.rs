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
    TerminalOutput(TerminalOutputEvent),
    TerminalClosed(TerminalClosedEvent),
    ProvisionServiceResult(ProvisionServiceResponse),
    BackupResult(BackupRunResponse),
    BackupRestoreResult(BackupRestoreResponse),
    DockerPruneResult(DockerPruneResponse),
}

/// Messages sent from `upberth-server` to a connected `upberth-agent`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome(ServerWelcome),
    HeartbeatAck(HeartbeatAck),
    Deploy(Box<DeployCommand>),
    ReconcileRoutes(ReconcileRoutesCommand),
    ContainerAction(ContainerActionCommand),
    TerminalOpen(TerminalOpenCommand),
    TerminalInput(TerminalInputCommand),
    TerminalClose(TerminalCloseCommand),
    ProvisionService(Box<ProvisionServiceCommand>),
    RunBackup(Box<BackupRunCommand>),
    RestoreBackup(Box<BackupRestoreCommand>),
    DockerPrune(DockerPruneCommand),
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
    pub capabilities: NodeCapabilities,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NodeCapabilities {
    pub docker: bool,
    pub compose: bool,
    pub caddy: bool,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct HostMetrics {
    pub cpu_usage_percent: f32,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub uptime_secs: u64,
    pub running_containers: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BuildStrategy {
    Dockerfile,
    Compose,
    PrebuiltImage,
}

impl BuildStrategy {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dockerfile => "dockerfile",
            Self::Compose => "compose",
            Self::PrebuiltImage => "prebuilt_image",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "dockerfile" => Some(Self::Dockerfile),
            "compose" => Some(Self::Compose),
            "prebuilt_image" => Some(Self::PrebuiltImage),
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
    pub image: Option<String>,
    pub dockerfile_path: Option<String>,
    pub compose_path: Option<String>,
    pub healthcheck_path: Option<String>,
    pub container_port: u16,
    #[serde(default)]
    pub build_env: BTreeMap<String, String>,
    #[serde(default)]
    pub runtime_env: BTreeMap<String, String>,
    #[serde(default)]
    pub routes: Vec<CaddyRouteSpec>,
    #[serde(default)]
    pub previous_container_name: Option<String>,
    #[serde(default)]
    pub preview_pr_number: Option<u32>,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CaddyRouteSpec {
    pub route_id: Uuid,
    pub host: String,
    pub path_prefix: String,
    pub upstream: String,
    pub auto_https: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReconcileRoutesCommand {
    pub routes: Vec<CaddyRouteSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReconcileRoutesResult {
    pub success: bool,
    pub applied_routes: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContainerActionKind {
    Restart,
    Stop,
    Start,
    Inspect,
}

impl ContainerActionKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "restart" => Some(Self::Restart),
            "stop" => Some(Self::Stop),
            "start" => Some(Self::Start),
            "inspect" => Some(Self::Inspect),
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
}

impl ManagedServiceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Redis => "redis",
            Self::Seaweedfs => "seaweedfs",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "postgres" => Some(Self::Postgres),
            "redis" => Some(Self::Redis),
            "seaweedfs" => Some(Self::Seaweedfs),
            _ => None,
        }
    }

    pub fn default_port(&self) -> u16 {
        match self {
            Self::Postgres => 5432,
            Self::Redis => 6379,
            Self::Seaweedfs => 8333,
        }
    }

    pub fn default_image(&self) -> &'static str {
        match self {
            Self::Postgres => "postgres:17-alpine",
            Self::Redis => "redis:7-alpine",
            Self::Seaweedfs => "chrislusf/seaweedfs:latest",
        }
    }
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
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DockerPruneResponse {
    pub request_id: Uuid,
    pub success: bool,
    pub output: String,
    pub error: Option<String>,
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
            capabilities: NodeCapabilities {
                docker: true,
                compose: true,
                caddy: true,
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
                uptime_secs: 3600,
                running_containers: 7,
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
            image: None,
            dockerfile_path: Some("Dockerfile".into()),
            compose_path: None,
            healthcheck_path: Some("/health".into()),
            container_port: 3000,
            build_env: BTreeMap::new(),
            runtime_env,
            routes: vec![CaddyRouteSpec {
                route_id: Uuid::new_v4(),
                host: "app.example.com".into(),
                path_prefix: "/".into(),
                upstream: "127.0.0.1:41234".into(),
                auto_https: true,
            }],
            previous_container_name: Some("upberth-web-app-old12345".into()),
            preview_pr_number: Some(42),
        }));

        let json = serde_json::to_string(&deploy).expect("serialize DeployCommand");
        let parsed: ServerMessage = serde_json::from_str(&json).expect("deserialize DeployCommand");
        assert_eq!(deploy, parsed);

        let ack = AgentMessage::ReconcileRoutesAck(ReconcileRoutesResult {
            success: true,
            applied_routes: 1,
            error: None,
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
        }));
        let parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&prov).unwrap()).unwrap();
        assert_eq!(prov, parsed);

        let prune = ServerMessage::DockerPrune(DockerPruneCommand {
            request_id: Uuid::new_v4(),
            include_build_cache: true,
        });
        let prune_parsed: ServerMessage =
            serde_json::from_str(&serde_json::to_string(&prune).unwrap()).unwrap();
        assert_eq!(prune, prune_parsed);
    }
}
