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
    AgentMessage, BuildStrategy, DeployCommand, DeployLogChunk, DeployStatusUpdate,
    DeploymentPhase, LogStream, VolumeMountKind,
};
use uuid::Uuid;

use crate::{caddy::reconcile_routes_with_tls, ops::ensure_docker_network};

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

fn resolve_build_dir(repo_dir: &Path, base_dir: Option<&str>) -> Result<PathBuf, String> {
    let Some(raw) = base_dir.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(repo_dir.to_path_buf());
    };
    let rel = Path::new(raw);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return Err(format!(
            "Invalid base_dir '{raw}': must be a relative path inside the repository without '..'"
        ));
    }
    let candidate = repo_dir.join(rel);
    if !candidate.is_dir() {
        return Err(format!(
            "Monorepo base_dir '{raw}' does not exist in cloned repository"
        ));
    }
    Ok(candidate)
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
    let container_name =
        upberth_protocol::deployment_container_name(&cmd.app_slug, cmd.deployment_id, cmd.preview_pr_number);
    let result = match cmd.strategy {
        BuildStrategy::Dockerfile => {
            let repo_dir = clone_git_repo(cmd, &build_root, out_tx, seq).await?;
            let build_dir = resolve_build_dir(&repo_dir, cmd.base_dir.as_deref())?;
            if let Some(bd) = cmd.base_dir.as_deref().filter(|s| !s.trim().is_empty()) {
                emit_log(
                    out_tx,
                    cmd.deployment_id,
                    seq,
                    LogStream::System,
                    format!("Using monorepo base directory: {bd}"),
                );
            }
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

            run_streaming("docker", &args, Some(&build_dir), cmd.deployment_id, out_tx, seq).await?;

            start_and_cutover_container(
                cmd,
                &tag,
                &container_name,
                &env_file,
                data_dir,
                caddy_admin_url,
                out_tx,
                seq,
            )
            .await?;
            (tag, Some(container_name))
        }
        BuildStrategy::Nixpacks | BuildStrategy::Railpack => {
            let repo_dir = clone_git_repo(cmd, &build_root, out_tx, seq).await?;
            let build_dir = resolve_build_dir(&repo_dir, cmd.base_dir.as_deref())?;
            let tag = format!("upberth/{}:{short_id}", cmd.app_slug);
            let builder = if cmd.strategy == BuildStrategy::Railpack {
                "railpack"
            } else {
                "nixpacks"
            };
            let mut args = vec!["build".to_string(), ".".to_string(), "--name".to_string(), tag.clone()];
            if cmd.no_cache && builder == "nixpacks" {
                args.push("--no-cache".into());
            }
            for (k, v) in &cmd.build_env {
                args.push("--env".into());
                args.push(format!("{k}={v}"));
            }
            emit_log(
                out_tx,
                cmd.deployment_id,
                seq,
                LogStream::System,
                format!("Building with zero-config builder `{builder}`"),
            );
            run_streaming(builder, &args, Some(&build_dir), cmd.deployment_id, out_tx, seq).await?;

            start_and_cutover_container(
                cmd,
                &tag,
                &container_name,
                &env_file,
                data_dir,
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
                if let Some(auth) = &cmd.registry_auth {
                    let auth_dir = build_root.join(".docker-auth");
                    std::fs::create_dir_all(&auth_dir)
                        .map_err(|e| format!("Failed creating temp docker auth dir: {e}"))?;
                    emit_log(
                        out_tx,
                        cmd.deployment_id,
                        seq,
                        LogStream::System,
                        format!(
                            "Authenticating pull with registry {} as {}",
                            auth.server, auth.username
                        ),
                    );
                    let login_res = docker_login_with_config(
                        &auth_dir,
                        &auth.server,
                        &auth.username,
                        &auth.password,
                    )
                    .await;
                    let pull_res = match login_res {
                        Ok(()) => {
                            let cfg = auth_dir.to_string_lossy().to_string();
                            run_streaming(
                                "docker",
                                &["--config".into(), cfg, "pull".into(), image.into()],
                                None,
                                cmd.deployment_id,
                                out_tx,
                                seq,
                            )
                            .await
                        }
                        Err(err) => Err(err),
                    };
                    let _ = std::fs::remove_dir_all(&auth_dir);
                    pull_res?;
                } else {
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
            }

            start_and_cutover_container(
                cmd,
                image,
                &container_name,
                &env_file,
                data_dir,
                caddy_admin_url,
                out_tx,
                seq,
            )
            .await?;
            (image.to_string(), Some(container_name))
        }
        BuildStrategy::Compose => {
            let is_inline = cmd.inline_compose.is_some();
            let (build_dir, compose_file) = if let Some(inline_yaml) = cmd.inline_compose.as_deref()
            {
                emit_log(
                    out_tx,
                    cmd.deployment_id,
                    seq,
                    LogStream::System,
                    "Materializing inline Compose stack template".to_string(),
                );
                let dir =
                    materialize_inline_compose(&build_root, inline_yaml, &cmd.inline_compose_files)?;
                (dir, "docker-compose.yml")
            } else {
                let repo_dir = clone_git_repo(cmd, &build_root, out_tx, seq).await?;
                let dir = resolve_build_dir(&repo_dir, cmd.base_dir.as_deref())?;
                if let Some(bd) = cmd.base_dir.as_deref().filter(|s| !s.trim().is_empty()) {
                    emit_log(
                        out_tx,
                        cmd.deployment_id,
                        seq,
                        LogStream::System,
                        format!("Using monorepo base directory: {bd}"),
                    );
                }
                let file = cmd.compose_path.as_deref().unwrap_or("docker-compose.yml");
                (dir, file)
            };
            let project_name = cmd
                .compose_project
                .as_ref()
                .map(|project| project.name.clone())
                .unwrap_or_else(|| match cmd.preview_pr_number {
                    Some(pr) => format!("{}-pr{pr}", cmd.app_slug),
                    None => cmd.app_slug.clone(),
                });

            let mut base_args = vec![
                "compose".to_string(),
                "-p".to_string(),
                project_name.clone(),
                "-f".to_string(),
                compose_file.to_string(),
            ];
            if let Some(override_yaml) = cmd
                .compose_override_yaml
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let override_path = build_root.join("docker-compose.upberth-override.yml");
                std::fs::write(&override_path, override_yaml)
                    .map_err(|e| format!("Failed to write Compose port override file: {e}"))?;
                emit_log(
                    out_tx,
                    cmd.deployment_id,
                    seq,
                    LogStream::System,
                    "Applying Upberth Compose port overrides".to_string(),
                );
                base_args.push("-f".to_string());
                base_args.push(override_path.to_string_lossy().to_string());
            }
            base_args.extend([
                "--env-file".to_string(),
                env_file.to_string_lossy().to_string(),
            ]);
            if cmd.no_cache && !is_inline {
                let mut build_args = base_args.clone();
                build_args.extend(["build".to_string(), "--no-cache".to_string()]);
                run_streaming(
                    "docker",
                    &build_args,
                    Some(&build_dir),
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
                if cmd.no_cache || is_inline {
                    "--no-build".to_string()
                } else {
                    "--build".to_string()
                },
                "--remove-orphans".to_string(),
            ]);
            run_streaming("docker", &up_args, Some(&build_dir), cmd.deployment_id, out_tx, seq).await?;

            if !cmd.routes.is_empty() {
                emit_status(
                    out_tx,
                    cmd.deployment_id,
                    DeploymentPhase::Switching,
                    Some("Reconciling Caddy routes for Compose stack".into()),
                    None,
                    None,
                );
                let res = reconcile_routes_with_tls(caddy_admin_url, &cmd.routes, &cmd.tls_certs).await;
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

pub(crate) fn materialize_inline_compose(
    root: &Path,
    compose_yaml: &str,
    files: &[upberth_protocol::InlineComposeFile],
) -> Result<PathBuf, String> {
    let stack_dir = root.join("inline-compose");
    std::fs::create_dir_all(&stack_dir)
        .map_err(|e| format!("Failed creating inline compose directory: {e}"))?;
    std::fs::write(stack_dir.join("docker-compose.yml"), compose_yaml)
        .map_err(|e| format!("Failed writing docker-compose.yml: {e}"))?;
    for file in files {
        let rel = validate_relative_compose_path(&file.path)?;
        let target = stack_dir.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating directory for {}: {e}", file.path))?;
        }
        std::fs::write(&target, &file.content)
            .map_err(|e| format!("Failed writing sidecar file {}: {e}", file.path))?;
    }
    Ok(stack_dir)
}

fn validate_relative_compose_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Inline compose file path cannot be empty".into());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') || trimmed.contains('\0') {
        return Err(format!("Inline compose file path must be relative: {trimmed}"));
    }
    let normalized = trimmed.replace('\\', "/");
    let mut clean = PathBuf::new();
    for segment in normalized.split('/') {
        match segment {
            "" | "." => continue,
            ".." => {
                return Err(format!(
                    "Inline compose file path cannot traverse parent directories: {trimmed}"
                ));
            }
            part if part.contains(':') => {
                return Err(format!(
                    "Inline compose file path cannot contain drive prefix: {trimmed}"
                ));
            }
            part => clean.push(part),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("Inline compose file path is invalid: {trimmed}"));
    }
    if clean == Path::new("docker-compose.yml") {
        return Err("Inline compose sidecar file cannot overwrite docker-compose.yml".into());
    }
    Ok(clean)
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
    let mut temp_ssh_key: Option<PathBuf> = None;
    if let Some(ssh_key) = cmd.ssh_private_key.as_deref().filter(|k| !k.trim().is_empty()) {
        let key_path = build_root.join(".upberth_deploy_key");
        let normalized = if ssh_key.ends_with('\n') {
            ssh_key.to_string()
        } else {
            format!("{ssh_key}\n")
        };
        std::fs::write(&key_path, normalized)
            .map_err(|e| format!("Failed writing temporary SSH deploy key: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
        }
        let key_str = key_path.to_string_lossy().replace('\\', "/");
        extra_env.push((
            "GIT_SSH_COMMAND".into(),
            format!("ssh -i \"{key_str}\" -o StrictHostKeyChecking=accept-new -o IdentitiesOnly=yes"),
        ));
        temp_ssh_key = Some(key_path);
        emit_log(
            out_tx,
            cmd.deployment_id,
            seq,
            LogStream::System,
            "Authenticating Git clone with SSH deploy key".into(),
        );
    } else if let Some(token) = cmd.git_token.as_deref().filter(|t| !t.trim().is_empty()) {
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

    let res = run_streaming_with_env(
        "git",
        &args,
        None,
        &extra_env,
        &redact,
        cmd.deployment_id,
        out_tx,
        seq,
    )
    .await;
    if let Some(key_path) = temp_ssh_key {
        let _ = std::fs::remove_file(key_path);
    }
    res?;
    Ok(repo_dir)
}

fn sanitize_volume_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|c| c == '_' || c == '-');
    if trimmed.is_empty() {
        "data".into()
    } else {
        trimmed.to_string()
    }
}

