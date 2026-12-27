mod caddy;
mod config;
mod compose;
mod container;
mod container_watcher;
mod deployer;
mod enroll;
mod fan;
mod host_containers;
mod host_ports;
mod ipmi;
mod lan_proxy;
mod mdns;
mod ops;
mod tailscale;
mod telemetry;
mod terminal;
mod updater;

use std::time::Duration;

use chrono::Utc;
use config::AgentConfig;
use futures_util::{SinkExt, StreamExt};
use telemetry::TelemetryCollector;
use tokio::{sync::mpsc, time::MissedTickBehavior};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, http::HeaderValue, Message},
};
use tracing::{error, info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use upberth_protocol::{
    AgentHeartbeat, AgentHello, AgentMessage, ServerMessage, PROTOCOL_VERSION,
};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--docker-self-update-helper") {
        tracing_subscriber::registry()
            .with(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| "upberth_agent=info".into()),
            )
            .with(tracing_subscriber::fmt::layer())
            .init();
        let (Some(old_id), Some(new_image)) = (args.get(2), args.get(3)) else {
            eprintln!("Usage: upberth-agent --docker-self-update-helper <old_id> <new_image>");
            std::process::exit(2);
        };
        if let Err(err) = updater::run_docker_self_update_helper(old_id, new_image).await {
            tracing::error!(error = %err, "Docker self-update helper failed");
            std::process::exit(1);
        }
        return;
    }

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "upberth_agent=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let mut cfg = AgentConfig::from_env();
    let mut collector = TelemetryCollector::new();
    let hostname = collector.hostname();

    if let Err(err) = enroll::maybe_enroll(&mut cfg, &hostname).await {
        error!(error = %err, "Agent enrollment failed");
        std::process::exit(1);
    }

    if cfg.enroll_token.is_none() && !cfg.credentials_path().exists() {
        let saved = config::SavedCredentials {
            node_id: cfg.node_id,
            node_name: cfg.node_name.clone(),
            agent_token: cfg.token.clone(),
            ws_url: cfg.server_url.clone(),
            cert_fingerprint_sha256: None,
        };
        if let Err(err) = config::save_credentials(&cfg.data_dir, &saved) {
            warn!(error = %err, "Failed to persist agent node_id; restarts may generate a new ID");
        }
    }

    if cfg.tls_client_cert.is_some() || cfg.tls_client_key.is_some() || cfg.tls_ca_cert.is_some() {
        info!(
            has_client_cert = cfg.tls_client_cert.is_some(),
            has_client_key = cfg.tls_client_key.is_some(),
            has_ca_cert = cfg.tls_ca_cert.is_some(),
            "mTLS certificate configuration loaded"
        );
    }

    info!(
        node_id = %cfg.node_id,
        node_name = %cfg.node_name,
        server_url = %cfg.server_url,
        "Starting upberth-agent"
    );

    let mut backoff_secs = 2u64;

    loop {
        match run_session(&cfg, &mut collector).await {
            Ok(()) => {
                info!("Agent session ended cleanly");
                break;
            }
            Err(err) => {
                error!(error = %err, retry_in_secs = backoff_secs, "Agent session error; reconnecting");
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                    _ = tokio::signal::ctrl_c() => {
                        info!("Shutdown signal received during reconnect backoff");
                        break;
                    }
                }
                backoff_secs = (backoff_secs * 2).min(30);
            }
        }
    }
}

