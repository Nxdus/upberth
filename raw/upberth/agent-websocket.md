# Upberth agent websocket

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/crates/upberth-server/src/ws.rs
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** crates/upberth-server/src/ws.rs (lines 1–205, verbatim excerpt)

```rust
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::{header::AUTHORIZATION, HeaderMap, StatusCode},
    response::IntoResponse,
};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::mpsc;
use tracing::{info, warn};
use upberth_protocol::{
    AgentMessage, DeployLogChunk, HeartbeatAck, LogStream, ServerMessage, ServerWelcome,
    TerminalCloseCommand, TerminalInputCommand, TerminalOpenCommand, PROTOCOL_VERSION,
};
use uuid::Uuid;

use crate::{
    crypto::sha256_hex,
    state::{AppState, TerminalRelayMessage},
};

pub async fn agent_ws_handler(
    ws: WebSocketUpgrade,
    headers: HeaderMap,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let raw_token = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));

    let Some(token) = raw_token else {
        warn!("Rejected agent WebSocket without Bearer token");
        return StatusCode::UNAUTHORIZED.into_response();
    };

    let bound_node_id = if token == state.config.agent_token {
        None
    } else {
        match state.repo.verify_node_token(&sha256_hex(token)).await {
            Ok(Some(node_id)) => Some(node_id),
            _ => {
                warn!("Rejected agent WebSocket with invalid token");
                return StatusCode::UNAUTHORIZED.into_response();
            }
        }
    };

    let presented_fp = crate::mtls::extract_client_cert_fingerprint(&headers);
    if let Some(node_id) = bound_node_id {
        if let Ok(Some(expected_fp)) = state.repo.get_node_cert_fingerprint(node_id).await {
            match presented_fp.as_deref() {
                Some(actual) if crate::mtls::fingerprints_match(&expected_fp, actual) => {}
                _ => {
                    warn!(node_id = %node_id, "Rejected agent WebSocket: mTLS certificate fingerprint mismatch");
                    return StatusCode::UNAUTHORIZED.into_response();
                }
            }
        } else if state.config.mtls_required && presented_fp.is_none() {
            warn!(node_id = %node_id, "Rejected agent WebSocket: mTLS client certificate required");
            return StatusCode::UNAUTHORIZED.into_response();
        }
    } else if state.config.mtls_required && presented_fp.is_none() {
        warn!("Rejected bootstrap agent WebSocket: mTLS client certificate required");
        return StatusCode::UNAUTHORIZED.into_response();
    }

    ws.on_upgrade(move |socket| handle_agent_socket(socket, state, bound_node_id))
}

async fn handle_agent_socket(socket: WebSocket, state: AppState, bound_node_id: Option<Uuid>) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<ServerMessage>();

    let writer = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            let payload =
                serde_json::to_string(&msg).expect("ServerMessage serialization cannot fail");
            if ws_tx.send(Message::Text(payload.into())).await.is_err() {
                break;
            }
        }
    });

    let mut connected_node_id: Option<Uuid> = None;

    while let Some(incoming) = ws_rx.next().await {
        let msg = match incoming {
            Ok(msg) => msg,
            Err(err) => {
                warn!(error = %err, "Agent WebSocket read error");
                break;
            }
        };

        match msg {
            Message::Text(text) => {
                let parsed: Result<AgentMessage, _> = serde_json::from_str(text.as_str());
                match parsed {
                    Ok(AgentMessage::Hello(mut hello)) => {
                        if hello.protocol_version != PROTOCOL_VERSION {
                            let _ = out_tx.send(ServerMessage::Error {
                                code: "protocol_mismatch".into(),
                                message: format!(
                                    "Expected protocol v{PROTOCOL_VERSION}, got v{}",
                                    hello.protocol_version
                                ),
                            });
                            break;
                        }

                        if let Some(expected_id) = bound_node_id {
                            hello.node_id = expected_id;
                        }

                        info!(
                            node_id = %hello.node_id,
                            node_name = %hello.node_name,
                            os = %hello.os,
                            arch = %hello.arch,
                            "Agent connected"
                        );
                        let node_id = hello.node_id;
                        connected_node_id = Some(node_id);
                        state.register_node(hello, out_tx.clone()).await;
                        state
                            .mark_bootstrap_node(node_id, bound_node_id.is_none())
                            .await;

                        let welcome = ServerMessage::Welcome(ServerWelcome {
                            protocol_version: PROTOCOL_VERSION,
                            server_version: env!("CARGO_PKG_VERSION").into(),
                            heartbeat_interval_secs: state.config.heartbeat_interval_secs,
                            accepted_at: Utc::now(),
                        });
                        if out_tx.send(welcome).is_err() {
                            break;
                        }

                        // Re-sync routes (including Compose Tailscale bridges & Serve rules)
                        // whenever an agent connects or restarts.
                        let sync_state = state.clone();
                        tokio::spawn(async move {
                            crate::routes::sync_node_routes_on_connect(&sync_state, node_id).await;
                        });
                    }
                    Ok(AgentMessage::Heartbeat(hb)) => {
                        let node_id = connected_node_id.unwrap_or(hb.node_id);
                        state.record_heartbeat(node_id, hb.metrics).await;
                        let ack = ServerMessage::HeartbeatAck(HeartbeatAck {
                            received_at: Utc::now(),
                        });
                        if out_tx.send(ack).is_err() {
                            break;
                        }
                    }
                    Ok(AgentMessage::DeployLog(chunk)) => {
                        state.publish_deploy_log(chunk).await;
                    }
                    Ok(AgentMessage::DeployStatus(status)) => {
                        info!(
                            deployment_id = %status.deployment_id,
                            phase = ?status.phase,
                            "Deploy status update"
                        );
                        let _ = state
                            .repo
                            .update_deployment_status(
                                status.deployment_id,
                                status.phase,
                                status.image_tag.as_deref(),
                                status.container_name.as_deref(),
                            )
                            .await;
                        if let Some(message) = status.message {
                            state
                                .publish_deploy_log(DeployLogChunk {
                                    deployment_id: status.deployment_id,
                                    sequence: 900_000
                                        + (Utc::now().timestamp_millis() as u64 % 99_999),
                                    stream: LogStream::System,
                                    line: format!("[{}] {}", status.phase.as_str(), message),
                                    timestamp: status.updated_at,
                                })
                                .await;
                        }
                    }
                    Ok(AgentMessage::ReconcileRoutesAck(res)) => {
                        if let Some(node_id) = connected_node_id {
                            state.set_node_caddy_capability(node_id, res.success).await;
                        }
                        if res.success {
                            info!(applied = res.applied_routes, "Agent reconciled Caddy routes");
                        } else {
                            warn!(error = ?res.error, "Agent failed to reconcile Caddy routes");
                        }
                        state.resolve_pending_reconcile(res).await;
                    }
                    Ok(AgentMessage::ContainerActionResult(resp)) => {
                        state.resolve_pending_action(resp).await;
                    }
                    Ok(AgentMessage::TerminalOutput(ev)) => {
```
