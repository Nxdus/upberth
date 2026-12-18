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
}

/// Messages sent from `upberth-server` to a connected `upberth-agent`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome(ServerWelcome),
    HeartbeatAck(HeartbeatAck),
    Deploy(Box<DeployCommand>),
    ReconcileRoutes(ReconcileRoutesCommand),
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
        let hb_parsed: AgentMessage = serde_json::from_str(&hb_json).expect("deserialize Heartbeat");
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
        let ack_parsed: AgentMessage = serde_json::from_str(&ack_json).expect("deserialize ReconcileRoutesAck");
        assert_eq!(ack, ack_parsed);
    }
}
