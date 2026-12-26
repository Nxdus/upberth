# Upberth agent deployer

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/crates/upberth-agent/src/deployer.rs
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** crates/upberth-agent/src/deployer.rs

```rust
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use chrono::Utc;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    sync::mpsc,
};
use upberth_protocol::{
    AgentMessage, BuildStrategy, CaddyRouteSpec, DeployCommand, DeployLogChunk, DeployStatusUpdate,
    DeploymentPhase, LogStream,
};
use uuid::Uuid;

use crate::caddy::reconcile_routes;

pub fn spawn_deployment(
    cmd: DeployCommand,
    data_dir: PathBuf,
    caddy_admin_url: String,
    out_tx: mpsc::UnboundedSender<AgentMessage>,
) {
    tokio::spawn(async move {
        let deployment_id = cmd.deployment_id;
        let seq = Arc::new(AtomicU64::new(10));

        emit_status(
            &out_tx,
            deployment_id,
            DeploymentPhase::Building,
            Some("Starting deployment pipeline".into()),
            None,
            None,
        );

        let result = run_pipeline(&cmd, &data_dir, &caddy_admin_url, &out_tx, &seq).await;
        match result {
            Ok((image_tag, container_name)) => {
                emit_status(
                    &out_tx,
                    deployment_id,
                    DeploymentPhase::Running,
                    Some("Deployment live and healthy".into()),
                    Some(image_tag),
                    container_name,
                );
            }
            Err(err) => {
                emit_log(
                    &out_tx,
                    deployment_id,
                    &seq,
                    LogStream::Stderr,
                    format!("Deployment failed: {err}"),
                );
                emit_status(
                    &out_tx,
                    deployment_id,
                    DeploymentPhase::Failed,
                    Some(err),
                    None,
                    None,
                );
            }
        }
    });
}

async fn run_pipeline(
    cmd: &DeployCommand,
    data_dir: &Path,
    caddy_admin_url: &str,
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    seq: &Arc<AtomicU64>,
) -> Result<(String, Option<String>), String> {
    let build_root = std::path::absolute(data_dir)
        .map_err(|e| format!("Failed to resolve agent data directory: {e}"))?
        .join("builds")
        .join(&cmd.app_slug)
        .join(cmd.deployment_id.to_string());
    std::fs::create_dir_all(&build_root)
        .map_err(|e| format!("Failed to create build workspace: {e}"))?;

    let env_file = build_root.join(".upberth.runtime.env");
    write_env_file(&env_file, &cmd.runtime_env)?;

    let short_id = &cmd.deployment_id.to_string()[..8];
    let preview_suffix = cmd
        .preview_pr_number
        .map(|n| format!("-pr{n}"))
        .unwrap_or_default();
    let result = match cmd.strategy {
        BuildStrategy::Dockerfile => {
            let repo_dir = clone_git_repo(cmd, &build_root, out_tx, seq).await?;
            let tag = format!("upberth/{}:{short_id}", cmd.app_slug);
            let dockerfile = cmd.dockerfile_path.as_deref().unwrap_or("Dockerfile");

            let mut args = vec![
                "build".to_string(),
                "-t".to_string(),
                tag.clone(),
                "-f".to_string(),
                dockerfile.to_string(),
            ];
            if cmd.no_cache {
                args.push("--no-cache".into());
            }
            for (k, v) in &cmd.build_env {
                args.push("--build-arg".into());
                args.push(format!("{k}={v}"));
            }
            args.push(".".into());

            run_streaming("docker", &args, Some(&repo_dir), cmd.deployment_id, out_tx, seq).await?;

            let container_name = format!("{}{preview_suffix}-{short_id}", cmd.app_slug);
            start_and_cutover_container(
                cmd,
                &tag,
                &container_name,
                &env_file,
                caddy_admin_url,
                out_tx,
                seq,
            )
            .await?;
            (tag, Some(container_name))
        }
        BuildStrategy::PrebuiltImage => {
            let image = cmd
                .image
                .as_deref()
                .ok_or_else(|| "Prebuilt image strategy requires `image`".to_string())?;
            if !image.starts_with("upberth/") {
                run_streaming(
                    "docker",
                    &["pull".into(), image.into()],
                    None,
                    cmd.deployment_id,
                    out_tx,
                    seq,
                )
                .await?;
            }

            let container_name = format!("{}{preview_suffix}-{short_id}", cmd.app_slug);
            start_and_cutover_container(
                cmd,
                image,
                &container_name,
                &env_file,
                caddy_admin_url,
                out_tx,
                seq,
            )
            .await?;
            (image.to_string(), Some(container_name))
        }
        BuildStrategy::Compose => {
            let repo_dir = clone_git_repo(cmd, &build_root, out_tx, seq).await?;
            let compose_file = cmd
                .compose_path
                .as_deref()
                .unwrap_or("docker-compose.yml");
            let project_name = cmd.compose_project.as_ref()
                .map(|project| project.name.clone())
                .unwrap_or_else(|| format!("{}{preview_suffix}", cmd.app_slug));

            let base_args = vec![
                "compose".to_string(),
                "-p".to_string(),
                project_name.clone(),
                "-f".to_string(),
                compose_file.to_string(),
                "--env-file".to_string(),
                env_file.to_string_lossy().to_string(),
            ];
            if cmd.no_cache {
                let mut build_args = base_args.clone();
                build_args.extend(["build".to_string(), "--no-cache".to_string()]);
                run_streaming(
                    "docker",
                    &build_args,
                    Some(&repo_dir),
                    cmd.deployment_id,
                    out_tx,
                    seq,
                )
                .await?;
            }
            let mut up_args = base_args;
            up_args.extend([
                "up".to_string(),
                "-d".to_string(),
                if cmd.no_cache {
                    "--no-build".to_string()
                } else {
                    "--build".to_string()
                },
                "--remove-orphans".to_string(),
            ]);
            run_streaming("docker", &up_args, Some(&repo_dir), cmd.deployment_id, out_tx, seq).await?;

            if !cmd.routes.is_empty() {
                emit_status(
                    out_tx,
                    cmd.deployment_id,
                    DeploymentPhase::Switching,
                    Some("Reconciling Caddy routes for Compose stack".into()),
                    None,
                    None,
                );
                let res = reconcile_routes(caddy_admin_url, &cmd.routes).await;
                if let Some(err) = res.error {
                    emit_log(
                        out_tx,
                        cmd.deployment_id,
                        seq,
                        LogStream::System,
                        format!("Caddy warning (stack is running): {err}"),
                    );
                }
            }
            (format!("compose:{project_name}"), None)
        }
    };

    Ok(result)
}

async fn clone_git_repo(
    cmd: &DeployCommand,
    build_root: &Path,
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    seq: &Arc<AtomicU64>,
) -> Result<PathBuf, String> {
    let git_url = cmd
        .git_url
        .as_deref()
        .ok_or_else(|| "Git repository URL is required for source builds".to_string())?;
    let branch = cmd.git_ref.as_deref().unwrap_or("main");
    let repo_dir = build_root.join("src");

    let args = vec![
        "clone".to_string(),
        "--depth".to_string(),
        "1".to_string(),
        "--branch".to_string(),
        branch.to_string(),
        git_url.to_string(),
        repo_dir.to_string_lossy().to_string(),
    ];

    let mut extra_env: Vec<(String, String)> = vec![("GIT_TERMINAL_PROMPT".into(), "0".into())];
    let mut redact: Vec<String> = Vec::new();
    if let Some(token) = cmd.git_token.as_deref().filter(|t| !t.trim().is_empty()) {
        let encoded = BASE64.encode(format!("x-access-token:{token}"));
        extra_env.push(("GIT_CONFIG_COUNT".into(), "1".into()));
        extra_env.push(("GIT_CONFIG_KEY_0".into(), "http.extraheader".into()));
        extra_env.push((
            "GIT_CONFIG_VALUE_0".into(),
            format!("AUTHORIZATION: basic {encoded}"),
        ));
        redact.push(token.to_string());
        redact.push(encoded);
        emit_log(
            out_tx,
            cmd.deployment_id,
            seq,
            LogStream::System,
            "Authenticating Git clone with linked GitHub credentials".into(),
        );
    }

    run_streaming_with_env(
        "git",
        &args,
        None,
        &extra_env,
        &redact,
        cmd.deployment_id,
        out_tx,
        seq,
    )
    .await?;
    Ok(repo_dir)
}

async fn start_and_cutover_container(
    cmd: &DeployCommand,
    image: &str,
    container_name: &str,
    env_file: &Path,
    caddy_admin_url: &str,
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    seq: &Arc<AtomicU64>,
) -> Result<(), String> {
    let label_app = format!("upberth.app={}", cmd.application_id);
    let port_spec = format!("127.0.0.1:0:{}", cmd.container_port);

    let run_args = vec![
        "run".to_string(),
        "-d".to_string(),
        "--restart".to_string(),
        "unless-stopped".to_string(),
        "--name".to_string(),
        container_name.to_string(),
        "--label".to_string(),
        label_app,
        "--env-file".to_string(),
        env_file.to_string_lossy().to_string(),
        "-p".to_string(),
        port_spec,
        image.to_string(),
    ];
    run_streaming("docker", &run_args, None, cmd.deployment_id, out_tx, seq).await?;

    let host_port = resolve_container_port(container_name, cmd.container_port).await?;
    emit_log(
        out_tx,
        cmd.deployment_id,
        seq,
        LogStream::System,
        format!("Container {container_name} bound to 127.0.0.1:{host_port}"),
    );

    if let Some(hc_path) = cmd.healthcheck_path.as_deref().filter(|p| !p.trim().is_empty()) {
        emit_status(
            out_tx,
            cmd.deployment_id,
            DeploymentPhase::Healthchecking,
            Some(format!("Checking http://127.0.0.1:{host_port}{hc_path}")),
            None,
            Some(container_name.to_string()),
        );
        wait_for_http_health(host_port, hc_path).await?;
        emit_log(
            out_tx,
            cmd.deployment_id,
            seq,
            LogStream::System,
            "Healthcheck passed (HTTP 2xx)".into(),
        );
    }

    if !cmd.routes.is_empty() {
        emit_status(
            out_tx,
            cmd.deployment_id,
            DeploymentPhase::Switching,
            Some("Updating Caddy upstream routes".into()),
            None,
            Some(container_name.to_string()),
        );
        let updated_routes: Vec<CaddyRouteSpec> = cmd
            .routes
            .iter()
            .cloned()
            .map(|mut r| {
                if r.upstream.starts_with("127.0.0.1:") && r.compose_target.is_none() {
                    r.upstream = format!("127.0.0.1:{host_port}");
                }
                r
            })
            .collect();
        let res = reconcile_routes(caddy_admin_url, &updated_routes).await;
        if let Some(err) = res.error {
            emit_log(
                out_tx,
                cmd.deployment_id,
                seq,
                LogStream::System,
                format!("Caddy warning (container is healthy): {err}"),
            );
        }
    }

    // Blue/Green graceful drain of previous container (retaining previous image for rollback)
    if let Some(prev_container) = cmd
        .previous_container_name
        .as_deref()
        .filter(|prev| *prev != container_name)
    {
        emit_log(
            out_tx,
            cmd.deployment_id,
            seq,
            LogStream::System,
            format!("Draining previous container {prev_container} (3s grace window)..."),
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
        let _ = Command::new("docker")
            .args(["stop", "-t", "10", prev_container])
            .output()
            .await;
        let _ = Command::new("docker")
            .args(["rm", prev_container])
            .output()
            .await;
        emit_log(
            out_tx,
            cmd.deployment_id,
            seq,
            LogStream::System,
            format!("Stopped previous container {prev_container}; image retained for rollback."),
        );
    }

    Ok(())
}

async fn resolve_container_port(container_name: &str, container_port: u16) -> Result<u16, String> {
    let output = Command::new("docker")
        .args(["port", container_name, &format!("{container_port}/tcp")])
        .output()
        .await
        .map_err(|e| format!("Failed to inspect container port: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "docker port failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let port_str = text
        .lines()
        .next()
        .and_then(|line| line.rsplit(':').next())
        .map(str::trim)
        .ok_or_else(|| "Unable to parse mapped host port".to_string())?;
    port_str
        .parse::<u16>()
        .map_err(|_| format!("Invalid mapped port: {port_str}"))
}

async fn wait_for_http_health(host_port: u16, path: &str) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|e| e.to_string())?;
    let normalized = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    let url = format!("http://127.0.0.1:{host_port}{normalized}");

    for _ in 0..15 {
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                return Ok(());
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    Err(format!("Healthcheck timed out for {url}"))
}

async fn run_streaming(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
    deployment_id: Uuid,
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    seq: &Arc<AtomicU64>,
) -> Result<(), String> {
    run_streaming_with_env(program, args, cwd, &[], &[], deployment_id, out_tx, seq).await
}

#[allow(clippy::too_many_arguments)]
async fn run_streaming_with_env(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
    extra_env: &[(String, String)],
    redact: &[String],
    deployment_id: Uuid,
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    seq: &Arc<AtomicU64>,
) -> Result<(), String> {
    emit_log(
        out_tx,
        deployment_id,
        seq,
        LogStream::System,
        format!("$ {program} {}", args.join(" ")),
    );

    let mut command = Command::new(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    for (k, v) in extra_env {
        command.env(k, v);
    }

    let mut child = command
        .spawn()
        .map_err(|e| format!("Failed to spawn `{program}`: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let tx_out = out_tx.clone();
    let seq_out = seq.clone();
    let redact_out = redact.to_vec();
    let stdout_task = tokio::spawn(async move {
        if let Some(stream) = stdout {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                emit_log(
                    &tx_out,
                    deployment_id,
                    &seq_out,
                    LogStream::Stdout,
                    redact_line(line, &redact_out),
                );
            }
        }
    });

    let tx_err = out_tx.clone();
    let seq_err = seq.clone();
    let redact_err = redact.to_vec();
    let stderr_task = tokio::spawn(async move {
        if let Some(stream) = stderr {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                emit_log(
                    &tx_err,
                    deployment_id,
                    &seq_err,
                    LogStream::Stderr,
                    redact_line(line, &redact_err),
                );
            }
        }
    });

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Failed waiting for `{program}`: {e}"))?;
    let _ = stdout_task.await;
    let _ = stderr_task.await;

    if !status.success() {
        return Err(format!("`{program}` exited with status {status}"));
    }
    Ok(())
}

fn redact_line(mut line: String, secrets: &[String]) -> String {
    for s in secrets {
        if !s.is_empty() && line.contains(s) {
            line = line.replace(s, "***");
        }
    }
    line
}

fn write_env_file(
    path: &Path,
    env: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    let mut content = String::new();
    for (k, v) in env {
        let escaped = v.replace('\n', "\\n");
        content.push_str(&format!("{k}={escaped}\n"));
    }
    std::fs::write(path, content).map_err(|e| format!("Failed writing env file: {e}"))
}

fn emit_log(
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    deployment_id: Uuid,
    seq: &Arc<AtomicU64>,
    stream: LogStream,
    line: String,
) {
    let sequence = seq.fetch_add(1, Ordering::Relaxed);
    let _ = out_tx.send(AgentMessage::DeployLog(DeployLogChunk {
        deployment_id,
        sequence,
        stream,
        line,
        timestamp: Utc::now(),
    }));
}

fn emit_status(
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    deployment_id: Uuid,
    phase: DeploymentPhase,
    message: Option<String>,
    image_tag: Option<String>,
    container_name: Option<String>,
) {
    let _ = out_tx.send(AgentMessage::DeployStatus(DeployStatusUpdate {
        deployment_id,
        phase,
        message,
        image_tag,
        container_name,
        updated_at: Utc::now(),
    }));
}
```
