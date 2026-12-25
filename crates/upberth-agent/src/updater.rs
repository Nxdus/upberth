use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::process::Command;
use tracing::{error, info, warn};
use upberth_protocol::{AgentUpdateCommand, AgentUpdateResponse};

pub fn detect_runtime_mode() -> String {
    if let Ok(explicit) = std::env::var("UPBERTH_RUNTIME_MODE") {
        let trimmed = explicit.trim().to_ascii_lowercase();
        if trimmed == "docker" || trimmed == "binary" {
            return trimmed;
        }
    }
    if Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists() {
        return "docker".into();
    }
    if let Ok(cgroup) = std::fs::read_to_string("/proc/1/cgroup") {
        if cgroup.contains("/docker/")
            || cgroup.contains("/containerd/")
            || cgroup.contains("/kubepods/")
            || cgroup.contains("docker-")
        {
            return "docker".into();
        }
    }
    "binary".into()
}

pub fn is_safe_image_ref(image: &str) -> bool {
    let trimmed = image.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 255
        && !trimmed.starts_with('-')
        && trimmed.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'/' | b':' | b'@')
        })
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<String, String> {
    let actual = hex::encode(Sha256::digest(bytes));
    let expected = expected_hex.trim().to_ascii_lowercase();
    let expected = expected.strip_prefix("sha256:").unwrap_or(&expected);
    if expected.len() != 64 || hex::decode(expected).is_err() {
        return Err("Invalid expected SHA-256 checksum format".into());
    }
    if bool::from(actual.as_bytes().ct_eq(expected.as_bytes())) {
        Ok(actual)
    } else {
        Err(format!(
            "SHA-256 mismatch (expected {expected}, got {actual})"
        ))
    }
}

fn replace_executable(target: &Path, new_bytes: &[u8]) -> Result<PathBuf, String> {
    let parent = target
        .parent()
        .ok_or_else(|| "Current executable has no parent directory".to_string())?;
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("upberth-agent");

    let staging = parent.join(format!(".{file_name}.update.tmp"));
    let backup = parent.join(format!(".{file_name}.bak"));

    std::fs::write(&staging, new_bytes)
        .map_err(|e| format!("Failed writing staged binary {}: {e}", staging.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&staging, perms)
            .map_err(|e| format!("Failed setting executable permissions: {e}"))?;
    }

    if backup.exists() {
        let _ = std::fs::remove_file(&backup);
    }

    // Rename the running binary aside first so both Unix and Windows allow swap.
    std::fs::rename(target, &backup)
        .map_err(|e| format!("Failed moving current binary to backup: {e}"))?;

    if let Err(err) = std::fs::rename(&staging, target) {
        let _ = std::fs::rename(&backup, target);
        let _ = std::fs::remove_file(&staging);
        return Err(format!("Failed activating updated binary: {err}"));
    }

    Ok(backup)
}

async fn run_docker_cmd(args: &[String]) -> Result<String, String> {
    let output = Command::new("docker")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed executing docker {:?}: {e}", args.first()))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(format!("docker {} failed: {}", args.join(" "), stderr))
    }
}