async fn run_session(
    cfg: &AgentConfig,
    collector: &mut TelemetryCollector,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut request = cfg.server_url.as_str().into_client_request()?;
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&format!("Bearer {}", cfg.token))?,
    );

    let (ws_stream, _response) = connect_async(request).await?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<AgentMessage>();

    let writer = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if ws_tx.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
        let _ = ws_tx.send(Message::Close(None)).await;
    });

    let hello = AgentMessage::Hello(AgentHello {
        protocol_version: PROTOCOL_VERSION,
        node_id: cfg.node_id,
        node_name: cfg.node_name.clone(),
        hostname: collector.hostname(),
        agent_version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        runtime_mode: Some(updater::detect_runtime_mode()),
        capabilities: TelemetryCollector::detect_capabilities(),
    });
    out_tx.send(hello)?;

    let mut heartbeat_secs = 5u64;
    if let Some(first) = ws_rx.next().await {
        let msg = first?;
        if let Message::Text(text) = msg {
            match serde_json::from_str::<ServerMessage>(text.as_str())? {
                ServerMessage::Welcome(welcome) => {
                    heartbeat_secs = welcome.heartbeat_interval_secs.max(1);
                    info!(
                        server_version = %welcome.server_version,
                        heartbeat_secs,
                        "Connected and registered with upberth-server"
                    );
                }
                ServerMessage::Error { code, message } => {
                    return Err(format!("Server rejected handshake ({code}): {message}").into());
                }
                other => {
                    warn!(?other, "Unexpected first message from server");
                }
            }
        }
    }

    let mut ticker = tokio::time::interval(Duration::from_secs(heartbeat_secs));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let terminal_mgr = terminal::TerminalManager::default();
    let watcher_handle = container_watcher::spawn_container_watcher(cfg.node_id, out_tx.clone());

    let session_result: Result<(), Box<dyn std::error::Error>> = loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("Shutdown signal received, closing WebSocket");
                break Ok(());
            }
            _ = ticker.tick() => {
                let hb = AgentMessage::Heartbeat(AgentHeartbeat {
                    node_id: cfg.node_id,
                    sent_at: Utc::now(),
                    metrics: collector.sample().await,
                });
                if out_tx.send(hb).is_err() {
                    break Err("Outbound WebSocket writer closed".into());
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<ServerMessage>(text.as_str()) {
                            Ok(ServerMessage::HeartbeatAck(_)) => {}
                            Ok(ServerMessage::ReconcileRoutes(cmd)) => {
                                info!(routes = cmd.routes.len(), "Received Caddy route reconcile command");
                                let admin_url = cfg.caddy_admin_url.clone();
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let mut res = caddy::reconcile_routes_with_tls(&admin_url, &cmd.routes, &cmd.tls_certs).await;
                                    res.request_id = cmd.request_id;
                                    let _ = tx.send(AgentMessage::ReconcileRoutesAck(res));
                                });
                            }
                            Ok(ServerMessage::ProxyControl(cmd)) => {
                                info!(action = ?cmd.action, "Received Caddy proxy control command");
                                let admin_url = cfg.caddy_admin_url.clone();
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = caddy::control_proxy(&admin_url, cmd).await;
                                    let _ = tx.send(AgentMessage::ProxyControlResult(res));
                                });
                            }
                            Ok(ServerMessage::FanControl(cmd)) => {
                                info!(action = ?cmd.action, "Received fan control command");
                                let tx = out_tx.clone();
                                tokio::task::spawn_blocking(move || {
                                    let res = fan::control_fans(cmd);
                                    let _ = tx.send(AgentMessage::FanControlResult(res));
                                });
                            }
                            Ok(ServerMessage::TailscaleControl(cmd)) => {
                                info!("Received Tailscale control command");
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = tailscale::control_tailscale(cmd).await;
                                    let _ = tx.send(AgentMessage::TailscaleControlResult(res));
                                });
                            }
                            Ok(ServerMessage::AppTailscaleSidecar(cmd)) => {
                                info!("Received app Tailscale sidecar command");
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = tailscale::control_app_sidecar(cmd).await;
                                    let _ = tx.send(AgentMessage::AppTailscaleSidecarResult(res));
                                });
                            }
                            Ok(ServerMessage::Deploy(cmd)) => {
                                info!(
                                    deployment_id = %cmd.deployment_id,
                                    app = %cmd.app_slug,
                                    strategy = ?cmd.strategy,
                                    "Received deploy command"
                                );
                                deployer::spawn_deployment(
                                    *cmd,
                                    cfg.data_dir.clone(),
                                    cfg.caddy_admin_url.clone(),
                                    out_tx.clone(),
                                );
                            }
                            Ok(ServerMessage::DetectComposeServices { request_id, project, include_stopped }) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let result = compose::detect_services(&project, include_stopped).await;
                                    let _ = tx.send(AgentMessage::ContainerActionResult(
                                        upberth_protocol::ContainerActionResponse {
                                            request_id,
                                            success: result.is_ok(),
                                            output: result.as_ref().cloned().unwrap_or_default(),
                                            error: result.err(),
                                        },
                                    ));
                                });
                            }
                            Ok(ServerMessage::ContainerAction(cmd)) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = container::run_container_action(cmd).await;
                                    let _ = tx.send(AgentMessage::ContainerActionResult(res));
                                });
                            }
                            Ok(ServerMessage::ListHostContainers { request_id }) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = host_containers::list_host_containers(request_id).await;
                                    let _ = tx.send(AgentMessage::HostContainersResult(res));
                                });
                            }
                            Ok(ServerMessage::ListHostListeningPorts { request_id }) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = host_ports::list_host_listening_ports(request_id).await;
                                    let _ = tx.send(AgentMessage::HostListeningPortsResult(res));
                                });
                            }
                            Ok(ServerMessage::HostContainerControl(cmd)) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = host_containers::control_host_containers(cmd).await;
                                    let _ = tx.send(AgentMessage::HostContainerControlResult(res));
                                });
                            }
                            Ok(ServerMessage::TerminalOpen(cmd)) => {
                                terminal_mgr.open(cmd, out_tx.clone()).await;
                            }
                            Ok(ServerMessage::TerminalInput(cmd)) => {
                                terminal_mgr.write_input(cmd.session_id, cmd.data).await;
                            }
                            Ok(ServerMessage::TerminalClose(cmd)) => {
                                terminal_mgr.close(cmd.session_id).await;
                            }
                            Ok(ServerMessage::ProvisionService(cmd)) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = ops::provision_service(*cmd).await;
                                    let _ = tx.send(AgentMessage::ProvisionServiceResult(res));
                                });
                            }
                            Ok(ServerMessage::RunBackup(cmd)) => {
                                let tx = out_tx.clone();
                                let dir = cfg.data_dir.clone();
                                tokio::spawn(async move {
                                    let res = ops::run_backup(*cmd, &dir).await;
                                    let _ = tx.send(AgentMessage::BackupResult(res));
                                });
                            }
                            Ok(ServerMessage::RestoreBackup(cmd)) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = ops::restore_backup(*cmd).await;
                                    let _ = tx.send(AgentMessage::BackupRestoreResult(res));
                                });
                            }
                            Ok(ServerMessage::ExecTask(cmd)) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = ops::run_exec_task(cmd).await;
                                    let _ = tx.send(AgentMessage::ExecTaskResult(res));
                                });
                            }
                            Ok(ServerMessage::RunVolumeBackup(cmd)) => {
                                let tx = out_tx.clone();
                                let dir = cfg.data_dir.clone();
                                tokio::spawn(async move {
                                    let res = ops::run_volume_backup(*cmd, &dir).await;
                                    let _ = tx.send(AgentMessage::VolumeBackupResult(res));
                                });
                            }
                            Ok(ServerMessage::DockerPrune(cmd)) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let res = ops::run_docker_prune(cmd).await;
                                    let _ = tx.send(AgentMessage::DockerPruneResult(res));
                                });
                            }
                            Ok(ServerMessage::UpdateAgent(cmd)) => {
                                let tx = out_tx.clone();
                                tokio::spawn(async move {
                                    let (res, should_exit) = updater::run_self_update(cmd).await;
                                    let ok = res.success;
                                    let _ = tx.send(AgentMessage::AgentUpdateResult(res));
                                    if ok && should_exit {
                                        tokio::time::sleep(Duration::from_millis(500)).await;
                                        info!("Agent self-update complete; exiting for supervisor restart");
                                        std::process::exit(0);
                                    }
                                });
                            }
                            Ok(ServerMessage::Error { code, message }) => {
                                warn!(%code, %message, "Server reported error");
                            }
                            Ok(ServerMessage::Welcome(_)) => {}
                            Err(err) => {
                                warn!(error = %err, "Failed to parse ServerMessage");
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => {
                        break Err("Control Plane closed WebSocket connection".into());
                    }
                    Some(Err(err)) => {
                        break Err(err.into());
                    }
                    _ => {}
                }
            }
        }
    };

    watcher_handle.abort();
    drop(out_tx);
    let _ = writer.await;
    session_result
}
