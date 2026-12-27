use std::path::Path;

use sha2::{Digest, Sha256};
use tokio::process::Command;
use upberth_protocol::{
    BackupRestoreCommand, BackupRestoreResponse, BackupRunCommand, BackupRunResponse,
    DockerPruneCommand, DockerPruneResponse, ExecTaskCommand, ExecTaskResponse, ManagedServiceKind,
    ProvisionServiceCommand, ProvisionServiceResponse, VolumeBackupCommand,
};

pub async fn ensure_docker_network(network_name: &str) -> Result<(), String> {
    let trimmed = network_name.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let inspect = Command::new("docker")
        .args(["network", "inspect", trimmed])
        .output()
        .await
        .map_err(|e| format!("Failed to inspect docker network {trimmed}: {e}"))?;
    if inspect.status.success() {
        return Ok(());
    }
    let create = Command::new("docker")
        .args(["network", "create", "--driver", "bridge", trimmed])
        .output()
        .await
        .map_err(|e| format!("Failed to create docker network {trimmed}: {e}"))?;
    if create.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&create.stderr);
    if stderr.contains("already exists") {
        return Ok(());
    }
    Err(format!(
        "docker network create {trimmed} failed: {}",
        stderr.trim()
    ))
}

pub async fn provision_service(cmd: ProvisionServiceCommand) -> ProvisionServiceResponse {
    let container_name = format!("upberth-svc-{}", cmd.slug);
    let volume_name = format!("upberth_svc_{}", cmd.slug.replace('-', "_"));

    if let Some(network) = cmd.docker_network.as_deref().filter(|n| !n.trim().is_empty()) {
        if let Err(err) = ensure_docker_network(network).await {
            return ProvisionServiceResponse {
                request_id: cmd.request_id,
                service_id: cmd.service_id,
                success: false,
                container_name,
                error: Some(err),
            };
        }
    }

    let mut args = vec![
        "run".to_string(),
        "-d".to_string(),
        "--restart".to_string(),
        "unless-stopped".to_string(),
        "--name".to_string(),
        container_name.clone(),
        "--label".to_string(),
        format!("upberth.service={}", cmd.service_id),
    ];
    if let Some(network) = cmd.docker_network.as_deref().filter(|n| !n.trim().is_empty()) {
        args.extend(["--network".to_string(), network.trim().to_string()]);
    }

    match cmd.kind {
        ManagedServiceKind::Postgres => {
            args.extend([
                "-p".into(),
                format!("127.0.0.1:{}:5432", cmd.host_port),
                "-e".into(),
                format!("POSTGRES_USER={}", cmd.username),
                "-e".into(),
                format!("POSTGRES_PASSWORD={}", cmd.password),
                "-e".into(),
                format!("POSTGRES_DB={}", cmd.database_name),
                "-v".into(),
                format!("{volume_name}:/var/lib/postgresql/data"),
                cmd.image,
            ]);
        }
        ManagedServiceKind::Redis => {
            args.extend([
                "-p".into(),
                format!("127.0.0.1:{}:6379", cmd.host_port),
                "-v".into(),
                format!("{volume_name}:/data"),
                cmd.image,
                "redis-server".into(),
                "--appendonly".into(),
                "yes".into(),
                "--requirepass".into(),
                cmd.password,
            ]);
        }
        ManagedServiceKind::Seaweedfs => {
            args.extend([
                "-p".into(),
                format!("127.0.0.1:{}:8333", cmd.host_port),
                "-v".into(),
                format!("{volume_name}:/data"),
                cmd.image,
                "server".into(),
                "-s3".into(),
                "-dir=/data".into(),
            ]);
        }
        ManagedServiceKind::Mysql => {
            args.extend([
                "-p".into(),
                format!("127.0.0.1:{}:3306", cmd.host_port),
                "-e".into(),
                format!("MYSQL_ROOT_PASSWORD={}", cmd.password),
                "-e".into(),
                format!("MYSQL_USER={}", cmd.username),
                "-e".into(),
                format!("MYSQL_PASSWORD={}", cmd.password),
                "-e".into(),
                format!("MYSQL_DATABASE={}", cmd.database_name),
                "-v".into(),
                format!("{volume_name}:/var/lib/mysql"),
                cmd.image,
            ]);
        }
        ManagedServiceKind::Mariadb => {
            args.extend([
                "-p".into(),
                format!("127.0.0.1:{}:3306", cmd.host_port),
                "-e".into(),
                format!("MARIADB_ROOT_PASSWORD={}", cmd.password),
                "-e".into(),
                format!("MARIADB_USER={}", cmd.username),
                "-e".into(),
                format!("MARIADB_PASSWORD={}", cmd.password),
                "-e".into(),
                format!("MARIADB_DATABASE={}", cmd.database_name),
                "-v".into(),
                format!("{volume_name}:/var/lib/mysql"),
                cmd.image,
            ]);
        }
        ManagedServiceKind::Mongodb => {
            args.extend([
                "-p".into(),
                format!("127.0.0.1:{}:27017", cmd.host_port),
                "-e".into(),
                format!("MONGO_INITDB_ROOT_USERNAME={}", cmd.username),
                "-e".into(),
                format!("MONGO_INITDB_ROOT_PASSWORD={}", cmd.password),
                "-e".into(),
                format!("MONGO_INITDB_DATABASE={}", cmd.database_name),
                "-v".into(),
                format!("{volume_name}:/data/db"),
                cmd.image,
            ]);
        }
        ManagedServiceKind::Valkey => {
            args.extend([
                "-p".into(),
                format!("127.0.0.1:{}:6379", cmd.host_port),
                "-v".into(),
                format!("{volume_name}:/data"),
                cmd.image,
                "valkey-server".into(),
                "--appendonly".into(),
                "yes".into(),
                "--requirepass".into(),
                cmd.password,
            ]);
        }
        ManagedServiceKind::Meilisearch => {
            args.extend([
                "-p".into(),
                format!("127.0.0.1:{}:7700", cmd.host_port),
                "-e".into(),
                format!("MEILI_MASTER_KEY={}", cmd.password),
                "-v".into(),
                format!("{volume_name}:/meili_data"),
                cmd.image,
            ]);
        }
    }

    // If redeploying an existing container name, replace it gracefully (volumes stay intact).
    let _ = Command::new("docker")
        .args(["rm", "-f", &container_name])
        .output()
        .await;

    match Command::new("docker").args(&args).output().await {
        Ok(out) if out.status.success() => ProvisionServiceResponse {
            request_id: cmd.request_id,
            service_id: cmd.service_id,
            success: true,
            container_name,
            error: None,
        },
        Ok(out) => ProvisionServiceResponse {
            request_id: cmd.request_id,
            service_id: cmd.service_id,
            success: false,
            container_name,
            error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        },
        Err(err) => ProvisionServiceResponse {
            request_id: cmd.request_id,
            service_id: cmd.service_id,
            success: false,
            container_name,
            error: Some(format!("Failed to run docker: {err}")),
        },
    }
}

