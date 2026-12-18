use std::{collections::HashMap, sync::Arc};

use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio::sync::{broadcast, mpsc, RwLock};
use upberth_protocol::{
    AgentHello, DeployLogChunk, HostMetrics, NodeCapabilities, ServerMessage,
};
use uuid::Uuid;

use crate::{config::ServerConfig, crypto::SecretBox, repo::Repository};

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
    pub capabilities: NodeCapabilities,
    pub metrics: Option<HostMetrics>,
    pub connected_at: DateTime<Utc>,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<ServerConfig>,
    pub repo: Repository,
    pub secrets: SecretBox,
    pub nodes: Arc<RwLock<HashMap<Uuid, NodeSnapshot>>>,
    pub agent_channels: Arc<RwLock<HashMap<Uuid, mpsc::UnboundedSender<ServerMessage>>>>,
    pub log_streams: Arc<RwLock<HashMap<Uuid, broadcast::Sender<DeployLogChunk>>>>,
}

impl AppState {
    pub fn new(config: ServerConfig, repo: Repository) -> Self {
        let secrets = SecretBox::from_master_key(&config.master_key);
        Self {
            config: Arc::new(config),
            repo,
            secrets,
            nodes: Arc::new(RwLock::new(HashMap::new())),
            agent_channels: Arc::new(RwLock::new(HashMap::new())),
            log_streams: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn register_node(
        &self,
        hello: AgentHello,
        tx: mpsc::UnboundedSender<ServerMessage>,
    ) {
        let now = Utc::now();
        let _ = self
            .repo
            .update_node_runtime_status(
                hello.node_id,
                "online",
                Some(&hello.hostname),
                Some(&hello.agent_version),
                Some(&hello.os),
                Some(&hello.arch),
            )
            .await;

        self.agent_channels.write().await.insert(hello.node_id, tx);
        self.nodes.write().await.insert(
            hello.node_id,
            NodeSnapshot {
                node_id: hello.node_id,
                node_name: hello.node_name,
                hostname: hello.hostname,
                status: NodeStatus::Online,
                agent_version: hello.agent_version,
                os: hello.os,
                arch: hello.arch,
                capabilities: hello.capabilities,
                metrics: None,
                connected_at: now,
                last_heartbeat_at: Some(now),
            },
        );
    }

    pub async fn record_heartbeat(&self, node_id: Uuid, metrics: HostMetrics) {
        let _ = self
            .repo
            .update_node_runtime_status(node_id, "online", None, None, None, None)
            .await;

        let mut nodes = self.nodes.write().await;
        if let Some(node) = nodes.get_mut(&node_id) {
            node.status = NodeStatus::Online;
            node.metrics = Some(metrics);
            node.last_heartbeat_at = Some(Utc::now());
        }
    }

    pub async fn mark_node_offline(&self, node_id: Uuid) {
        self.agent_channels.write().await.remove(&node_id);
        let _ = self
            .repo
            .update_node_runtime_status(node_id, "offline", None, None, None, None)
            .await;
        let mut nodes = self.nodes.write().await;
        if let Some(node) = nodes.get_mut(&node_id) {
            node.status = NodeStatus::Offline;
        }
    }

    pub async fn send_to_node(&self, node_id: Uuid, msg: ServerMessage) -> Result<(), String> {
        let channels = self.agent_channels.read().await;
        let Some(tx) = channels.get(&node_id) else {
            return Err("Target node is currently offline".into());
        };
        tx.send(msg)
            .map_err(|_| "Failed to enqueue message for target node".into())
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
}
