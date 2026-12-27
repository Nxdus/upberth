use std::{collections::BTreeSet, process::Stdio, time::Duration};

use serde::Deserialize;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::mpsc,
    time::Instant,
};
use tracing::{debug, warn};
use upberth_protocol::{AgentMessage, ContainerStateSnapshot, ContainerStatesSnapshot};
use uuid::Uuid;

const INSPECT_STATE_FORMAT: &str = concat!(
    "{\"Name\":{{json .Name}},",
    "\"Status\":{{json .State.Status}},",
    "\"Health\":{{if .State.Health}}{{json .State.Health.Status}}{{else}}null{{end}},",
    "\"ExitCode\":{{json .State.ExitCode}},",
    "\"OOMKilled\":{{json .State.OOMKilled}}}",
);

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(300);

#[derive(Debug, Deserialize)]
struct DockerInspectStateLine {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Status")]
    status: String,
    #[serde(rename = "Health")]
    health: Option<String>,
    #[serde(rename = "ExitCode")]
    exit_code: Option<i32>,
    #[serde(rename = "OOMKilled")]
    oom_killed: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct DockerEventLine {
    #[serde(rename = "Action")]
    action: Option<String>,
    #[serde(rename = "id")]
    id: Option<String>,
    #[serde(rename = "Actor")]
    actor: Option<DockerEventActor>,
}

#[derive(Debug, Deserialize)]
struct DockerEventActor {
    #[serde(rename = "ID")]
    id: Option<String>,
    #[serde(rename = "Attributes")]
    attributes: Option<std::collections::BTreeMap<String, String>>,
}

fn is_relevant_docker_event_action(action: &str) -> bool {
    let lower = action.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "start" | "stop" | "die" | "kill" | "oom" | "pause" | "unpause" | "restart" | "create" | "destroy" | "rename"
    ) || lower.starts_with("health_status")
}

fn parse_inspect_line(line: &str) -> Option<ContainerStateSnapshot> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed: DockerInspectStateLine = serde_json::from_str(trimmed).ok()?;
    let container_name = parsed.name.trim_start_matches('/').to_string();
    if container_name.is_empty() {
        return None;
    }
    Some(ContainerStateSnapshot {
        container_name,
        status: parsed.status,
        health: parsed.health,
        exit_code: parsed.exit_code,
        oom_killed: parsed.oom_killed.unwrap_or(false),
    })
}

fn parse_event_line(line: &str) -> Option<(String, Option<String>)> {
    let parsed: DockerEventLine = serde_json::from_str(line.trim()).ok()?;
    let action = parsed.action?;
    if !is_relevant_docker_event_action(&action) {
        return None;
    }
    let target = parsed
        .actor
        .as_ref()
        .and_then(|a| a.attributes.as_ref())
        .and_then(|attrs| attrs.get("name"))
        .cloned()
        .filter(|s| !s.is_empty())
        .or_else(|| parsed.id.filter(|s| !s.is_empty()))
        .or_else(|| {
            parsed
                .actor
                .and_then(|a| a.id)
                .filter(|s| !s.is_empty())
        });
    Some((action.trim().to_ascii_lowercase(), target))
}

async fn list_all_container_names() -> Result<Vec<String>, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        Command::new("docker")
            .args(["ps", "-a", "--format", "{{.Names}}"])
            .output(),
    )
    .await
    .map_err(|_| "docker ps timed out".to_string())?
    .map_err(|e| format!("failed to run docker ps: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("docker ps failed: {}", stderr.trim()));
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| l.trim().trim_start_matches('/').to_string())
        .filter(|l| !l.is_empty())
        .collect())
}

async fn inspect_containers(targets: Option<&[String]>) -> Result<Vec<ContainerStateSnapshot>, String> {
    let owned_targets;
    let list: &[String] = match targets {
        Some(t) => t,
        None => {
            owned_targets = list_all_container_names().await?;
            &owned_targets
        }
    };
    if list.is_empty() {
        return Ok(Vec::new());
    }

    let mut snapshots = Vec::new();
    for chunk in list.chunks(64) {
        let mut cmd = Command::new("docker");
        cmd.arg("inspect").arg("--format").arg(INSPECT_STATE_FORMAT);
        for name in chunk {
            cmd.arg(name);
        }
        let output = tokio::time::timeout(Duration::from_secs(15), cmd.output())
            .await
            .map_err(|_| "docker inspect timed out".to_string())?
            .map_err(|e| format!("failed to run docker inspect: {e}"))?;

        // Ignore non-zero exit if some container vanished between event and inspect;
        // still parse every valid line printed on stdout.
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if let Some(snap) = parse_inspect_line(line) {
                snapshots.push(snap);
            }
        }
    }
    Ok(snapshots)
}

