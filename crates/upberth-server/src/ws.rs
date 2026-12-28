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
    let mut connected_conn_id: Option<Uuid> = None;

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
                        let conn_id = state.register_node(hello, out_tx.clone()).await;
                        connected_conn_id = Some(conn_id);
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
                        let max_temp = hb.metrics.max_temperature_celsius;
                        state.record_heartbeat(node_id, hb.metrics).await;
                        if let Some(temp) = max_temp {
                            let st = state.clone();
                            tokio::spawn(async move {
                                crate::phase5_ops::evaluate_fan_curves(&st, node_id, temp).await;
                            });
                        }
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
                        if let Some(node_id) = connected_node_id {
                            state
                                .emit_node_event("deployments", node_id, Some(status.deployment_id))
                                .await;
                            if status.phase == upberth_protocol::DeploymentPhase::Running {
                                state.emit_node_event("applications", node_id, None).await;
                            }
                        } else {
                            state.emit_event(
                                "deployments",
                                None,
                                None,
                                Some(status.deployment_id),
                            );
                        }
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
                        state
                            .relay_terminal_message(
                                ev.session_id,
                                TerminalRelayMessage::Output(ev.data),
                            )
                            .await;
                    }
                    Ok(AgentMessage::TerminalClosed(ev)) => {
                        state
                            .relay_terminal_message(
                                ev.session_id,
                                TerminalRelayMessage::Closed {
                                    exit_code: ev.exit_code,
                                    reason: ev.reason,
                                },
                            )
                            .await;
                    }
                    Ok(AgentMessage::ProvisionServiceResult(res)) => {
                        let status = if res.success { "running" } else { "failed" };
                        let _ = state.ops.update_service_status(res.service_id, status).await;
                        if let Some(node_id) = connected_node_id {
                            state
                                .emit_node_event("services", node_id, Some(res.service_id))
                                .await;
                            if res.success {
                                let state = state.clone();
                                tokio::spawn(async move {
                                    crate::service_domains::sync_provisioned_service(
                                        &state, node_id, res.service_id,
                                    ).await;
                                });
                            }
                        } else {
                            state.emit_event("services", None, None, Some(res.service_id));
                        }
                    }
                    Ok(AgentMessage::BackupResult(res)) => {
                        let _ = state
                            .ops
                            .finish_backup_run(
                                res.run_id,
                                res.success,
                                res.size_bytes,
                                res.sha256.as_deref(),
                                res.local_path.as_deref(),
                                res.error.as_deref(),
                            )
                            .await;
                        if let Some(node_id) = connected_node_id {
                            state
                                .emit_node_event("backups", node_id, Some(res.run_id))
                                .await;
                        } else {
                            state.emit_event("backups", None, None, Some(res.run_id));
                        }
                        if res.success {
                            let st = state.clone();
                            let run_id = res.run_id;
                            tokio::spawn(async move {
                                let pruned = crate::phase3::enforce_backup_retention(&st, run_id).await;
                                if pruned > 0 {
                                    info!(run_id = %run_id, pruned, "Pruned expired backup runs");
                                    st.emit_event("backups", None, None, Some(run_id));
                                }
                            });
                        }
                    }
                    Ok(AgentMessage::BackupRestoreResult(res)) => {
                        info!(request_id = %res.request_id, success = res.success, "Backup restore finished");
                    }
                    Ok(AgentMessage::AgentUpdateResult(res)) => {
                        let status = if res.success { "succeeded" } else { "failed" };
                        let msg = if res.message.is_empty() {
                            None
                        } else {
                            Some(res.message.as_str())
                        };
                        let _ = state
                            .updates
                            .finish_run_by_request_id(
                                res.request_id,
                                status,
                                msg,
                                res.error.as_deref(),
                            )
                            .await;
                        if res.success {
                            info!(
                                request_id = %res.request_id,
                                from = %res.previous_version,
                                to = %res.target_version,
                                message = %res.message,
                                "Agent self-update succeeded"
                            );
                        } else {
                            warn!(
                                request_id = %res.request_id,
                                error = ?res.error,
                                "Agent self-update failed"
                            );
                        }
                        state.resolve_pending_agent_update(res).await;
                        state.emit_event("system_updates", None, connected_node_id, None);
                    }
                    Ok(AgentMessage::DockerPruneResult(res)) => {
                        if let Some(node_id) = connected_node_id {
                            state.emit_node_event("cleanup", node_id, Some(node_id)).await;
                        }
                        state.resolve_pending_prune(res).await;
                    }
                    Ok(AgentMessage::ProxyControlResult(res)) => {
                        if let Some(node_id) = connected_node_id {
                            state
                                .set_node_caddy_capability(node_id, res.admin_reachable)
                                .await;
                            state.emit_node_event("routes", node_id, Some(node_id)).await;
                        }
                        state.resolve_pending_proxy_control(res).await;
                    }
                    Ok(AgentMessage::FanControlResult(res)) => {
                        state.resolve_pending_fan_control(res).await;
                    }
                    Ok(AgentMessage::TailscaleControlResult(res)) => {
                        if let (Some(node_id), Some(ts_status)) =
                            (connected_node_id, res.status.clone())
                        {
                            state.set_node_tailscale_status(node_id, ts_status).await;
                        }
                        state.resolve_pending_tailscale_control(res).await;
                    }
                    Ok(AgentMessage::AppTailscaleSidecarResult(res)) => {
                        if let Some(node_id) = connected_node_id {
                            state.emit_node_event("sidecars", node_id, Some(node_id)).await;
                        }
                        state.resolve_pending_sidecar(res).await;
                    }
                    Ok(AgentMessage::HostContainersResult(res)) => {
                        state.resolve_pending_host_containers(res).await;
                    }
                    Ok(AgentMessage::HostListeningPortsResult(res)) => {
                        state.resolve_pending_host_listening_ports(res).await;
                    }
                    Ok(AgentMessage::HostContainerControlResult(res)) => {
                        if let Some(node_id) = connected_node_id {
                            state.emit_node_event("containers", node_id, Some(node_id)).await;
                        }
                        state.resolve_pending_host_container_control(res).await;
                    }
                    Ok(AgentMessage::ContainerStatesSnapshot(snap)) => {
                        let node_id = connected_node_id.unwrap_or(snap.node_id);
                        let mapped: Vec<(String, &'static str)> = snap
                            .containers
                            .iter()
                            .map(|c| {
                                let name = c.container_name.trim_start_matches('/').to_string();
                                let status = upberth_protocol::map_docker_state_to_service_status(
                                    &c.status,
                                    c.health.as_deref(),
                                    c.exit_code,
                                    c.oom_killed,
                                );
                                (name, status)
                            })
                            .collect();
                        if let Ok(changed) =
                            state.ops.reconcile_node_service_statuses(node_id, &mapped).await
                        {
                            for (ws_id, svc_id) in changed {
                                state.emit_event(
                                    "services",
                                    Some(ws_id),
                                    Some(node_id),
                                    Some(svc_id),
                                );
                            }
                        }
                        state.emit_node_event("containers", node_id, Some(node_id)).await;
                    }
                    Ok(AgentMessage::ExecTaskResult(res)) => {
                        if let Some(cron_res) = state.resolve_pending_exec_task(res).await {
                            let st = state.clone();
                            tokio::spawn(async move {
                                crate::phase5_ops::finish_cron_run(&st, cron_res).await;
                            });
                        }
                    }
                    Ok(AgentMessage::VolumeBackupResult(res)) => {
                        let st = state.clone();
                        tokio::spawn(async move {
                            crate::phase5_ops::finish_volume_backup_run(&st, res).await;
                        });
                    }
                    Err(err) => {
                        warn!(error = %err, "Failed to decode AgentMessage");
                        let _ = out_tx.send(ServerMessage::Error {
                            code: "invalid_payload".into(),
                            message: err.to_string(),
                        });
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    drop(out_tx);
    let _ = writer.await;

    if let (Some(node_id), Some(conn_id)) = (connected_node_id, connected_conn_id) {
        if state.mark_node_offline(node_id, conn_id).await {
            info!(node_id = %node_id, conn_id = %conn_id, "Agent disconnected");
        } else {
            info!(
                node_id = %node_id,
                conn_id = %conn_id,
                "Stale agent connection closed; newer session remains active"
            );
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct TerminalWsQuery {
    pub ticket: String,
    #[serde(default = "default_shell")]
    pub shell: String,
}

fn default_shell() -> String {
    "/bin/sh".into()
}

pub async fn terminal_ws_handler(
    ws: WebSocketUpgrade,
    Path(app_id): Path<Uuid>,
    Query(query): Query<TerminalWsQuery>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let Some(ticket) = state.consume_terminal_ticket(&query.ticket).await else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if ticket.application_id != app_id {
        return StatusCode::FORBIDDEN.into_response();
    }

    let shell = match query.shell.as_str() {
        "/bin/sh" | "/bin/bash" | "sh" | "bash" => query.shell,
        _ => "/bin/sh".into(),
    };

    ws.on_upgrade(move |socket| {
        handle_browser_terminal(socket, state, ticket.node_id, ticket.container_name, shell)
    })
}

async fn handle_browser_terminal(
    socket: WebSocket,
    state: AppState,
    node_id: Uuid,
    container_name: String,
    shell: String,
) {
    let session_id = Uuid::new_v4();
    let mut relay_rx = state.register_terminal_session(session_id).await;

    if let Err(err) = state
        .send_to_node(
            node_id,
            ServerMessage::TerminalOpen(TerminalOpenCommand {
                session_id,
                container_name,
                shell,
            }),
        )
        .await
    {
        state.remove_terminal_session(session_id).await;
        let (mut tx, _) = socket.split();
        let _ = tx
            .send(Message::Text(
                format!("[upberth] Unable to open terminal: {err}\r\n").into(),
            ))
            .await;
        return;
    }

    let (mut browser_tx, mut browser_rx) = socket.split();

    let to_browser = tokio::spawn(async move {
        while let Some(msg) = relay_rx.recv().await {
            match msg {
                TerminalRelayMessage::Output(data) => {
                    if browser_tx.send(Message::Text(data.into())).await.is_err() {
                        break;
                    }
                }
                TerminalRelayMessage::Closed { exit_code, reason } => {
                    let note = match (exit_code, reason) {
                        (_, Some(r)) => format!("\r\n[session closed: {r}]\r\n"),
                        (Some(code), None) => format!("\r\n[process exited with code {code}]\r\n"),
                        _ => "\r\n[session closed]\r\n".into(),
                    };
                    let _ = browser_tx.send(Message::Text(note.into())).await;
                    let _ = browser_tx.send(Message::Close(None)).await;
                    break;
                }
            }
        }
    });

    while let Some(incoming) = browser_rx.next().await {
        match incoming {
            Ok(Message::Text(text))
                if state
                    .send_to_node(
                        node_id,
                        ServerMessage::TerminalInput(TerminalInputCommand {
                            session_id,
                            data: text.to_string(),
                        }),
                    )
                    .await
                    .is_err() =>
            {
                break;
            }
            Ok(Message::Close(_)) | Err(_) => break,
            _ => {}
        }
    }

    let _ = state
        .send_to_node(
            node_id,
            ServerMessage::TerminalClose(TerminalCloseCommand { session_id }),
        )
        .await;
    state.remove_terminal_session(session_id).await;
    to_browser.abort();
}