fn resolve_volume_specs(
    cmd: &DeployCommand,
    data_dir: &Path,
) -> Result<Vec<(String, String)>, String> {
    if cmd.volumes.is_empty() {
        return Ok(Vec::new());
    }
    let abs_data_dir = std::path::absolute(data_dir)
        .map_err(|e| format!("Failed to resolve agent data directory: {e}"))?;
    let config_dir = abs_data_dir
        .join("configs")
        .join(sanitize_volume_segment(&cmd.app_slug));

    let mut mounts = Vec::with_capacity(cmd.volumes.len());
    for vol in &cmd.volumes {
        if !vol.mount_path.starts_with('/') || vol.mount_path.contains("..") {
            return Err(format!(
                "Invalid mount_path '{}': must be an absolute container path without '..'",
                vol.mount_path
            ));
        }
        let suffix = if vol.read_only { ":ro" } else { "" };
        let spec = match vol.kind {
            VolumeMountKind::Volume => {
                let app_seg = sanitize_volume_segment(&cmd.app_slug);
                let name_seg = sanitize_volume_segment(&vol.name);
                let volume_name = format!("upberth_app_{app_seg}_{name_seg}");
                (
                    format!("{volume_name}:{}{suffix}", vol.mount_path),
                    format!("volume {volume_name} -> {}{suffix}", vol.mount_path),
                )
            }
            VolumeMountKind::Bind => {
                let host_path = vol
                    .host_path
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .ok_or_else(|| {
                        format!("Bind mount '{}' requires a host_path", vol.mount_path)
                    })?;
                if !host_path.starts_with('/') && !host_path.contains(':') {
                    return Err(format!(
                        "Invalid host_path '{host_path}': must be an absolute path"
                    ));
                }
                (
                    format!("{host_path}:{}{suffix}", vol.mount_path),
                    format!("bind {host_path} -> {}{suffix}", vol.mount_path),
                )
            }
            VolumeMountKind::File => {
                std::fs::create_dir_all(&config_dir)
                    .map_err(|e| format!("Failed to create config mount dir: {e}"))?;
                let file_path = config_dir.join(format!("{}.conf", vol.id));
                let content = vol.file_content.as_deref().unwrap_or("");
                std::fs::write(&file_path, content).map_err(|e| {
                    format!("Failed writing config file for '{}': {e}", vol.mount_path)
                })?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &file_path,
                        std::fs::Permissions::from_mode(0o644),
                    );
                }
                let host_str = file_path.to_string_lossy().to_string();
                let ro_suffix = if vol.read_only { ":ro" } else { "" };
                (
                    format!("{host_str}:{}{ro_suffix}", vol.mount_path),
                    format!("file {} -> {}{ro_suffix}", vol.name, vol.mount_path),
                )
            }
        };
        mounts.push(spec);
    }
    Ok(mounts)
}

