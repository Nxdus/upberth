use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub control_plane_url: Option<String>,
    pub enroll_token: Option<String>,
    pub server_url: String,
    pub node_id: Uuid,
    pub node_name: String,
    pub token: String,
    pub caddy_admin_url: String,
    pub data_dir: PathBuf,
    pub tls_client_cert: Option<PathBuf>,
    pub tls_client_key: Option<PathBuf>,
    pub tls_ca_cert: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedCredentials {
    pub node_id: Uuid,
    pub node_name: String,
    pub agent_token: String,
    pub ws_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cert_fingerprint_sha256: Option<String>,
}

impl AgentConfig {
    pub fn from_env() -> Self {
        let data_dir = std::env::var("UPBERTH_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(".upberth-agent"));

        let saved = load_credentials(&data_dir);

        let control_plane_url = std::env::var("UPBERTH_CONTROL_PLANE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty());
        let enroll_token = std::env::var("UPBERTH_ENROLL_TOKEN")
            .ok()
            .filter(|v| !v.trim().is_empty());

        let server_url = std::env::var("UPBERTH_SERVER_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| saved.as_ref().map(|c| c.ws_url.clone()))
            .unwrap_or_else(|| "ws://127.0.0.1:8080/agent/ws".into());

        let node_id = std::env::var("UPBERTH_NODE_ID")
            .ok()
            .and_then(|v| Uuid::parse_str(&v).ok())
            .or_else(|| saved.as_ref().map(|c| c.node_id))
            .unwrap_or_else(Uuid::new_v4);

        let hostname = sysinfo::System::host_name().unwrap_or_else(|| "unknown-host".into());
        let node_name = std::env::var("UPBERTH_NODE_NAME")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| saved.as_ref().map(|c| c.node_name.clone()))
            .unwrap_or(hostname);

        let token = std::env::var("UPBERTH_AGENT_TOKEN")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| saved.as_ref().map(|c| c.agent_token.clone()))
            .unwrap_or_else(|| "dev-bootstrap-token".into());

        let caddy_admin_url = std::env::var("UPBERTH_CADDY_ADMIN_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:2019".into());

        let tls_client_cert = std::env::var("UPBERTH_TLS_CLIENT_CERT")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);
        let tls_client_key = std::env::var("UPBERTH_TLS_CLIENT_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);
        let tls_ca_cert = std::env::var("UPBERTH_TLS_CA_CERT")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);

        Self {
            control_plane_url,
            enroll_token,
            server_url,
            node_id,
            node_name,
            token,
            caddy_admin_url,
            data_dir,
            tls_client_cert,
            tls_client_key,
            tls_ca_cert,
        }
    }

    pub fn credentials_path(&self) -> PathBuf {
        self.data_dir.join("agent-credentials.json")
    }
}

pub fn load_credentials(data_dir: &std::path::Path) -> Option<SavedCredentials> {
    let path = data_dir.join("agent-credentials.json");
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_credentials(
    data_dir: &std::path::Path,
    creds: &SavedCredentials,
) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let path = data_dir.join("agent-credentials.json");
    let json = serde_json::to_string_pretty(creds).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}
