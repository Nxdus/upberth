use tokio::process::Command;
use upberth_protocol::{ContainerActionCommand, ContainerActionKind, ContainerActionResponse};

pub async fn run_container_action(cmd: ContainerActionCommand) -> ContainerActionResponse {
    if cmd.action == ContainerActionKind::Logs {
        return fetch_container_logs(cmd).await;
    }

    let args: Vec<&str> = match cmd.action {
        ContainerActionKind::Restart => vec!["restart", &cmd.container_name],
        ContainerActionKind::Stop => vec!["stop", &cmd.container_name],
        ContainerActionKind::Start => vec!["start", &cmd.container_name],
        ContainerActionKind::Inspect => vec![
            "inspect",
            "--format",
            "{{json .State}}",
            &cmd.container_name,
        ],
        ContainerActionKind::Stats => vec![
            "stats",
            "--no-stream",
            "--format",
            "{{json .}}",
            "--",
            &cmd.container_name,
        ],
        ContainerActionKind::Logs => unreachable!(),
    };

    match Command::new("docker").args(&args).output().await {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if out.status.success() {
                ContainerActionResponse {
                    request_id: cmd.request_id,
                    success: true,
                    output: if stdout.is_empty() {
                        format!("Action {:?} completed for {}", cmd.action, cmd.container_name)
                    } else {
                        stdout
                    },
                    error: None,
                }
            } else {
                ContainerActionResponse {
                    request_id: cmd.request_id,
                    success: false,
                    output: stdout,
                    error: Some(if stderr.is_empty() {
                        format!("docker exited with {}", out.status)
                    } else {
                        stderr
                    }),
                }
            }
        }
        Err(err) => ContainerActionResponse {
            request_id: cmd.request_id,
            success: false,
            output: String::new(),
            error: Some(format!("Failed to execute docker: {err}")),
        },
    }
}

async fn fetch_container_logs(cmd: ContainerActionCommand) -> ContainerActionResponse {
    match Command::new("docker")
        .args(["logs", "--timestamps", "--tail", "200", &cmd.container_name])
        .output()
        .await
    {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let mut lines: Vec<&str> = stdout
                .lines()
                .chain(stderr.lines())
                .filter(|l| !l.trim().is_empty())
                .collect();
            // `--timestamps` prefixes each line with RFC3339 UTC timestamp, so lexicographic
            // sort merges stdout and stderr (e.g. Postgres logs) in chronological order.
            lines.sort_by(|a, b| {
                let ta = a.split_whitespace().next().unwrap_or("");
                let tb = b.split_whitespace().next().unwrap_or("");
                ta.cmp(tb)
            });
            ContainerActionResponse {
                request_id: cmd.request_id,
                success: true,
                output: lines.join("\n"),
                error: None,
            }
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            ContainerActionResponse {
                request_id: cmd.request_id,
                success: false,
                output: String::new(),
                error: Some(if stderr.is_empty() {
                    format!("docker logs exited with {}", out.status)
                } else {
                    stderr
                }),
            }
        }
        Err(err) => ContainerActionResponse {
            request_id: cmd.request_id,
            success: false,
            output: String::new(),
            error: Some(format!("Failed to execute docker logs: {err}")),
        },
    }
}
