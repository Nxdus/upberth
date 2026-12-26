# Upberth head updater

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/crates/upberth-updater/src/main.rs
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** crates/upberth-updater/src/main.rs (lines 310–608, verbatim excerpt)

```rust
async fn run_pg_dump(
    cfg: &UpdaterConfig,
    from_ver: &str,
    to_ver: &str,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(&cfg.backup_dir)
        .map_err(|e| format!("Failed creating backup dir {}: {e}", cfg.backup_dir.display()))?;

    let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
    let filename = format!(
        "pre-update-{}-{}-to-{}.sql",
        ts,
        sanitize_filename_segment(from_ver),
        sanitize_filename_segment(to_ver),
    );
    let out_path = cfg.backup_dir.join(filename);
    let compose_file = cfg.compose_path();

    let mut child = Command::new("docker");
    child.args(["compose"]);
    if let Some(proj) = cfg.compose_project.as_deref() {
        child.args(["-p", proj]);
    }
    let mut child = child
        .args([
            "-f",
            compose_file.to_str().unwrap_or("docker-compose.yml"),
            "--project-directory",
            cfg.compose_dir.to_str().unwrap_or("."),
            "exec",
            "-T",
            "postgres",
            "sh",
            "-c",
            "pg_dump -U \"$POSTGRES_USER\" \"$POSTGRES_DB\"",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed spawning pg_dump: {e}"))?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Could not capture pg_dump stdout".to_string())?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Could not capture pg_dump stderr".to_string())?;

    let mut file = tokio::fs::File::create(&out_path)
        .await
        .map_err(|e| format!("Failed creating backup file {}: {e}", out_path.display()))?;
    let copied = tokio::io::copy(&mut stdout, &mut file)
        .await
        .map_err(|e| format!("Failed writing pg_dump output: {e}"))?;
    let _ = file.flush().await;

    let mut err_buf = String::new();
    let _ = tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut err_buf).await;
    let status = child
        .wait()
        .await
        .map_err(|e| format!("Failed waiting for pg_dump: {e}"))?;

    if !status.success() || copied == 0 {
        let _ = std::fs::remove_file(&out_path);
        return Err(format!(
            "pg_dump failed (exit {:?}, bytes={copied}): {}",
            status.code(),
            err_buf.trim()
        ));
    }

    prune_old_backups(&cfg.backup_dir, cfg.keep_backups);
    Ok(out_path)
}

async fn wait_for_health(url: &str, timeout_secs: u64) -> Result<Option<String>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| e.to_string())?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
    let mut last_err = String::from("no response yet");

    // Brief pause so old server container stops before first probe succeeds prematurely.
    tokio::time::sleep(Duration::from_secs(3)).await;

    while tokio::time::Instant::now() < deadline {
        match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let body = resp.json::<serde_json::Value>().await.ok();
                let ver = body
                    .as_ref()
                    .and_then(|v| v.get("version"))
                    .and_then(|v| v.as_str())
                    .map(String::from);
                return Ok(ver);
            }
            Ok(resp) => {
                last_err = format!("HTTP {}", resp.status());
            }
            Err(err) => {
                last_err = err.to_string();
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    Err(format!(
        "Health check at {url} timed out after {timeout_secs}s (last error: {last_err})"
    ))
}

async fn execute_update_job(state: AppState, req: StartUpdateRequest, mut job: UpdateJob) {
    let cfg = state.config.clone();
    let job_path = cfg.job_state_path();

    let set_step = |job: &mut UpdateJob, step: &str| {
        job.step = step.to_string();
        persist_job(&job_path, job);
    };

    let server_repo = req
        .server_image_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.server_image_repo)
        .to_string();
    let web_repo = req
        .web_image_repo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&cfg.web_image_repo)
        .to_string();

    if !is_safe_image_repo(&server_repo) || !is_safe_image_repo(&web_repo) {
        job.status = "failed".into();
        job.error = Some("Invalid image repository name".into());
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    let target_tag = req.target_version.trim().trim_start_matches('v').to_string();
    let server_image = format!("{server_repo}:{target_tag}");
    let web_image = format!("{web_repo}:{target_tag}");
    let from_ver = req
        .previous_version
        .as_deref()
        .unwrap_or("unknown")
        .to_string();

    // 1. Pre-update PostgreSQL backup
    if !req.skip_backup {
        set_step(&mut job, "backup");
        *state.current_job.write().await = Some(job.clone());
        match run_pg_dump(&cfg, &from_ver, &target_tag).await {
            Ok(backup_path) => {
                info!(path = %backup_path.display(), "Pre-update PostgreSQL backup created");
                job.backup_path = Some(backup_path.display().to_string());
                persist_job(&job_path, &job);
            }
            Err(err) => {
                error!(error = %err, "Pre-update backup failed; aborting update");
                job.status = "failed".into();
                job.step = "backup".into();
                job.error = Some(format!("Pre-update backup failed: {err}"));
                job.finished_at = Some(Utc::now());
                persist_job(&job_path, &job);
                *state.current_job.write().await = Some(job);
                return;
            }
        }
    }

    // 2. Backup .env and update image tags
    set_step(&mut job, "configure");
    *state.current_job.write().await = Some(job.clone());
    let env_path = cfg.env_path();
    let env_bak = cfg.compose_dir.join(".env.bak");
    let original_env = match std::fs::read_to_string(&env_path) {
        Ok(content) => content,
        Err(err) => {
            job.status = "failed".into();
            job.error = Some(format!("Failed reading {}: {err}", env_path.display()));
            job.finished_at = Some(Utc::now());
            persist_job(&job_path, &job);
            *state.current_job.write().await = Some(job);
            return;
        }
    };
    if let Err(err) = std::fs::write(&env_bak, &original_env) {
        job.status = "failed".into();
        job.error = Some(format!("Failed writing {}: {err}", env_bak.display()));
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    let updated_env = update_env_image_tags(&original_env, &server_image, &web_image);
    if let Err(err) = std::fs::write(&env_path, updated_env) {
        job.status = "failed".into();
        job.error = Some(format!("Failed updating {}: {err}", env_path.display()));
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    // 3. Pull new images
    set_step(&mut job, "pull");
    *state.current_job.write().await = Some(job.clone());
    if let Err(err) = run_compose(&cfg, &["pull", "server", "web"]).await {
        warn!(error = %err, "Image pull failed; restoring .env");
        let _ = std::fs::write(&env_path, &original_env);
        job.status = "failed".into();
        job.error = Some(err);
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    // 4. Recreate server & web
    set_step(&mut job, "recreate");
    *state.current_job.write().await = Some(job.clone());
    if let Err(err) = run_compose(&cfg, &["up", "-d", "--no-deps", "server", "web"]).await {
        warn!(error = %err, "Recreate failed; attempting rollback");
        let _ = std::fs::write(&env_path, &original_env);
        let rollback_res = run_compose(&cfg, &["up", "-d", "--no-deps", "server", "web"]).await;
        job.status = if rollback_res.is_ok() {
            "rolled_back".into()
        } else {
            "failed".into()
        };
        job.error = Some(match rollback_res {
            Ok(_) => format!("Recreate failed and rolled back to previous images: {err}"),
            Err(rerr) => format!("Recreate failed ({err}) AND rollback failed ({rerr})"),
        });
        job.finished_at = Some(Utc::now());
        persist_job(&job_path, &job);
        *state.current_job.write().await = Some(job);
        return;
    }

    // 5. Health check gate + automatic rollback
    set_step(&mut job, "healthcheck");
    *state.current_job.write().await = Some(job.clone());
    match wait_for_health(&cfg.head_health_url, cfg.health_timeout_secs).await {
        Ok(live_version) => {
            info!(
                target = %target_tag,
                live_version = ?live_version,
                "Head update completed and passed health check"
            );
            job.status = "succeeded".into();
            job.step = "done".into();
            job.message = Some(format!(
                "Updated Head to v{target_tag} (reported: v{})",
                live_version.unwrap_or_else(|| target_tag.clone())
            ));
            job.finished_at = Some(Utc::now());
        }
        Err(err) => {
            warn!(error = %err, "New Head failed health check; rolling back");
            set_step(&mut job, "rollback");
            *state.current_job.write().await = Some(job.clone());
            let _ = std::fs::write(&env_path, &original_env);
            let rollback_res = run_compose(&cfg, &["up", "-d", "--no-deps", "server", "web"]).await;
            let post_rollback_health =
                wait_for_health(&cfg.head_health_url, cfg.health_timeout_secs).await;
            job.status = "rolled_back".into();
            job.step = "rolled_back".into();
            job.error = Some(match (rollback_res, post_rollback_health) {
                (Ok(_), Ok(ver)) => format!(
                    "Health check failed ({err}); rolled back to previous Head (v{})",
                    ver.unwrap_or_else(|| from_ver.clone())
                ),
                (Ok(_), Err(herr)) => {
                    format!("Health check failed ({err}); rollback executed but health check reported: {herr}")
                }
                (Err(rerr), _) => {
                    format!("Health check failed ({err}) AND rollback failed: {rerr}")
                }
            });
            job.finished_at = Some(Utc::now());
        }
    }

    persist_job(&job_path, &job);
    *state.current_job.write().await = Some(job);
}
```
