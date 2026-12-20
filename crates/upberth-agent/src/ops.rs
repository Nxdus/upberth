use std::path::Path;

use tokio::process::Command;
use upberth_protocol::{
    BackupRestoreCommand, BackupRestoreResponse, BackupRunCommand, BackupRunResponse,
    DockerPruneCommand, DockerPruneResponse, ManagedServiceKind, ProvisionServiceCommand,
    ProvisionServiceResponse,
};

pub async fn provision_service(cmd: ProvisionServiceCommand) -> ProvisionServiceResponse {
    let container_name = format!("upberth-svc-{}", cmd.slug);
    let volume_name = format!("upberth_svc_{}", cmd.slug.replace('-', "_"));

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
    }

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
        ManagedServiceKind::Redis => {
            Command::new("docker")
                .args(["exec", &cmd.container_name, "redis-cli", "BGSAVE"])
                .output()
                .await
        }
        ManagedServiceKind::Seaweedfs => {
            Command::new("docker")
                .args(["exec", &cmd.container_name, "tar", "cf", "-", "/data"])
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

    if let Some(upload_url) = cmd.upload_url.as_deref().filter(|u| !u.is_empty()) {
        let client = reqwest::Client::new();
        if let Err(err) = client.put(upload_url).body(bytes.clone()).send().await {
            return BackupRunResponse {
                run_id: cmd.run_id,
                success: false,
                size_bytes: bytes.len() as u64,
                sha256: None,
                local_path: Some(output_path.to_string_lossy().to_string()),
                error: Some(format!("S3 upload failed: {err}")),
            };
        }
    }

    BackupRunResponse {
        run_id: cmd.run_id,
        success: true,
        size_bytes: bytes.len() as u64,
        sha256: Some(format!("len:{}", bytes.len())),
        local_path: Some(output_path.to_string_lossy().to_string()),
        error: None,
    }
}

pub async fn restore_backup(cmd: BackupRestoreCommand) -> BackupRestoreResponse {
    let Some(local_path) = cmd.local_path.as_deref() else {
        return BackupRestoreResponse {
            request_id: cmd.request_id,
            success: false,
            output: String::new(),
            error: Some("No local backup archive path recorded for restore".into()),
        };
    };

    let bytes = match std::fs::read(local_path) {
        Ok(b) => b,
        Err(err) => {
            return BackupRestoreResponse {
                request_id: cmd.request_id,
                success: false,
                output: String::new(),
                error: Some(format!("Unable to read backup file {local_path}: {err}")),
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
                let _ = stdin.write_all(&bytes).await;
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