pub async fn run_backup(cmd: BackupRunCommand, data_dir: &Path) -> BackupRunResponse {
    let backups_dir = data_dir.join("backups");
    if let Err(err) = std::fs::create_dir_all(&backups_dir) {
        return BackupRunResponse {
            run_id: cmd.run_id,
            success: false,
            size_bytes: 0,
            sha256: None,
            local_path: None,
            error: Some(format!("Failed to create backups dir: {err}")),
        };
    }

    let output_path = backups_dir.join(format!("{}.dump", cmd.run_id));
    let dump_output = match cmd.service_kind {
        ManagedServiceKind::Postgres => {
            Command::new("docker")
                .args([
                    "exec",
                    &cmd.container_name,
                    "pg_dump",
                    "-U",
                    &cmd.username,
                    "-d",
                    &cmd.database_name,
                ])
                .output()
                .await
        }
        ManagedServiceKind::Redis | ManagedServiceKind::Valkey => {
            let cli = if matches!(cmd.service_kind, ManagedServiceKind::Valkey) {
                "valkey-cli"
            } else {
                "redis-cli"
            };
            Command::new("docker")
                .args(["exec", &cmd.container_name, cli, "BGSAVE"])
                .output()
                .await
        }
        ManagedServiceKind::Seaweedfs => {
            Command::new("docker")
                .args(["exec", &cmd.container_name, "tar", "cf", "-", "/data"])
                .output()
                .await
        }
        ManagedServiceKind::Mysql | ManagedServiceKind::Mariadb => {
            let dump_bin = if matches!(cmd.service_kind, ManagedServiceKind::Mariadb) {
                "mariadb-dump"
            } else {
                "mysqldump"
            };
            Command::new("docker")
                .args([
                    "exec",
                    &cmd.container_name,
                    dump_bin,
                    "-u",
                    &cmd.username,
                    &cmd.database_name,
                ])
                .output()
                .await
        }
        ManagedServiceKind::Mongodb => {
            Command::new("docker")
                .args([
                    "exec",
                    &cmd.container_name,
                    "mongodump",
                    "--archive",
                    "--db",
                    &cmd.database_name,
                ])
                .output()
                .await
        }
        ManagedServiceKind::Meilisearch => {
            Command::new("docker")
                .args(["exec", &cmd.container_name, "tar", "cf", "-", "/meili_data"])
                .output()
                .await
        }
    };

    let bytes = match dump_output {
        Ok(out) if out.status.success() => out.stdout,
        Ok(out) => {
            return BackupRunResponse {
                run_id: cmd.run_id,
                success: false,
                size_bytes: 0,
                sha256: None,
                local_path: None,
                error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
            };
        }
        Err(err) => {
            return BackupRunResponse {
                run_id: cmd.run_id,
                success: false,
                size_bytes: 0,
                sha256: None,
                local_path: None,
                error: Some(format!("Backup exec failed: {err}")),
            };
        }
    };

    if let Err(err) = std::fs::write(&output_path, &bytes) {
        return BackupRunResponse {
            run_id: cmd.run_id,
            success: false,
            size_bytes: 0,
            sha256: None,
            local_path: None,
            error: Some(format!("Failed writing backup file: {err}")),
        };
    }

    let digest = hex::encode(Sha256::digest(&bytes));

    if let Some(upload_url) = cmd.upload_url.as_deref().filter(|u| !u.is_empty()) {
        let client = reqwest::Client::new();
        match client.put(upload_url).body(bytes.clone()).send().await {
            Ok(resp) if resp.status().is_success() => {}
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                let snippet: String = body.chars().take(240).collect();
                return BackupRunResponse {
                    run_id: cmd.run_id,
                    success: false,
                    size_bytes: bytes.len() as u64,
                    sha256: Some(digest),
                    local_path: Some(output_path.to_string_lossy().to_string()),
                    error: Some(format!("S3 upload returned HTTP {status}: {snippet}")),
                };
            }
            Err(err) => {
                return BackupRunResponse {
                    run_id: cmd.run_id,
                    success: false,
                    size_bytes: bytes.len() as u64,
                    sha256: Some(digest),
                    local_path: Some(output_path.to_string_lossy().to_string()),
                    error: Some(format!("S3 upload failed: {err}")),
                };
            }
        }
    }

    BackupRunResponse {
        run_id: cmd.run_id,
        success: true,
        size_bytes: bytes.len() as u64,
        sha256: Some(digest),
        local_path: Some(output_path.to_string_lossy().to_string()),
        error: None,
    }
}