pub async fn run_docker_self_update_helper(old_id: &str, new_image: &str) -> Result<(), String> {
    if !is_safe_image_ref(new_image) {
        return Err("Invalid new_image reference".into());
    }
    info!(%old_id, %new_image, "Docker self-update helper started; waiting for agent ack");
    tokio::time::sleep(Duration::from_secs(2)).await;

    let raw = run_docker_cmd(&["inspect".into(), old_id.to_string()]).await?;
    let arr: Vec<serde_json::Value> =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid docker inspect JSON: {e}"))?;
    let info = arr
        .first()
        .ok_or_else(|| format!("Container {old_id} not found in docker inspect"))?;

    let full_id = info
        .get("Id")
        .and_then(|v| v.as_str())
        .unwrap_or(old_id)
        .to_string();
    let orig_name = info
        .get("Name")
        .and_then(|v| v.as_str())
        .unwrap_or("upberth-agent")
        .trim_start_matches('/')
        .to_string();
    let backup_name = format!("{orig_name}-bak-{}", chrono::Utc::now().timestamp());

    let host_cfg = info.get("HostConfig");
    let restart_name = host_cfg
        .and_then(|h| h.get("RestartPolicy"))
        .and_then(|r| r.get("Name"))
        .and_then(|v| v.as_str())
        .unwrap_or("unless-stopped");
    let restart_max = host_cfg
        .and_then(|h| h.get("RestartPolicy"))
        .and_then(|r| r.get("MaximumRetryCount"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let restart_arg = if restart_name == "on-failure" && restart_max > 0 {
        format!("{restart_name}:{restart_max}")
    } else if restart_name.is_empty() || restart_name == "no" {
        "no".to_string()
    } else {
        restart_name.to_string()
    };

    let network_mode = host_cfg
        .and_then(|h| h.get("NetworkMode"))
        .and_then(|v| v.as_str())
        .unwrap_or("default");

    let env_list: Vec<String> = info
        .get("Config")
        .and_then(|c| c.get("Env"))
        .and_then(|e| e.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let env_file_path = std::env::temp_dir().join(format!("upberth-agent-env-{}.list", uuid::Uuid::new_v4()));
    let env_content = env_list.join("\n");
    std::fs::write(&env_file_path, env_content)
        .map_err(|e| format!("Failed writing temp env file: {e}"))?;

    let mut create_args: Vec<String> = vec![
        "create".into(),
        "--name".into(),
        orig_name.clone(),
        "--restart".into(),
        restart_arg,
        "--env-file".into(),
        env_file_path.to_string_lossy().to_string(),
    ];

    if !network_mode.is_empty() && network_mode != "default" {
        create_args.push("--network".into());
        create_args.push(network_mode.to_string());
    }

    if let Some(binds) = host_cfg.and_then(|h| h.get("Binds")).and_then(|b| b.as_array()) {
        for bind in binds.iter().filter_map(|v| v.as_str()) {
            create_args.push("-v".into());
            create_args.push(bind.to_string());
        }
    }

    if let Some(hosts) = host_cfg
        .and_then(|h| h.get("ExtraHosts"))
        .and_then(|b| b.as_array())
    {
        for h in hosts.iter().filter_map(|v| v.as_str()) {
            create_args.push("--add-host".into());
            create_args.push(h.to_string());
        }
    }

    if host_cfg
        .and_then(|h| h.get("Privileged"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        create_args.push("--privileged".into());
    }

    create_args.push(new_image.to_string());

    info!(%orig_name, %backup_name, "Stopping and backing up old agent container");
    let _ = run_docker_cmd(&["stop".into(), full_id.clone()]).await;
    run_docker_cmd(&["rename".into(), full_id.clone(), backup_name.clone()]).await?;

    let create_res = run_docker_cmd(&create_args).await;
    let _ = std::fs::remove_file(&env_file_path);

    let new_id = match create_res {
        Ok(id) => id,
        Err(err) => {
            error!(error = %err, "Failed creating updated agent container; rolling back");
            let _ = run_docker_cmd(&["rename".into(), backup_name, orig_name]).await;
            let _ = run_docker_cmd(&["start".into(), full_id]).await;
            return Err(err);
        }
    };

    if let Err(err) = run_docker_cmd(&["start".into(), new_id.clone()]).await {
        error!(error = %err, "Failed starting updated agent container; rolling back");
        let _ = run_docker_cmd(&["rm".into(), "-f".into(), new_id]).await;
        let _ = run_docker_cmd(&["rename".into(), backup_name, orig_name]).await;
        let _ = run_docker_cmd(&["start".into(), full_id]).await;
        return Err(err);
    }

    tokio::time::sleep(Duration::from_secs(5)).await;
    let running = run_docker_cmd(&[
        "inspect".into(),
        "--format".into(),
        "{{.State.Running}}".into(),
        new_id.clone(),
    ])
    .await
    .map(|s| s.eq_ignore_ascii_case("true"))
    .unwrap_or(false);

    if running {
        info!(%new_id, "Updated agent container is running; removing backup container");
        let _ = run_docker_cmd(&["rm".into(), "-f".into(), backup_name]).await;
        Ok(())
    } else {
        warn!(%new_id, "Updated agent container failed to stay running; rolling back");
        let _ = run_docker_cmd(&["rm".into(), "-f".into(), new_id]).await;
        let _ = run_docker_cmd(&["rename".into(), backup_name, orig_name]).await;
        let _ = run_docker_cmd(&["start".into(), full_id]).await;
        Err("Updated container exited prematurely; rolled back to previous container".into())
    }
}

async fn run_docker_self_update(cmd: AgentUpdateCommand) -> AgentUpdateResponse {
    let previous_version = env!("CARGO_PKG_VERSION").to_string();
    let target_image = cmd
        .image_ref
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| {
            format!(
                "ghcr.io/nxdus/upberth-agent:{}",
                cmd.target_version.trim().trim_start_matches('v')
            )
        });

    if !is_safe_image_ref(&target_image) {
        return AgentUpdateResponse {
            request_id: cmd.request_id,
            success: false,
            previous_version,
            target_version: cmd.target_version,
            message: String::new(),
            error: Some(format!("Invalid Docker image reference: {target_image}")),
        };
    }

    let container_id = match std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
    {
        Some(id) => id,
        None => {
            return AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some("Could not determine current container ID (HOSTNAME unset)".into()),
            };
        }
    };

    let full_id = match run_docker_cmd(&[
        "inspect".into(),
        "--format".into(),
        "{{.Id}}".into(),
        container_id.clone(),
    ])
    .await
    {
        Ok(id) if !id.is_empty() => id,
        Err(err) => {
            return AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some(format!("Failed inspecting own container ({container_id}): {err}")),
            };
        }
        Ok(_) => {
            return AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some("Empty container ID from docker inspect".into()),
            };
        }
    };

    info!(%target_image, "Pulling updated upberth-agent Docker image");
    if let Err(err) = run_docker_cmd(&["pull".into(), target_image.clone()]).await {
        return AgentUpdateResponse {
            request_id: cmd.request_id,
            success: false,
            previous_version,
            target_version: cmd.target_version,
            message: String::new(),
            error: Some(format!("Failed pulling {target_image}: {err}")),
        };
    }

    let helper_args = vec![
        "run".into(),
        "-d".into(),
        "--rm".into(),
        "-v".into(),
        "/var/run/docker.sock:/var/run/docker.sock".into(),
        target_image.clone(),
        "--docker-self-update-helper".into(),
        full_id,
        target_image.clone(),
    ];

    match run_docker_cmd(&helper_args).await {
        Ok(helper_id) => AgentUpdateResponse {
            request_id: cmd.request_id,
            success: true,
            previous_version,
            target_version: cmd.target_version,
            message: format!(
                "Pulled {target_image} and spawned helper {} to recreate container",
                helper_id.chars().take(12).collect::<String>()
            ),
            error: None,
        },
        Err(err) => AgentUpdateResponse {
            request_id: cmd.request_id,
            success: false,
            previous_version,
            target_version: cmd.target_version,
            message: String::new(),
            error: Some(format!("Failed spawning Docker update helper: {err}")),
        },
    }
}

