use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use upberth_protocol::{AgentUpdateCommand, ServerMessage};
use uuid::Uuid;

use crate::{auth::AuthUser, phase4::require_min_role, state::AppState};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

pub fn normalize_fingerprint(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .trim_start_matches("sha256:")
        .trim_start_matches("SHA256:")
        .chars()
        .filter(|c| !matches!(c, ':' | ' ' | '\t'))
        .collect::<String>()
        .to_ascii_lowercase();
    if cleaned.len() == 64 && hex::decode(&cleaned).is_ok() {
        Some(cleaned)
    } else {
        None
    }
}

pub fn fingerprint_from_pem(pem: &str) -> Result<String, String> {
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
    if b64.is_empty() {
        return Err("PEM certificate block not found".into());
    }
    let der = STANDARD
        .decode(b64)
        .map_err(|e| format!("Invalid certificate base64: {e}"))?;
    Ok(hex::encode(Sha256::digest(&der)))
}

pub fn extract_client_cert_fingerprint(headers: &HeaderMap) -> Option<String> {
    for name in [
        "x-client-cert-fingerprint",
        "x-forwarded-tls-client-cert-sha256",
        "ssl-client-fingerprint",
    ] {
        if let Some(val) = headers.get(name).and_then(|v| v.to_str().ok()) {
            if let Some(fp) = normalize_fingerprint(val) {
                return Some(fp);
            }
        }
    }
    None
}

pub fn fingerprints_match(expected: &str, actual: &str) -> bool {
    match (normalize_fingerprint(expected), normalize_fingerprint(actual)) {
        (Some(a), Some(b)) => bool::from(a.as_bytes().ct_eq(b.as_bytes())),
        _ => false,
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateAgentRequest {
    pub target_version: Option<String>,
    pub download_url: Option<String>,
    pub sha256: Option<String>,
    pub restart: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct UpdateAgentDispatchResponse {
    pub dispatched: bool,
    pub request_id: Uuid,
    pub node_id: Uuid,
    pub target_version: String,
    pub download_url: String,
}

pub fn default_agent_download_url(base: &str, version: &str, os: &str, arch: &str) -> String {
    let ext = if os == "windows" { ".exe" } else { "" };
    format!(
        "{}/v{}/upberth-agent-{}-{}{}",
        base.trim_end_matches('/'),
        version.trim_start_matches('v'),
        os,
        arch,
        ext
    )
}

pub async fn update_node_agent(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
    body: Option<Json<UpdateAgentRequest>>,
) -> Result<Json<UpdateAgentDispatchResponse>, ApiErr> {
    require_min_role(&sess, "admin")?;
    let req = body.map(|Json(b)| b).unwrap_or(UpdateAgentRequest {
        target_version: None,
        download_url: None,
        sha256: None,
        restart: None,
    });

    let node = state
        .nodes
        .read()
        .await
        .get(&node_id)
        .cloned()
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Connected node not found"))?;

    let target_version = req
        .target_version
        .map(|v| v.trim().trim_start_matches('v').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());

    let download_url = match req.download_url.map(|u| u.trim().to_string()).filter(|u| !u.is_empty()) {
        Some(url) => url,
        None => {
            let base = state
                .config
                .agent_release_base_url
                .as_deref()
                .ok_or_else(|| {
                    err_json(
                        StatusCode::BAD_REQUEST,
                        "Provide download_url or configure UPBERTH_AGENT_RELEASE_BASE_URL",
                    )
                })?;
            default_agent_download_url(base, &target_version, &node.os, &node.arch)
        }
    };

    if !download_url.starts_with("https://") && !download_url.starts_with("http://") {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "download_url must start with http:// or https://",
        ));
    }

    let request_id = Uuid::new_v4();
    let cmd = ServerMessage::UpdateAgent(AgentUpdateCommand {
        request_id,
        target_version: target_version.clone(),
        download_url: download_url.clone(),
        sha256: req.sha256.filter(|s| !s.trim().is_empty()),
        restart: req.restart.unwrap_or(true),
    });

    state
        .send_to_node(node_id, cmd)
        .await
        .map_err(|e| err_json(StatusCode::SERVICE_UNAVAILABLE, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "node.agent_update_dispatched",
            "node",
            node_id.to_string(),
            serde_json::json!({
                "request_id": request_id,
                "previous_version": node.agent_version,
                "target_version": target_version,
                "download_url": download_url,
            }),
        )
        .await;

    Ok(Json(UpdateAgentDispatchResponse {
        dispatched: true,
        request_id,
        node_id,
        target_version,
        download_url,
    }))
}

#[derive(Debug, Deserialize)]
pub struct BindNodeCertRequest {
    pub client_cert_pem: Option<String>,
    pub cert_fingerprint_sha256: Option<String>,
}

pub async fn bind_node_client_cert(
    AuthUser(sess): AuthUser,
    Path(node_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<BindNodeCertRequest>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    require_min_role(&sess, "admin")?;
    let fingerprint = if let Some(pem) = body.client_cert_pem.as_deref().filter(|s| !s.trim().is_empty()) {
        fingerprint_from_pem(pem).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?
    } else if let Some(raw) = body.cert_fingerprint_sha256.as_deref().filter(|s| !s.trim().is_empty()) {
        normalize_fingerprint(raw)
            .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Invalid SHA-256 fingerprint"))?
    } else {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Provide client_cert_pem or cert_fingerprint_sha256",
        ));
    };

    let updated = state
        .repo
        .set_node_cert_fingerprint(sess.workspace.id, node_id, Some(&fingerprint))
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !updated {
        return Err(err_json(StatusCode::NOT_FOUND, "Node not found in workspace"));
    }

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "node.mtls_cert_bound",
            "node",
            node_id.to_string(),
            serde_json::json!({ "cert_fingerprint_sha256": fingerprint }),
        )
        .await;

    Ok(Json(serde_json::json!({
        "node_id": node_id,
        "cert_fingerprint_sha256": fingerprint,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_compares_fingerprints() {
        let raw = "SHA256:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99";
        let norm = normalize_fingerprint(raw).unwrap();
        assert_eq!(norm.len(), 64);
        assert!(fingerprints_match(raw, &norm));
        assert!(!fingerprints_match(raw, "00".repeat(32).as_str()));
    }

    #[test]
    fn computes_pem_fingerprint_and_default_download_url() {
        let der = b"fake-der-certificate";
        let pem = format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            STANDARD.encode(der)
        );
        let fp = fingerprint_from_pem(&pem).unwrap();
        assert_eq!(fp, hex::encode(Sha256::digest(der)));

        let url = default_agent_download_url(
            "https://github.com/Nxdus/upberth/releases/download",
            "0.2.0",
            "linux",
            "x86_64",
        );
        assert_eq!(
            url,
            "https://github.com/Nxdus/upberth/releases/download/v0.2.0/upberth-agent-linux-x86_64"
        );
    }
}
