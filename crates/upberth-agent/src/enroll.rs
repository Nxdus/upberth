use serde::{Deserialize, Serialize};
use tracing::info;
use uuid::Uuid;

use crate::config::{save_credentials, AgentConfig, SavedCredentials};

#[derive(Debug, Serialize)]
struct EnrollRequest {
    token: String,
    node_name: Option<String>,
    hostname: String,
    os: String,
    arch: String,
}

#[derive(Debug, Deserialize)]
struct EnrollResponse {
    node_id: Uuid,
    node_name: String,
    agent_token: String,
    ws_url: String,
}

pub async fn maybe_enroll(cfg: &mut AgentConfig, hostname: &str) -> Result<(), String> {
    let Some(enroll_token) = cfg.enroll_token.clone() else {
        return Ok(());
    };

    let base_url = cfg
        .control_plane_url
        .clone()
        .unwrap_or_else(|| {
            cfg.server_url
                .trim_end_matches("/agent/ws")
                .replace("wss://", "https://")
                .replace("ws://", "http://")
        });

    let endpoint = format!("{}/api/v1/nodes/enroll", base_url.trim_end_matches('/'));
    info!(%endpoint, "Enrolling agent with Control Plane");

    let client = reqwest::Client::new();
    let res = client
        .post(&endpoint)
        .json(&EnrollRequest {
            token: enroll_token,
            node_name: Some(cfg.node_name.clone()),
            hostname: hostname.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
        })
        .send()
        .await
        .map_err(|e| format!("Enrollment HTTP error: {e}"))?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("Enrollment rejected ({status}): {body}"));
    }

    let enrolled: EnrollResponse = res
        .json()
        .await
        .map_err(|e| format!("Invalid enrollment response: {e}"))?;

    let saved = SavedCredentials {
        node_id: enrolled.node_id,
        node_name: enrolled.node_name.clone(),
        agent_token: enrolled.agent_token.clone(),
        ws_url: enrolled.ws_url.clone(),
    };
    save_credentials(&cfg.data_dir, &saved)?;

    cfg.node_id = enrolled.node_id;
    cfg.node_name = enrolled.node_name;
    cfg.token = enrolled.agent_token;
    cfg.server_url = enrolled.ws_url;
    cfg.enroll_token = None;

    info!(
        node_id = %cfg.node_id,
        path = %cfg.credentials_path().display(),
        "Agent enrolled and credentials saved"
    );
    Ok(())
}
