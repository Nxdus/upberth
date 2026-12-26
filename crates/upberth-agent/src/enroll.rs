use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::info;
use uuid::Uuid;

use crate::config::{load_credentials, save_credentials, AgentConfig, SavedCredentials};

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

    if let Some(saved) = load_credentials(&cfg.data_dir) {
        info!(
            node_id = %saved.node_id,
            path = %cfg.credentials_path().display(),
            "Agent already enrolled; skipping UPBERTH_ENROLL_TOKEN"
        );
        cfg.node_id = saved.node_id;
        cfg.node_name = saved.node_name;
        cfg.token = saved.agent_token;
        cfg.server_url = saved.ws_url;
        cfg.enroll_token = None;
        return Ok(());
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn skips_enrollment_when_credentials_already_exist() {
        let dir = std::env::temp_dir().join(format!("upberth-enroll-test-{}", Uuid::new_v4()));
        let saved = SavedCredentials {
            node_id: Uuid::new_v4(),
            node_name: "nxdus-01".into(),
            agent_token: "ub_node_existing".into(),
            ws_url: "ws://127.0.0.1:8080/agent/ws".into(),
            cert_fingerprint_sha256: None,
        };
        save_credentials(&dir, &saved).unwrap();

        let mut cfg = AgentConfig {
            control_plane_url: Some("http://127.0.0.1:1".into()),
            enroll_token: Some("ub_enroll_already_used".into()),
            server_url: "ws://127.0.0.1:1/agent/ws".into(),
            node_id: Uuid::new_v4(),
            node_name: "temp".into(),
            token: "dev-bootstrap-token".into(),
            caddy_admin_url: "http://127.0.0.1:2019".into(),
            data_dir: dir.clone(),
            tls_client_cert: None,
            tls_client_key: None,
            tls_ca_cert: None,
        };

        maybe_enroll(&mut cfg, "nxdus-01").await.unwrap();
        assert_eq!(cfg.node_id, saved.node_id);
        assert_eq!(cfg.node_name, saved.node_name);
        assert_eq!(cfg.token, saved.agent_token);
        assert_eq!(cfg.server_url, saved.ws_url);
        assert!(cfg.enroll_token.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
