use std::{collections::HashMap, process::Stdio, sync::Arc};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::{mpsc, RwLock},
};
use upberth_protocol::{
    AgentMessage, TerminalClosedEvent, TerminalOpenCommand, TerminalOutputEvent,
};
use uuid::Uuid;

#[derive(Clone, Default)]
pub struct TerminalManager {
    sessions: Arc<RwLock<HashMap<Uuid, mpsc::UnboundedSender<String>>>>,
}

impl TerminalManager {
    pub async fn open(
        &self,
        cmd: TerminalOpenCommand,
        agent_tx: mpsc::UnboundedSender<AgentMessage>,
    ) {
        let session_id = cmd.session_id;
        let mut child = match Command::new("docker")
            .args(["exec", "-i", &cmd.container_name, &cmd.shell])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                let _ = agent_tx.send(AgentMessage::TerminalClosed(TerminalClosedEvent {
                    session_id,
                    exit_code: None,
                    reason: Some(format!("Failed to start docker exec: {err}")),
                }));
                return;
            }
        };

        let (in_tx, mut in_rx) = mpsc::unbounded_channel::<String>();
        self.sessions.write().await.insert(session_id, in_tx);

        let mut stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let sessions_ref = self.sessions.clone();
        tokio::spawn(async move {
            let stdin_task = tokio::spawn(async move {
                if let Some(ref mut writer) = stdin {
                    while let Some(chunk) = in_rx.recv().await {
                        if writer.write_all(chunk.as_bytes()).await.is_err() {
                            break;
                        }
                        let _ = writer.flush().await;
                    }
                }
            });

            let tx_out = agent_tx.clone();
            let stdout_task = tokio::spawn(async move {
                if let Some(mut reader) = stdout {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = reader.read(&mut buf).await {
                        if n == 0 {
                            break;
                        }
                        let text = String::from_utf8_lossy(&buf[..n]).to_string();
                        if tx_out
                            .send(AgentMessage::TerminalOutput(TerminalOutputEvent {
                                session_id,
                                data: text,
                            }))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            });

            let tx_err = agent_tx.clone();
            let stderr_task = tokio::spawn(async move {
                if let Some(mut reader) = stderr {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = reader.read(&mut buf).await {
                        if n == 0 {
                            break;
                        }
                        let text = String::from_utf8_lossy(&buf[..n]).to_string();
                        if tx_err
                            .send(AgentMessage::TerminalOutput(TerminalOutputEvent {
                                session_id,
                                data: text,
                            }))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            });

            let exit_code = child.wait().await.ok().and_then(|s| s.code());
            stdin_task.abort();
            let _ = stdout_task.await;
            let _ = stderr_task.await;
            sessions_ref.write().await.remove(&session_id);

            let _ = agent_tx.send(AgentMessage::TerminalClosed(TerminalClosedEvent {
                session_id,
                exit_code,
                reason: None,
            }));
        });
    }

    pub async fn write_input(&self, session_id: Uuid, data: String) {
        if let Some(tx) = self.sessions.read().await.get(&session_id) {
            let _ = tx.send(data);
        }
    }

    pub async fn close(&self, session_id: Uuid) {
        self.sessions.write().await.remove(&session_id);
    }
}