fn build_container_run_args(
    cmd: &DeployCommand,
    image: &str,
    container_name: &str,
    env_file: &Path,
    volume_args: &[String],
) -> Vec<String> {
    let label_app = format!("upberth.app={}", cmd.application_id);
    let port_spec = format!("127.0.0.1:0:{}", cmd.container_port);

    let mut run_args = vec![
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
    ];

    if let Some(network) = cmd.docker_network.as_deref().filter(|n| !n.trim().is_empty()) {
        run_args.push("--network".to_string());
        run_args.push(network.trim().to_string());
    }

    if let Some(limits) = &cmd.resource_limits {
        if let Some(mem_mb) = limits.memory_limit_mb.filter(|v| *v > 0) {
            run_args.push("--memory".to_string());
            run_args.push(format!("{mem_mb}m"));
        }
        if let Some(cpus) = limits.cpu_limit.filter(|v| *v > 0.0 && v.is_finite()) {
            run_args.push("--cpus".to_string());
            run_args.push(format!("{cpus}"));
        }
        if let Some(pids) = limits.pids_limit.filter(|v| *v > 0) {
            run_args.push("--pids-limit".to_string());
            run_args.push(pids.to_string());
        }
    }

    for vol_arg in volume_args {
        run_args.push("-v".to_string());
        run_args.push(vol_arg.clone());
    }

    if cmd.gpu_passthrough {
        run_args.push("--gpus".to_string());
        run_args.push("all".to_string());
    }
    if let Some(device_path) = cmd
        .gpu_device_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        run_args.push("--device".to_string());
        run_args.push(device_path.to_string());
    }

    run_args.push(image.to_string());
    run_args
}