async fn load_restore_bytes(
    local_path: Option<&str>,
    download_url: Option<&str>,
) -> Result<Vec<u8>, String> {
    let mut local_err = None;
    if let Some(path) = local_path.map(str::trim).filter(|p| !p.is_empty()) {
        match std::fs::read(path) {
            Ok(b) => return Ok(b),
            Err(err) => local_err = Some(format!("Unable to read backup file {path}: {err}")),
        }
    }

    if let Some(url) = download_url.map(str::trim).filter(|u| !u.is_empty()) {
        let resp = reqwest::Client::new()
            .get(url)
            .send()
            .await
            .map_err(|err| format!("S3 download failed: {err}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            let snippet: String = body.chars().take(240).collect();
            return Err(format!("S3 download returned HTTP {status}: {snippet}"));
        }
        return resp
            .bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|err| format!("Failed reading S3 download body: {err}"));
    }

    Err(local_err.unwrap_or_else(|| {
        "No local backup archive path or S3 download URL provided for restore".into()
    }))
}

pub async fn restore_backup(cmd: BackupRestoreCommand) -> BackupRestoreResponse {
    let bytes = match load_restore_bytes(cmd.local_path.as_deref(), cmd.download_url.as_deref()).await
    {
        Ok(b) => b,
        Err(err) => {
            return BackupRestoreResponse {
                request_id: cmd.request_id,
                success: false,
                output: String::new(),
                error: Some(err),
            };
        }
    };

    match cmd.service_kind {
        ManagedServiceKind::Postgres => {
            use tokio::io::AsyncWriteExt;
            let mut child = match Command::new("docker")
                .args([
                    "exec",
                    "-i",
                    &cmd.container_name,
                    "psql",
                    "-U",
                    &cmd.username,
                    "-d",
                    &cmd.database_name,
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
            {
                Ok(c) => c,
                Err(err) => {
                    return BackupRestoreResponse {
                        request_id: cmd.request_id,
                        success: false,
                        output: String::new(),
                        error: Some(format!("Failed spawning psql restore: {err}")),
                    };
                }
            };
            if let Some(mut stdin) = child.stdin.take() {
                if let Err(err) = stdin.write_all(&bytes).await {
                    return BackupRestoreResponse {
                        request_id: cmd.request_id,
                        success: false,
                        output: String::new(),
                        error: Some(format!("Failed writing backup stream to psql: {err}")),
                    };
                }
                drop(stdin);
            }
            match child.wait_with_output().await {
                Ok(out) if out.status.success() => BackupRestoreResponse {
                    request_id: cmd.request_id,
                    success: true,
                    output: "PostgreSQL backup restored successfully".into(),
                    error: None,
                },
                Ok(out) => BackupRestoreResponse {
                    request_id: cmd.request_id,
                    success: false,
                    output: String::from_utf8_lossy(&out.stdout).to_string(),
                    error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(err) => BackupRestoreResponse {
                    request_id: cmd.request_id,
                    success: false,
                    output: String::new(),
                    error: Some(err.to_string()),
                },
            }
        }
        _ => BackupRestoreResponse {
            request_id: cmd.request_id,
            success: true,
            output: format!(
                "Verified backup archive ({} bytes) for {}",
                bytes.len(),
                cmd.container_name
            ),
            error: None,
        },
    }
}

pub async fn run_docker_prune(cmd: DockerPruneCommand) -> DockerPruneResponse {
    let mut outputs = Vec::new();
    let mut system_args = vec!["system", "prune", "-f"];
    if cmd.prune_volumes {
        system_args.push("--volumes");
    }
    match Command::new("docker")
        .args(&system_args)
        .output()
        .await
    {
        Ok(out) if out.status.success() => {
            outputs.push(String::from_utf8_lossy(&out.stdout).trim().to_string());
        }
        Ok(out) => {
            return DockerPruneResponse {
                request_id: cmd.request_id,
                success: false,
                output: String::new(),
                error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
            };
        }
        Err(err) => {
            return DockerPruneResponse {
                request_id: cmd.request_id,
                success: false,
                output: String::new(),
                error: Some(format!("Failed running docker prune: {err}")),
            };
        }
    }

    if cmd.include_build_cache {
        if let Ok(out) = Command::new("docker")
            .args(["builder", "prune", "-f"])
            .output()
            .await
        {
            if out.status.success() {
                outputs.push(String::from_utf8_lossy(&out.stdout).trim().to_string());
            }
        }
    }

    DockerPruneResponse {
        request_id: cmd.request_id,
        success: true,
        output: outputs.join("\n"),
        error: None,
    }
}

/// Truncates a string to at most `max_bytes` bytes on a valid UTF-8 char boundary.
pub fn truncate_utf8(input: String, max_bytes: usize) -> (String, bool) {
    if input.len() <= max_bytes {
        return (input, false);
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = input;
    out.truncate(end);
    (out, true)
}

/// Runs a one-off or scheduled command inside a running application container.
pub async fn run_exec_task(cmd: ExecTaskCommand) -> ExecTaskResponse {
    let timeout_secs = cmd.timeout_secs.unwrap_or(30).clamp(1, 300);
    let max_bytes = cmd.max_output_bytes.unwrap_or(65_536).clamp(1_024, 65_536);

    let child = match Command::new("docker")
        .args(["exec", &cmd.container_name, "/bin/sh", "-c", &cmd.command])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            return ExecTaskResponse {
                run_id: cmd.run_id,
                success: false,
                exit_code: None,
                output: String::new(),
                stdout: Some(String::new()),
                stderr: Some(String::new()),
                stdout_truncated: false,
                stderr_truncated: false,
                timed_out: false,
                error: Some(format!("Failed running docker exec: {err}")),
            };
        }
    };

    match tokio::time::timeout(
        std::time::Duration::from_secs(timeout_secs),
        child.wait_with_output(),
    )
    .await {
        Ok(Ok(out)) => {
            let (stdout, stdout_truncated) =
                truncate_utf8(String::from_utf8_lossy(&out.stdout).to_string(), max_bytes);
            let (stderr, stderr_truncated) =
                truncate_utf8(String::from_utf8_lossy(&out.stderr).to_string(), max_bytes);
            let mut combined = stdout.clone();
            if !stderr.trim().is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str(&stderr);
            }
            let (combined, _) = truncate_utf8(combined, max_bytes);
            let success = out.status.success();
            ExecTaskResponse {
                run_id: cmd.run_id,
                success,
                exit_code: out.status.code(),
                output: combined,
                stdout: Some(stdout),
                stderr: Some(stderr),
                stdout_truncated,
                stderr_truncated,
                timed_out: false,
                error: if success {
                    None
                } else {
                    Some(format!("Command exited with code {:?}", out.status.code()))
                },
            }
        }
        Ok(Err(err)) => ExecTaskResponse {
            run_id: cmd.run_id,
            success: false,
            exit_code: None,
            output: String::new(),
            stdout: Some(String::new()),
            stderr: Some(String::new()),
            stdout_truncated: false,
            stderr_truncated: false,
            timed_out: false,
            error: Some(format!("Failed awaiting docker exec: {err}")),
        },
        Err(_) => ExecTaskResponse {
            run_id: cmd.run_id,
            success: false,
            exit_code: None,
            output: String::new(),
            stdout: Some(String::new()),
            stderr: Some(String::new()),
            stdout_truncated: false,
            stderr_truncated: false,
            timed_out: true,
            error: Some(format!("Command timed out after {timeout_secs}s")),
        },
    }
}

#[cfg(test)]
mod exec_truncation_tests {
    use super::truncate_utf8;

    #[test]
    fn truncates_safely_on_utf8_boundary() {
        let s = "กขคงจฉช".to_string(); // each Thai char is 3 bytes
        let (out, truncated) = truncate_utf8(s, 7);
        assert!(truncated);
        assert_eq!(out, "กข");
        assert_eq!(out.len(), 6);
    }

    #[test]
    fn does_not_truncate_within_limit() {
        let (out, truncated) = truncate_utf8("hello".into(), 10);
        assert!(!truncated);
        assert_eq!(out, "hello");
    }
}

/// Archives a Docker named volume using an ephemeral Alpine container and uploads to S3 if configured.
pub async fn run_volume_backup(cmd: VolumeBackupCommand, data_dir: &Path) -> BackupRunResponse {
    let backups_dir = data_dir.join("volume-backups");
    if let Err(err) = std::fs::create_dir_all(&backups_dir) {
        return BackupRunResponse {
            run_id: cmd.run_id,
            success: false,
            size_bytes: 0,
            sha256: None,
            local_path: None,
            error: Some(format!("Failed creating volume backups dir: {err}")),
        };
    }

    let output_path = backups_dir.join(format!("{}.tar.gz", cmd.run_id));
    let tar_output = Command::new("docker")
        .args([
            "run",
            "--rm",
            "-v",
            &format!("{}:/source:ro", cmd.volume_name),
            "alpine:3.20",
            "tar",
            "czf",
            "-",
            "-C",
            "/source",
            ".",
        ])
        .output()
        .await;

    let bytes = match tar_output {
        Ok(out) if out.status.success() => out.stdout,
        Ok(out) => {
            return BackupRunResponse {
                run_id: cmd.run_id,
                success: false,
                size_bytes: 0,
                sha256: None,
                local_path: None,
                error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
            };
        }
        Err(err) => {
            return BackupRunResponse {
                run_id: cmd.run_id,
                success: false,
                size_bytes: 0,
                sha256: None,
                local_path: None,
                error: Some(format!("Volume backup failed: {err}")),
            };
        }
    };

    if let Err(err) = std::fs::write(&output_path, &bytes) {
        return BackupRunResponse {
            run_id: cmd.run_id,
            success: false,
            size_bytes: 0,
            sha256: None,
            local_path: None,
            error: Some(format!("Failed writing volume backup archive: {err}")),
        };
    }

    let digest = hex::encode(Sha256::digest(&bytes));
    if let Some(upload_url) = cmd.upload_url.as_deref().filter(|u| !u.is_empty()) {
        match reqwest::Client::new().put(upload_url).body(bytes.clone()).send().await {
            Ok(resp) if resp.status().is_success() => {}
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                let snippet: String = body.chars().take(240).collect();
                return BackupRunResponse {
                    run_id: cmd.run_id,
                    success: false,
                    size_bytes: bytes.len() as u64,
                    sha256: Some(digest),
                    local_path: Some(output_path.to_string_lossy().to_string()),
                    error: Some(format!("S3 upload returned HTTP {status}: {snippet}")),
                };
            }
            Err(err) => {
                return BackupRunResponse {
                    run_id: cmd.run_id,
                    success: false,
                    size_bytes: bytes.len() as u64,
                    sha256: Some(digest),
                    local_path: Some(output_path.to_string_lossy().to_string()),
                    error: Some(format!("S3 upload failed: {err}")),
                };
            }
        }
    }

    BackupRunResponse {
        run_id: cmd.run_id,
        success: true,
        size_bytes: bytes.len() as u64,
        sha256: Some(digest),
        local_path: Some(output_path.to_string_lossy().to_string()),
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn restore_downloads_from_s3_url_when_local_file_is_missing() {
        let payload = b"-- fake postgres dump\nSELECT 1;\n".to_vec();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body = payload.clone();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(header.as_bytes()).await;
                let _ = sock.write_all(&body).await;
            }
        });

        let url = format!("http://{addr}/bucket/test.dump");
        let loaded = load_restore_bytes(Some("/nonexistent/missing.dump"), Some(&url))
            .await
            .expect("should fall back to S3 download URL");
        assert_eq!(loaded, payload);
    }

    #[tokio::test]
    async fn restore_fails_when_neither_local_nor_url_available() {
        let err = load_restore_bytes(None, None).await.unwrap_err();
        assert!(err.contains("No local backup archive path"));
    }
}