async fn send_snapshot(
    node_id: Uuid,
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    targets: Option<&[String]>,
    full_snapshot: bool,
) -> bool {
    match inspect_containers(targets).await {
        Ok(containers) => out_tx
            .send(AgentMessage::ContainerStatesSnapshot(
                ContainerStatesSnapshot {
                    node_id,
                    full_snapshot,
                    containers,
                },
            ))
            .is_ok(),
        Err(err) => {
            debug!(error = %err, "Container state snapshot skipped");
            !out_tx.is_closed()
        }
    }
}

/// Spawns a background Docker container event watcher bound to a single agent WS session.
/// Exits automatically when `out_tx` is dropped/closed.
pub fn spawn_container_watcher(
    node_id: Uuid,
    out_tx: mpsc::UnboundedSender<AgentMessage>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut backoff_secs = 2u64;

        loop {
            if out_tx.is_closed() {
                break;
            }

            // Always reconcile full state on session connect / watcher restart.
            if !send_snapshot(node_id, &out_tx, None, true).await {
                break;
            }

            let mut child = match Command::new("docker")
                .args(["events", "--filter", "type=container", "--format", "{{json .}}"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
            {
                Ok(child) => {
                    backoff_secs = 2;
                    child
                }
                Err(err) => {
                    debug!(error = %err, retry_in_secs = backoff_secs, "docker events unavailable; retrying");
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                        _ = out_tx.closed() => break,
                    }
                    backoff_secs = (backoff_secs * 2).min(30);
                    continue;
                }
            };

            let Some(stdout) = child.stdout.take() else {
                let _ = child.kill().await;
                break;
            };
            let mut lines = BufReader::new(stdout).lines();
            let mut dirty_targets = BTreeSet::<String>::new();
            let mut needs_full = false;
            let mut flush_deadline: Option<Instant> = None;

            loop {
                tokio::select! {
                    _ = out_tx.closed() => {
                        let _ = child.kill().await;
                        return;
                    }
                    line_res = lines.next_line() => {
                        match line_res {
                            Ok(Some(line)) => {
                                if let Some((action, target)) = parse_event_line(&line) {
                                    if matches!(action.as_str(), "destroy" | "rename") {
                                        needs_full = true;
                                    } else if let Some(t) = target {
                                        dirty_targets.insert(t);
                                        if dirty_targets.len() > 10 {
                                            needs_full = true;
                                        }
                                    } else {
                                        needs_full = true;
                                    }
                                    flush_deadline.get_or_insert_with(|| Instant::now() + DEBOUNCE_WINDOW);
                                }
                            }
                            Ok(None) => {
                                debug!("docker events stream ended");
                                break;
                            }
                            Err(err) => {
                                warn!(error = %err, "Error reading docker events stream");
                                break;
                            }
                        }
                    }
                    _ = async {
                        if let Some(deadline) = flush_deadline {
                            tokio::time::sleep_until(deadline).await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    } => {
                        let full = needs_full;
                        let targets_vec: Vec<String> = dirty_targets.iter().cloned().collect();
                        dirty_targets.clear();
                        needs_full = false;
                        flush_deadline = None;

                        let slice = if full { None } else { Some(targets_vec.as_slice()) };
                        if !send_snapshot(node_id, &out_tx, slice, full).await {
                            let _ = child.kill().await;
                            return;
                        }
                    }
                }
            }

            let _ = child.kill().await;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(backoff_secs)) => {}
                _ = out_tx.closed() => break,
            }
            backoff_secs = (backoff_secs * 2).min(30);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inspect_line_and_trims_leading_slash() {
        let line = r#"{"Name":"/upberth-svc-pg-1","Status":"running","Health":"unhealthy","ExitCode":0,"OOMKilled":false}"#;
        let snap = parse_inspect_line(line).expect("should parse inspect line");
        assert_eq!(snap.container_name, "upberth-svc-pg-1");
        assert_eq!(snap.status, "running");
        assert_eq!(snap.health.as_deref(), Some("unhealthy"));
        assert_eq!(snap.exit_code, Some(0));
        assert!(!snap.oom_killed);
    }

    #[test]
    fn parses_docker_event_line_and_filters_actions() {
        let health_event = r#"{"Action":"health_status: unhealthy","id":"abc","Actor":{"ID":"abc","Attributes":{"name":"langkrua-postgres"}}}"#;
        assert_eq!(
            parse_event_line(health_event),
            Some((
                "health_status: unhealthy".into(),
                Some("langkrua-postgres".into())
            ))
        );

        let die_event = r#"{"Action":"die","id":"abc","Actor":{"ID":"abc","Attributes":{"name":"langkrua-seaweed"}}}"#;
        assert_eq!(
            parse_event_line(die_event),
            Some(("die".into(), Some("langkrua-seaweed".into())))
        );

        let exec_event = r#"{"Action":"exec_start: ls","id":"abc","Actor":{"ID":"abc","Attributes":{"name":"langkrua-postgres"}}}"#;
        assert_eq!(parse_event_line(exec_event), None);
    }
}
