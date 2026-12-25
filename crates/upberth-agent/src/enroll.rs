use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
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
    #[serde(skip_serializing_if = "Option::is_none")]
    client_cert_pem: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cert_fingerprint_sha256: Option<String>,
}

fn cert_fingerprint_from_pem(pem: &str) -> Option<String> {
    let mut b64 = String::new();
    let mut inside = false;
    for line in pem.lines() {
        let trimmed = line.trim();
        if trimmed == "-----BEGIN CERTIFICATE-----" {
            inside = true;
            continue;
        }
        if trimmed == "-----END CERTIFICATE-----" {
            break;
        }
        if inside {
            b64.push_str(trimmed);
        }
    }
    let der = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some(hex::encode(Sha256::digest(&der)))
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

    let client_cert_pem = cfg
        .tls_client_cert
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok());
    let cert_fingerprint_sha256 = client_cert_pem
        .as_deref()
        .and_then(cert_fingerprint_from_pem);

    let client = reqwest::Client::new();
    let res = client
        .post(&endpoint)
        .json(&EnrollRequest {
            token: enroll_token,
            node_name: Some(cfg.node_name.clone()),
            hostname: hostname.into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            client_cert_pem,
            cert_fingerprint_sha256: cert_fingerprint_sha256.clone(),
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
        cert_fingerprint_sha256,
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
