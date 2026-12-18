use tokio::process::Command;
use upberth_protocol::{ContainerActionCommand, ContainerActionKind, ContainerActionResponse};

pub async fn run_container_action(cmd: ContainerActionCommand) -> ContainerActionResponse {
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