#[allow(clippy::too_many_arguments)]
async fn start_and_cutover_container(
    cmd: &DeployCommand,
    image: &str,
    container_name: &str,
    env_file: &Path,
    data_dir: &Path,
    caddy_admin_url: &str,
    out_tx: &mpsc::UnboundedSender<AgentMessage>,
    seq: &Arc<AtomicU64>,
) -> Result<(), String> {
    if let Some(network) = cmd.docker_network.as_deref().filter(|n| !n.trim().is_empty()) {
        ensure_docker_network(network).await?;
        emit_log(
            out_tx,
            cmd.deployment_id,
            seq,
            LogStream::System,
            format!("Attached container to Docker network {network}"),
        );
    }
    for extra in &cmd.extra_networks {
        if !extra.trim().is_empty() {
            ensure_docker_network(extra).await?;
        }
    }

    let resolved_volumes = resolve_volume_specs(cmd, data_dir)?;
    let mut volume_args = Vec::with_capacity(resolved_volumes.len());
    for (arg, desc) in resolved_volumes {
        emit_log(
            out_tx,
            cmd.deployment_id,
            seq,
            LogStream::System,
            format!("Mounting {desc}"),
        );
        volume_args.push(arg);
    }

    if let Some(limits) = &cmd.resource_limits {
        if !limits.is_empty() {
            emit_log(
                out_tx,
                cmd.deployment_id,
                seq,
                LogStream::System,
                format!(
                    "Applying resource limits (memory={}MB, cpus={:?}, pids={:?})",
                    limits
                        .memory_limit_mb
                        .map(|m| m.to_string())
                        .unwrap_or_else(|| "unlimited".into()),
                    limits.cpu_limit,
                    limits.pids_limit
                ),
            );
        }
    }

    let run_args = build_container_run_args(cmd, image, container_name, env_file, &volume_args);
    run_streaming("docker", &run_args, None, cmd.deployment_id, out_tx, seq).await?;

    for extra in &cmd.extra_networks {
        let net = extra.trim();
        if net.is_empty() || cmd.docker_network.as_deref() == Some(net) {
            continue;
        }
        let connect = Command::new("docker")
            .args(["network", "connect", net, container_name])
            .output()
            .await
            .map_err(|e| format!("Failed connecting to network {net}: {e}"))?;
        if connect.status.success() {
            emit_log(
                out_tx,
                cmd.deployment_id,
                seq,
                LogStream::System,
                format!("Connected container to linked service network {net}"),
            );
        } else {
            let err = String::from_utf8_lossy(&connect.stderr);
            if !err.contains("already exists") {
                return Err(format!(
                    "docker network connect {net} failed: {}",
                    err.trim()
                ));
            }
        }
    }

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
        let mut updated_routes = cmd.routes.clone();
        for route in &mut updated_routes {
            if let Some(target) = route
                .container_target
                .as_ref()
                .filter(|target| target.container_name == container_name)
            {
                // Verify the new container's ingress before replacing the working routes.
                route.upstream = crate::compose::container_route_upstream(
                    target,
                    crate::caddy::PROXY_CONTAINER_NAME,
                )
                .await?
                .ok_or_else(|| format!("Container {container_name} stopped before the route switch"))?;
                route.container_target = None;
            } else if route.upstream.starts_with("127.0.0.1:")
                && route.compose_target.is_none()
                && route.container_target.is_none()
                && route.service_bucket.is_none()
            {
                route.upstream = format!("127.0.0.1:{host_port}");
            }
        }
        let res = reconcile_routes_with_tls(caddy_admin_url, &updated_routes, &cmd.tls_certs).await;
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

async fn docker_login_with_config(
    auth_dir: &Path,
    server: &str,
    username: &str,
    password: &str,
) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;

    let mut child = Command::new("docker")
        .args([
            "--config",
            &auth_dir.to_string_lossy(),
            "login",
            server,
            "--username",
            username,
            "--password-stdin",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed starting docker login: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(password.as_bytes())
            .await
            .map_err(|e| format!("Failed writing registry credentials to stdin: {e}"))?;
        let _ = stdin.shutdown().await;
    }

    let output = child
        .wait_with_output()
        .await
        .map_err(|e| format!("Failed waiting for docker login: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let sanitized = stderr.replace(password, "[REDACTED]");
        return Err(format!("docker login {server} failed: {}", sanitized.trim()));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use upberth_protocol::{ResourceLimits, VolumeMountSpec};

    #[test]
    fn builds_docker_run_args_with_network_limits_and_volumes() {
        let cmd = DeployCommand {
            deployment_id: Uuid::new_v4(),
            application_id: Uuid::new_v4(),
            app_slug: "my-app".into(),
            strategy: BuildStrategy::PrebuiltImage,
            git_url: None,
            git_ref: None,
            git_token: None,
            image: Some("nginx:alpine".into()),
            dockerfile_path: None,
            compose_path: None,
            inline_compose: None,
            inline_compose_files: vec![],
            compose_override_yaml: None,
            base_dir: None,
            healthcheck_path: None,
            container_port: 80,
            build_env: Default::default(),
            runtime_env: Default::default(),
            routes: vec![],
            tls_certs: vec![],
            previous_container_name: None,
            compose_project: None,
            preview_pr_number: None,
            no_cache: false,
            volumes: vec![VolumeMountSpec {
                id: Uuid::new_v4(),
                kind: VolumeMountKind::Volume,
                name: "uploads".into(),
                host_path: None,
                mount_path: "/var/data".into(),
                file_content: None,
                read_only: false,
            }],
            resource_limits: Some(ResourceLimits {
                memory_limit_mb: Some(512),
                cpu_limit: Some(1.5),
                pids_limit: Some(256),
            }),
            docker_network: Some("upberth-proj-0123456789ab".into()),
            extra_networks: vec![],
            registry_auth: None,
            ssh_private_key: None,
            gpu_passthrough: true,
            gpu_device_path: Some("/dev/dri".into()),
        };

        let args = build_container_run_args(
            &cmd,
            "nginx:alpine",
            "my-app-12345678",
            Path::new("/tmp/.env"),
            &["upberth_app_my-app_uploads:/var/data".into()],
        );
        assert!(args.windows(2).any(|w| w == ["--gpus", "all"]));
        assert!(args.windows(2).any(|w| w == ["--device", "/dev/dri"]));
        assert!(args.windows(2).any(|w| w == ["--network", "upberth-proj-0123456789ab"]));
        assert!(args.windows(2).any(|w| w == ["--memory", "512m"]));
        assert!(args.windows(2).any(|w| w == ["--cpus", "1.5"]));
        assert!(args.windows(2).any(|w| w == ["--pids-limit", "256"]));
        assert!(args.windows(2).any(|w| w == ["-v", "upberth_app_my-app_uploads:/var/data"]));
        assert_eq!(args.last().map(String::as_str), Some("nginx:alpine"));
    }

    #[test]
    fn resolves_named_volume_and_rejects_traversal() {
        let mut cmd = DeployCommand {
            deployment_id: Uuid::new_v4(),
            application_id: Uuid::new_v4(),
            app_slug: "Blog App".into(),
            strategy: BuildStrategy::PrebuiltImage,
            git_url: None,
            git_ref: None,
            git_token: None,
            image: Some("nginx:alpine".into()),
            dockerfile_path: None,
            compose_path: None,
            inline_compose: None,
            inline_compose_files: vec![],
            compose_override_yaml: None,
            base_dir: None,
            healthcheck_path: None,
            container_port: 80,
            build_env: Default::default(),
            runtime_env: Default::default(),
            routes: vec![],
            tls_certs: vec![],
            previous_container_name: None,
            compose_project: None,
            preview_pr_number: None,
            no_cache: false,
            volumes: vec![VolumeMountSpec {
                id: Uuid::new_v4(),
                kind: VolumeMountKind::Volume,
                name: "Data Dir".into(),
                host_path: None,
                mount_path: "/data".into(),
                file_content: None,
                read_only: true,
            }],
            resource_limits: None,
            docker_network: None,
            extra_networks: vec![],
            registry_auth: None,
            ssh_private_key: None,
            gpu_passthrough: false,
            gpu_device_path: None,
        };
        let resolved = resolve_volume_specs(&cmd, Path::new(".")).unwrap();
        assert_eq!(resolved[0].0, "upberth_app_blog_app_data_dir:/data:ro");

        cmd.volumes[0].mount_path = "/../etc/passwd".into();
        assert!(resolve_volume_specs(&cmd, Path::new(".")).is_err());
    }

    #[test]
    fn rejects_invalid_monorepo_base_dir() {
        assert!(resolve_build_dir(Path::new("."), Some("../escape")).is_err());
        assert!(resolve_build_dir(Path::new("."), Some("/etc")).is_err());
        assert!(resolve_build_dir(Path::new("."), Some("")).is_ok());
        assert!(resolve_build_dir(Path::new("."), None).is_ok());
    }

    #[test]
    fn materializes_inline_compose_and_rejects_traversal() {
        use upberth_protocol::InlineComposeFile;

        let root = std::env::temp_dir().join(format!("upberth-inline-test-{}", Uuid::new_v4()));
        let files = vec![InlineComposeFile {
            path: "config/settings.yml".into(),
            content: "mode: test\n".into(),
        }];
        let dir = materialize_inline_compose(&root, "services:\n  app:\n    image: nginx\n", &files)
            .expect("materialize inline compose");
        assert!(dir.join("docker-compose.yml").exists());
        assert_eq!(
            std::fs::read_to_string(dir.join("config/settings.yml")).unwrap(),
            "mode: test\n"
        );
        let _ = std::fs::remove_dir_all(&root);

        for bad in ["", "../escape.yml", "/etc/passwd", "C:\\temp\\a.yml", "docker-compose.yml"] {
            let err = materialize_inline_compose(
                &root,
                "services: {}",
                &[InlineComposeFile {
                    path: bad.into(),
                    content: "x".into(),
                }],
            );
            assert!(err.is_err(), "expected error for path {bad:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