pub async fn run_self_update(cmd: AgentUpdateCommand) -> (AgentUpdateResponse, bool) {
    let runtime_mode = match cmd.mode.as_deref() {
        Some("docker") => "docker".to_string(),
        Some("binary") => "binary".to_string(),
        _ => detect_runtime_mode(),
    };

    if runtime_mode == "docker" {
        let resp = run_docker_self_update(cmd).await;
        // Helper container handles stopping/replacing us; do not exit early.
        return (resp, false);
    }

    let previous_version = env!("CARGO_PKG_VERSION").to_string();
    let url = cmd.download_url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return (
            AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some("Download URL must start with http:// or https://".into()),
            },
            false,
        );
    }

    let expected_sha = cmd.sha256.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if cmd.require_sha256 && expected_sha.is_none() {
        return (
            AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some("SHA-256 checksum is required for binary agent updates".into()),
            },
            false,
        );
    }

    let should_restart = cmd.restart;
    let resp = match reqwest::Client::new().get(url).send().await {
        Ok(r) => r,
        Err(err) => {
            return (
                AgentUpdateResponse {
                    request_id: cmd.request_id,
                    success: false,
                    previous_version,
                    target_version: cmd.target_version,
                    message: String::new(),
                    error: Some(format!("Failed downloading agent binary: {err}")),
                },
                false,
            );
        }
    };
    if !resp.status().is_success() {
        return (
            AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some(format!("Download returned HTTP {}", resp.status())),
            },
            false,
        );
    }

    let bytes = match resp.bytes().await {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => {
            return (
                AgentUpdateResponse {
                    request_id: cmd.request_id,
                    success: false,
                    previous_version,
                    target_version: cmd.target_version,
                    message: String::new(),
                    error: Some("Downloaded agent binary is empty".into()),
                },
                false,
            );
        }
        Err(err) => {
            return (
                AgentUpdateResponse {
                    request_id: cmd.request_id,
                    success: false,
                    previous_version,
                    target_version: cmd.target_version,
                    message: String::new(),
                    error: Some(format!("Failed reading downloaded binary: {err}")),
                },
                false,
            );
        }
    };

    let actual_sha = if let Some(expected) = expected_sha {
        match verify_sha256(&bytes, expected) {
            Ok(h) => h,
            Err(err) => {
                return (
                    AgentUpdateResponse {
                        request_id: cmd.request_id,
                        success: false,
                        previous_version,
                        target_version: cmd.target_version,
                        message: String::new(),
                        error: Some(err),
                    },
                    false,
                );
            }
        }
    } else {
        hex::encode(Sha256::digest(&bytes))
    };

    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(err) => {
            return (
                AgentUpdateResponse {
                    request_id: cmd.request_id,
                    success: false,
                    previous_version,
                    target_version: cmd.target_version,
                    message: String::new(),
                    error: Some(format!("Could not locate current executable: {err}")),
                },
                false,
            );
        }
    };

    match replace_executable(&exe_path, &bytes) {
        Ok(backup) => (
            AgentUpdateResponse {
                request_id: cmd.request_id,
                success: true,
                previous_version,
                target_version: cmd.target_version,
                message: format!(
                    "Updated {} (sha256={}, backup={})",
                    exe_path.display(),
                    &actual_sha[..12],
                    backup.display()
                ),
                error: None,
            },
            should_restart,
        ),
        Err(err) => (
            AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some(err),
            },
            false,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_sha256_and_rejects_mismatch() {
        let data = b"upberth-binary-payload";
        let expected = hex::encode(Sha256::digest(data));
        assert_eq!(verify_sha256(data, &expected).unwrap(), expected);
        assert!(verify_sha256(data, &format!("sha256:{expected}")).is_ok());
        assert!(
            verify_sha256(
                data,
                "0000000000000000000000000000000000000000000000000000000000000000"
            )
            .is_err()
        );
        assert!(verify_sha256(data, "not-hex").is_err());
    }

    #[test]
    fn validates_docker_image_refs() {
        assert!(is_safe_image_ref("ghcr.io/nxdus/upberth-agent:0.1.2"));
        assert!(is_safe_image_ref("ghcr.io/nxdus/upberth-agent@sha256:abcdef"));
        assert!(!is_safe_image_ref("-bad"));
        assert!(!is_safe_image_ref("ghcr.io/a b:latest"));
    }

    #[test]
    fn atomically_replaces_executable_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("upberth-updater-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("upberth-agent");
        std::fs::write(&target, b"old-bin").unwrap();

        let backup = replace_executable(&target, b"new-bin").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new-bin");
        assert_eq!(std::fs::read(&backup).unwrap(), b"old-bin");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
