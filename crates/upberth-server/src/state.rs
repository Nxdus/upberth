use std::{collections::HashMap, sync::Arc};

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use tokio::sync::{broadcast, mpsc, oneshot, RwLock};
use upberth_protocol::{
    AgentHello, AgentUpdateResponse, AppTailscaleSidecarResponse, ContainerActionResponse,
    DeployLogChunk, DockerPruneResponse, ExecTaskResponse, FanControlResponse,
    HostContainerControlResponse, HostContainerInfo, HostContainersResponse, HostListeningPort,
    HostListeningPortsResponse, HostMetrics, NodeCapabilities, ProxyControlResponse,
    ReconcileRoutesResult, ServerMessage, TailscaleControlResponse, TailscaleStatus,
};
use uuid::Uuid;

use crate::{
    config::ServerConfig,
    crypto::SecretBox,
    domains::DomainStore,
    github::{GitHubStore, PendingManifestState},
    oauth::OAuthStore,
    ops_store::OpsStore,
    phase5_ops::Phase5Store,
    repo::Repository,
    tailscale_sidecar::TailscaleSidecarStore,
    team_store::{AuditLogRecord, TeamStore},
    updates::UpdateStore,
};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    Online,
    Offline,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeSnapshot {
    pub node_id: Uuid,
    pub node_name: String,
    pub hostname: String,
    pub status: NodeStatus,
    pub agent_version: String,
    pub os: String,
    pub arch: String,
    pub runtime_mode: Option<String>,
    pub capabilities: NodeCapabilities,
    pub metrics: Option<HostMetrics>,
    pub connected_at: DateTime<Utc>,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub enum TerminalRelayMessage {
    Output(String),
    Closed {
        exit_code: Option<i32>,
        reason: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct TerminalTicket {
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub node_id: Uuid,
    pub container_name: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RouteReconcileState {
    pub status: String,
    pub error: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct CachedNodePortScan {
    pub containers: Vec<HostContainerInfo>,
    pub listening_ports: Vec<HostListeningPort>,
    pub scanned_at: Option<DateTime<Utc>>,
}

/// Lightweight invalidation event pushed over `/api/v1/events/stream`.
#[derive(Debug, Clone, Serialize)]
pub struct LiveEvent {
    pub topic: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<Uuid>,
    pub at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<ServerConfig>,
    pub repo: Repository,
    pub ops: OpsStore,
    pub team: TeamStore,
    pub github: GitHubStore,
    pub domains: DomainStore,
    pub sidecars: TailscaleSidecarStore,
    pub updates: UpdateStore,
    pub phase5: Phase5Store,
    pub oauth: OAuthStore,
    pub secrets: SecretBox,
    pub nodes: Arc<RwLock<HashMap<Uuid, NodeSnapshot>>>,
    pub bootstrap_nodes: Arc<RwLock<std::collections::HashSet<Uuid>>>,
    pub agent_channels: Arc<RwLock<HashMap<Uuid, mpsc::UnboundedSender<ServerMessage>>>>,
    pub agent_conn_ids: Arc<RwLock<HashMap<Uuid, Uuid>>>,
    pub log_streams: Arc<RwLock<HashMap<Uuid, broadcast::Sender<DeployLogChunk>>>>,
    pub pending_actions: Arc<RwLock<HashMap<Uuid, oneshot::Sender<ContainerActionResponse>>>>,
    pub pending_prunes: Arc<RwLock<HashMap<Uuid, oneshot::Sender<DockerPruneResponse>>>>,
    pub pending_proxy_controls: Arc<RwLock<HashMap<Uuid, oneshot::Sender<ProxyControlResponse>>>>,
    pub pending_fan_controls: Arc<RwLock<HashMap<Uuid, oneshot::Sender<FanControlResponse>>>>,
    pub pending_tailscale_controls:
        Arc<RwLock<HashMap<Uuid, oneshot::Sender<TailscaleControlResponse>>>>,
    pub pending_sidecars: Arc<RwLock<HashMap<Uuid, oneshot::Sender<AppTailscaleSidecarResponse>>>>,
    pub pending_host_containers: Arc<RwLock<HashMap<Uuid, oneshot::Sender<HostContainersResponse>>>>,
    pub pending_host_listening_ports:
        Arc<RwLock<HashMap<Uuid, oneshot::Sender<HostListeningPortsResponse>>>>,
    pub node_port_scan_cache: Arc<RwLock<HashMap<Uuid, CachedNodePortScan>>>,
    pub pending_host_container_controls:
        Arc<RwLock<HashMap<Uuid, oneshot::Sender<HostContainerControlResponse>>>>,
    pub pending_exec_tasks: Arc<RwLock<HashMap<Uuid, oneshot::Sender<ExecTaskResponse>>>>,
    pub pending_agent_updates: Arc<RwLock<HashMap<Uuid, oneshot::Sender<AgentUpdateResponse>>>>,
    pub pending_reconciles: Arc<RwLock<HashMap<Uuid, oneshot::Sender<ReconcileRoutesResult>>>>,
    pub route_reconcile_state: Arc<RwLock<HashMap<Uuid, RouteReconcileState>>>,
    pub terminal_sessions: Arc<RwLock<HashMap<Uuid, mpsc::UnboundedSender<TerminalRelayMessage>>>>,
    pub terminal_tickets: Arc<RwLock<HashMap<String, TerminalTicket>>>,
    pub pending_github_manifests: Arc<RwLock<HashMap<String, PendingManifestState>>>,
    pub event_tx: broadcast::Sender<LiveEvent>,
}

impl AppState {
    pub fn new(config: ServerConfig, repo: Repository) -> Self {
        let secrets = SecretBox::from_master_key(&config.master_key);
        let ops = OpsStore::from_pool(repo.pg_pool());
        let team = TeamStore::from_pool(repo.pg_pool());
        let github = GitHubStore::from_pool(repo.pg_pool());
        let domains = DomainStore::from_pool(repo.pg_pool());
        let sidecars = TailscaleSidecarStore::from_pool(repo.pg_pool());
        let updates = UpdateStore::from_pool(repo.pg_pool());
        let phase5 = Phase5Store::from_pool(repo.pg_pool());
        let oauth = OAuthStore::from_pool(repo.pg_pool());
        let (event_tx, _) = broadcast::channel(1024);
        Self {
            config: Arc::new(config),
            repo,
            ops,
            team,
            github,
            domains,
            sidecars,
            updates,
            phase5,
            oauth,
            secrets,
            nodes: Arc::new(RwLock::new(HashMap::new())),
            bootstrap_nodes: Arc::new(RwLock::new(std::collections::HashSet::new())),
            agent_channels: Arc::new(RwLock::new(HashMap::new())),
            agent_conn_ids: Arc::new(RwLock::new(HashMap::new())),
            log_streams: Arc::new(RwLock::new(HashMap::new())),
            pending_actions: Arc::new(RwLock::new(HashMap::new())),
            pending_prunes: Arc::new(RwLock::new(HashMap::new())),
            pending_proxy_controls: Arc::new(RwLock::new(HashMap::new())),
            pending_fan_controls: Arc::new(RwLock::new(HashMap::new())),
            pending_tailscale_controls: Arc::new(RwLock::new(HashMap::new())),
            pending_sidecars: Arc::new(RwLock::new(HashMap::new())),
            pending_host_containers: Arc::new(RwLock::new(HashMap::new())),
            pending_host_listening_ports: Arc::new(RwLock::new(HashMap::new())),
            node_port_scan_cache: Arc::new(RwLock::new(HashMap::new())),
            pending_host_container_controls: Arc::new(RwLock::new(HashMap::new())),
            pending_exec_tasks: Arc::new(RwLock::new(HashMap::new())),
            pending_agent_updates: Arc::new(RwLock::new(HashMap::new())),
            pending_reconciles: Arc::new(RwLock::new(HashMap::new())),
            route_reconcile_state: Arc::new(RwLock::new(HashMap::new())),
            terminal_sessions: Arc::new(RwLock::new(HashMap::new())),
            terminal_tickets: Arc::new(RwLock::new(HashMap::new())),
            pending_github_manifests: Arc::new(RwLock::new(HashMap::new())),
            event_tx,
        }
    }

    pub fn emit_event(
        &self,
        topic: &str,
        workspace_id: Option<Uuid>,
        node_id: Option<Uuid>,
        resource_id: Option<Uuid>,
    ) {
        let _ = self.event_tx.send(LiveEvent {
            topic: topic.into(),
            workspace_id,
            node_id,
            resource_id,
            at: Utc::now(),
        });
    }

    pub async fn emit_node_event(&self, topic: &str, node_id: Uuid, resource_id: Option<Uuid>) {
        let workspace_id = self.repo.node_workspace_id(node_id).await.ok().flatten();
        self.emit_event(topic, workspace_id, Some(node_id), resource_id);
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<LiveEvent> {
        self.event_tx.subscribe()
    }

    pub async fn register_node(
        &self,
        hello: AgentHello,
        tx: mpsc::UnboundedSender<ServerMessage>,
    ) -> Uuid {
        let now = Utc::now();
        let conn_id = Uuid::new_v4();
        let node_id = hello.node_id;
        let hostname = hello.hostname.clone();
        let agent_version = hello.agent_version.clone();
        let os = hello.os.clone();
        let arch = hello.arch.clone();

        {
            let mut channels = self.agent_channels.write().await;
            let mut conn_ids = self.agent_conn_ids.write().await;
            let mut nodes = self.nodes.write().await;
            channels.insert(node_id, tx);
            conn_ids.insert(node_id, conn_id);
            nodes.insert(
                node_id,
                NodeSnapshot {
                    node_id,
                    node_name: hello.node_name,
                    hostname: hello.hostname,
                    status: NodeStatus::Online,
                    agent_version: hello.agent_version,
                    os: hello.os,
                    arch: hello.arch,
                    runtime_mode: hello.runtime_mode,
                    capabilities: hello.capabilities,
                    metrics: None,
                    connected_at: now,
                    last_heartbeat_at: Some(now),
                },
            );
        }

        if self.agent_conn_ids.read().await.get(&node_id).copied() == Some(conn_id) {
            let _ = self
                .repo
                .update_node_runtime_status(
                    node_id,
                    "online",
                    Some(&hostname),
                    Some(&agent_version),
                    Some(&os),
                    Some(&arch),
                )
                .await;
        }

        self.emit_node_event("nodes", node_id, Some(node_id)).await;
        conn_id
    }

    pub async fn mark_bootstrap_node(&self, node_id: Uuid, is_bootstrap: bool) {
        let mut set = self.bootstrap_nodes.write().await;
        if is_bootstrap {
            set.insert(node_id);
        } else {
            set.remove(&node_id);
        }
    }

    pub async fn is_bootstrap_node(&self, node_id: Uuid) -> bool {
        self.bootstrap_nodes.read().await.contains(&node_id)
    }

    pub async fn record_heartbeat(&self, node_id: Uuid, metrics: HostMetrics) {
        let _ = self
            .repo
            .update_node_runtime_status(node_id, "online", None, None, None, None)
            .await;
        let _ = self.ops.record_metric_sample(node_id, &metrics).await;

        let (node_name, node_changed) = {
            let mut nodes = self.nodes.write().await;
            if let Some(node) = nodes.get_mut(&node_id) {
                let was_online = node.status == NodeStatus::Online;
                let prev_ts = node
                    .metrics
                    .as_ref()
                    .and_then(|m| m.tailscale.as_ref())
                    .map(|ts| (ts.installed, ts.connected, ts.backend_state.clone()));
                let next_ts = metrics
                    .tailscale
                    .as_ref()
                    .map(|ts| (ts.installed, ts.connected, ts.backend_state.clone()));
                let changed = !was_online || prev_ts != next_ts;

                node.status = NodeStatus::Online;
                node.metrics = Some(metrics.clone());
                node.last_heartbeat_at = Some(Utc::now());
                (node.node_name.clone(), changed)
            } else {
                (node_id.to_string(), false)
            }
        };

        if node_changed {
            self.emit_node_event("nodes", node_id, Some(node_id)).await;
        }

        crate::phase3::evaluate_metrics_alerts(self, node_id, &node_name, &metrics).await;
    }

    pub async fn mark_node_offline(&self, node_id: Uuid, conn_id: Uuid) -> bool {
        {
            let mut channels = self.agent_channels.write().await;
            let mut conn_ids = self.agent_conn_ids.write().await;
            if conn_ids.get(&node_id).copied() != Some(conn_id) {
                return false;
            }
            channels.remove(&node_id);
            conn_ids.remove(&node_id);
            let mut nodes = self.nodes.write().await;
            if let Some(node) = nodes.get_mut(&node_id) {
                node.status = NodeStatus::Offline;
            }
        }

        if !self.agent_conn_ids.read().await.contains_key(&node_id) {
            let _ = self
                .repo
                .update_node_runtime_status(node_id, "offline", None, None, None, None)
                .await;
        }
        self.emit_node_event("nodes", node_id, Some(node_id)).await;
        true
    }

    /// Marks any online node whose last heartbeat is older than `max_age` as offline.
    pub async fn reap_stale_nodes(&self, max_age: Duration) -> Vec<Uuid> {
        let cutoff = Utc::now() - max_age;
        let stale: Vec<(Uuid, Uuid)> = {
            let conn_ids = self.agent_conn_ids.read().await;
            let nodes = self.nodes.read().await;
            nodes
                .values()
                .filter(|node| node.status == NodeStatus::Online)
                .filter(|node| {
                    let last_seen = node.last_heartbeat_at.unwrap_or(node.connected_at);
                    last_seen < cutoff
                })
                .filter_map(|node| conn_ids.get(&node.node_id).copied().map(|cid| (node.node_id, cid)))
                .collect()
        };

        let mut reaped = Vec::new();
        for (node_id, conn_id) in stale {
            if self.mark_node_offline(node_id, conn_id).await {
                reaped.push(node_id);
            }
        }
        reaped
    }

    pub async fn send_to_node(&self, node_id: Uuid, msg: ServerMessage) -> Result<(), String> {
        let channels = self.agent_channels.read().await;
        let Some(tx) = channels.get(&node_id) else {
            return Err("Target node is currently offline".into());
        };
        tx.send(msg)
            .map_err(|_| "Failed to enqueue message for target node".into())
    }

    pub async fn register_pending_action(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<ContainerActionResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_actions.write().await.insert(request_id, tx);
        rx
    }

    pub async fn register_pending_agent_update(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<AgentUpdateResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_agent_updates
            .write()
            .await
            .insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_agent_update(&self, resp: AgentUpdateResponse) {
        if let Some(tx) = self
            .pending_agent_updates
            .write()
            .await
            .remove(&resp.request_id)
        {
            let _ = tx.send(resp);
        }
    }

    pub async fn resolve_pending_action(&self, resp: ContainerActionResponse) {
        if let Some(tx) = self.pending_actions.write().await.remove(&resp.request_id) {
            let _ = tx.send(resp);
        }
    }

    pub async fn register_pending_prune(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<DockerPruneResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_prunes.write().await.insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_prune(&self, resp: DockerPruneResponse) {
        if let Some(tx) = self.pending_prunes.write().await.remove(&resp.request_id) {
            let _ = tx.send(resp);
        }
    }

    pub async fn register_pending_proxy_control(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<ProxyControlResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_proxy_controls
            .write()
            .await
            .insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_proxy_control(&self, resp: ProxyControlResponse) {
        if let Some(tx) = self
            .pending_proxy_controls
            .write()
            .await
            .remove(&resp.request_id)
        {
            let _ = tx.send(resp);
        }
    }

    pub async fn register_pending_fan_control(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<FanControlResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_fan_controls
            .write()
            .await
            .insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_fan_control(&self, resp: FanControlResponse) {
        if let Some(tx) = self
            .pending_fan_controls
            .write()
            .await
            .remove(&resp.request_id)
        {
            let _ = tx.send(resp);
        }
    }

    pub async fn register_pending_exec_task(
        &self,
        run_id: Uuid,
    ) -> oneshot::Receiver<ExecTaskResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_exec_tasks.write().await.insert(run_id, tx);
        rx
    }

    /// Resolves a waiting one-shot exec request. Returns `Some(resp)` if no waiter existed (e.g. cron job).
    pub async fn resolve_pending_exec_task(
        &self,
        resp: ExecTaskResponse,
    ) -> Option<ExecTaskResponse> {
        if let Some(tx) = self.pending_exec_tasks.write().await.remove(&resp.run_id) {
            let _ = tx.send(resp);
            None
        } else {
            Some(resp)
        }
    }

    pub async fn register_pending_tailscale_control(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<TailscaleControlResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_tailscale_controls
            .write()
            .await
            .insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_tailscale_control(&self, resp: TailscaleControlResponse) {
        if let Some(tx) = self
            .pending_tailscale_controls
            .write()
            .await
            .remove(&resp.request_id)
        {
            let _ = tx.send(resp);
        }
    }

    pub async fn register_pending_sidecar(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<AppTailscaleSidecarResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_sidecars
            .write()
            .await
            .insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_sidecar(&self, resp: AppTailscaleSidecarResponse) {
        if let Some(tx) = self
            .pending_sidecars
            .write()
            .await
            .remove(&resp.request_id)
        {
            let _ = tx.send(resp);
        }
    }

    pub async fn register_pending_host_containers(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<HostContainersResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_host_containers
            .write()
            .await
            .insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_host_containers(&self, resp: HostContainersResponse) {
        if let Some(tx) = self
            .pending_host_containers
            .write()
            .await
            .remove(&resp.request_id)
        {
            let _ = tx.send(resp);
        }
    }

    pub async fn register_pending_host_listening_ports(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<HostListeningPortsResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_host_listening_ports
            .write()
            .await
            .insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_host_listening_ports(&self, resp: HostListeningPortsResponse) {
        if let Some(tx) = self
            .pending_host_listening_ports
            .write()
            .await
            .remove(&resp.request_id)
        {
            let _ = tx.send(resp);
        }
    }

    pub async fn update_node_port_scan_cache(
        &self,
        node_id: Uuid,
        containers: Option<Vec<HostContainerInfo>>,
        listening_ports: Option<Vec<HostListeningPort>>,
    ) {
        let mut cache = self.node_port_scan_cache.write().await;
        let entry = cache.entry(node_id).or_default();
        if let Some(c) = containers {
            entry.containers = c;
        }
        if let Some(p) = listening_ports {
            entry.listening_ports = p;
        }
        entry.scanned_at = Some(Utc::now());
    }

    pub async fn get_node_port_scan_cache(&self, node_id: Uuid) -> Option<CachedNodePortScan> {
        self.node_port_scan_cache.read().await.get(&node_id).cloned()
    }

    pub async fn register_pending_host_container_control(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<HostContainerControlResponse> {
        let (tx, rx) = oneshot::channel();
        self.pending_host_container_controls
            .write()
            .await
            .insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_host_container_control(
        &self,
        resp: HostContainerControlResponse,
    ) {
        if let Some(tx) = self
            .pending_host_container_controls
            .write()
            .await
            .remove(&resp.request_id)
        {
            let _ = tx.send(resp);
        }
    }

    pub async fn set_node_tailscale_status(&self, node_id: Uuid, status: TailscaleStatus) {
        let changed = {
            if let Some(node) = self.nodes.write().await.get_mut(&node_id) {
                if let Some(metrics) = node.metrics.as_mut() {
                    let prev = metrics.tailscale.as_ref();
                    let is_changed = prev != Some(&status);
                    metrics.tailscale = Some(status);
                    is_changed
                } else {
                    false
                }
            } else {
                false
            }
        };
        if changed {
            self.emit_node_event("nodes", node_id, Some(node_id)).await;
        }
    }

    pub async fn record_reconcile_outcome(&self, route_ids: &[Uuid], res: &ReconcileRoutesResult) {
        let now = Utc::now();
        let mut map = self.route_reconcile_state.write().await;
        for id in route_ids {
            if let Some(err) = res.route_errors.get(id) {
                map.insert(
                    *id,
                    RouteReconcileState {
                        status: "error".into(),
                        error: Some(err.clone()),
                        updated_at: now,
                    },
                );
            } else if res.success || !res.route_errors.is_empty() {
                map.insert(
                    *id,
                    RouteReconcileState {
                        status: "active".into(),
                        error: None,
                        updated_at: now,
                    },
                );
            } else {
                map.insert(
                    *id,
                    RouteReconcileState {
                        status: "error".into(),
                        error: res.error.clone(),
                        updated_at: now,
                    },
                );
            }
        }
        for (id, err) in &res.route_errors {
            map.insert(
                *id,
                RouteReconcileState {
                    status: "error".into(),
                    error: Some(err.clone()),
                    updated_at: now,
                },
            );
        }
        drop(map);
        if !route_ids.is_empty() || !res.route_errors.is_empty() {
            self.emit_event("routes", None, None, None);
        }
    }

    pub async fn clear_route_reconcile_state(&self, route_id: Uuid) {
        if self.route_reconcile_state.write().await.remove(&route_id).is_some() {
            self.emit_event("routes", None, None, Some(route_id));
        }
    }

    pub async fn get_route_reconcile_state(&self, route_id: Uuid) -> Option<RouteReconcileState> {
        self.route_reconcile_state
            .read()
            .await
            .get(&route_id)
            .cloned()
    }

    pub async fn register_pending_reconcile(
        &self,
        request_id: Uuid,
    ) -> oneshot::Receiver<ReconcileRoutesResult> {
        let (tx, rx) = oneshot::channel();
        self.pending_reconciles.write().await.insert(request_id, tx);
        rx
    }

    pub async fn resolve_pending_reconcile(&self, res: ReconcileRoutesResult) {
        if let Some(req_id) = res.request_id {
            if let Some(tx) = self.pending_reconciles.write().await.remove(&req_id) {
                let _ = tx.send(res);
            }
        }
    }

    pub async fn set_node_caddy_capability(&self, node_id: Uuid, available: bool) {
        let changed = {
            if let Some(node) = self.nodes.write().await.get_mut(&node_id) {
                let prev = node.capabilities.caddy;
                node.capabilities.caddy = available;
                prev != available
            } else {
                false
            }
        };
        if changed {
            self.emit_node_event("nodes", node_id, Some(node_id)).await;
        }
    }

    pub async fn create_terminal_ticket(
        &self,
        token: String,
        workspace_id: Uuid,
        application_id: Uuid,
        node_id: Uuid,
        container_name: String,
    ) {
        let mut tickets = self.terminal_tickets.write().await;
        let now = Utc::now();
        tickets.retain(|_, v| v.expires_at > now);
        tickets.insert(
            token,
            TerminalTicket {
                workspace_id,
                application_id,
                node_id,
                container_name,
                expires_at: now + Duration::seconds(60),
            },
        );
    }

    pub async fn consume_terminal_ticket(&self, token: &str) -> Option<TerminalTicket> {
        let ticket = self.terminal_tickets.write().await.remove(token)?;
        if ticket.expires_at > Utc::now() {
            Some(ticket)
        } else {
            None
        }
    }

    pub async fn register_terminal_session(
        &self,
        session_id: Uuid,
    ) -> mpsc::UnboundedReceiver<TerminalRelayMessage> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.terminal_sessions.write().await.insert(session_id, tx);
        rx
    }

    pub async fn relay_terminal_message(&self, session_id: Uuid, msg: TerminalRelayMessage) {
        let closed = matches!(msg, TerminalRelayMessage::Closed { .. });
        let tx = {
            let mut map = self.terminal_sessions.write().await;
            if closed {
                map.remove(&session_id)
            } else {
                map.get(&session_id).cloned()
            }
        };
        if let Some(tx) = tx {
            let _ = tx.send(msg);
        }
    }

    pub async fn remove_terminal_session(&self, session_id: Uuid) {
        self.terminal_sessions.write().await.remove(&session_id);
    }

    pub async fn publish_deploy_log(&self, chunk: DeployLogChunk) {
        let deployment_id = chunk.deployment_id;
        let _ = self
            .repo
            .append_deployment_log(crate::models::DeploymentLogRecord {
                deployment_id,
                sequence: chunk.sequence,
                stream: chunk.stream,
                line: chunk.line.clone(),
                timestamp: chunk.timestamp,
            })
            .await;

        let tx = {
            let mut map = self.log_streams.write().await;
            map.entry(deployment_id)
                .or_insert_with(|| broadcast::channel(512).0)
                .clone()
        };
        let _ = tx.send(chunk);
    }

    pub async fn subscribe_deploy_logs(
        &self,
        deployment_id: Uuid,
    ) -> broadcast::Receiver<DeployLogChunk> {
        let mut map = self.log_streams.write().await;
        map.entry(deployment_id)
            .or_insert_with(|| broadcast::channel(512).0)
            .subscribe()
    }

    pub async fn list_nodes(&self) -> Vec<NodeSnapshot> {
        let nodes = self.nodes.read().await;
        let mut list: Vec<NodeSnapshot> = nodes.values().cloned().collect();
        list.sort_by(|a, b| a.node_name.cmp(&b.node_name));
        list
    }

    pub async fn online_node_count(&self) -> usize {
        let nodes = self.nodes.read().await;
        nodes
            .values()
            .filter(|n| n.status == NodeStatus::Online)
            .count()
    }

    pub async fn record_audit(
        &self,
        workspace_id: Uuid,
        actor_user_id: Option<Uuid>,
        action: &str,
        target_type: &str,
        target_id: String,
        metadata: serde_json::Value,
    ) {
        let _ = self
            .team
            .write_audit_log(AuditLogRecord {
                id: Uuid::new_v4(),
                workspace_id,
                actor_user_id,
                action: action.into(),
                target_type: target_type.into(),
                target_id,
                metadata,
                created_at: Utc::now(),
            })
            .await;
    }
}

pub fn spawn_heartbeat_reaper(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(10));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let max_age = Duration::seconds(30);
        loop {
            ticker.tick().await;
            let reaped = state.reap_stale_nodes(max_age).await;
            for node_id in reaped {
                tracing::warn!(node_id = %node_id, "Marked stale node offline after missed heartbeats");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use upberth_protocol::{HeartbeatAck, PROTOCOL_VERSION};

    fn sample_hello(node_id: Uuid) -> AgentHello {
        AgentHello {
            protocol_version: PROTOCOL_VERSION,
            node_id,
            node_name: "nxdus-01".into(),
            hostname: "nxdus-01".into(),
            agent_version: env!("CARGO_PKG_VERSION").into(),
            os: "linux".into(),
            arch: "x86_64".into(),
            runtime_mode: Some("binary".into()),
            capabilities: NodeCapabilities::default(),
        }
    }

    #[tokio::test]
    async fn stale_disconnect_does_not_evict_newer_agent_channel() {
        let state = AppState::new(ServerConfig::test_default(), Repository::in_memory());
        let node_id = Uuid::new_v4();
        let (tx1, _rx1) = mpsc::unbounded_channel();
        let (tx2, mut rx2) = mpsc::unbounded_channel();

        let conn1 = state.register_node(sample_hello(node_id), tx1).await;
        let conn2 = state.register_node(sample_hello(node_id), tx2).await;
        assert_ne!(conn1, conn2);

        // Old socket closing after the new socket registered must not mark offline or drop tx2.
        assert!(!state.mark_node_offline(node_id, conn1).await);
        assert_eq!(
            state.nodes.read().await.get(&node_id).unwrap().status,
            NodeStatus::Online
        );
        state
            .send_to_node(
                node_id,
                ServerMessage::HeartbeatAck(HeartbeatAck {
                    received_at: Utc::now(),
                }),
            )
            .await
            .expect("newer channel must remain reachable after stale disconnect");
        assert!(matches!(
            rx2.try_recv(),
            Ok(ServerMessage::HeartbeatAck(_))
        ));

        // Active socket closing must remove the channel and mark the node offline.
        assert!(state.mark_node_offline(node_id, conn2).await);
        assert_eq!(
            state.nodes.read().await.get(&node_id).unwrap().status,
            NodeStatus::Offline
        );
        assert_eq!(
            state
                .send_to_node(
                    node_id,
                    ServerMessage::HeartbeatAck(HeartbeatAck {
                        received_at: Utc::now(),
                    }),
                )
                .await
                .unwrap_err(),
            "Target node is currently offline"
        );
    }

    #[tokio::test]
    async fn reap_stale_nodes_marks_node_offline_and_emits_event() {
        let state = AppState::new(ServerConfig::test_default(), Repository::in_memory());
        let mut rx = state.subscribe_events();
        let node_id = Uuid::new_v4();
        let (tx, _rx_agent) = mpsc::unbounded_channel();

        let _conn = state.register_node(sample_hello(node_id), tx).await;
        let ev = rx.try_recv().expect("register_node must emit nodes event");
        assert_eq!(ev.topic, "nodes");
        assert_eq!(ev.node_id, Some(node_id));

        // Fresh node must not be reaped.
        assert!(state.reap_stale_nodes(Duration::seconds(30)).await.is_empty());

        // Age heartbeat past threshold.
        if let Some(node) = state.nodes.write().await.get_mut(&node_id) {
            node.last_heartbeat_at = Some(Utc::now() - Duration::seconds(45));
        }

        let reaped = state.reap_stale_nodes(Duration::seconds(30)).await;
        assert_eq!(reaped, vec![node_id]);
        assert_eq!(
            state.nodes.read().await.get(&node_id).unwrap().status,
            NodeStatus::Offline
        );

        let ev = rx.try_recv().expect("reaper must emit nodes offline event");
        assert_eq!(ev.topic, "nodes");
        assert_eq!(ev.node_id, Some(node_id));
    }
}
