use std::{
    env,
    io::{self, Write},
    path::Path,
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::Message as WsMessage;

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Health,
    Whoami,
    Nodes,
    Apps,
    Deploy {
        app_id: String,
        wait: bool,
    },
    Rollback {
        app_id: String,
        deployment_id: String,
    },
    Logs {
        deployment_id: String,
        follow: bool,
    },
    Exec {
        app_id: String,
        service: Option<String>,
        shell: String,
    },
    EnvPull {
        app_id: String,
        out: Option<String>,
    },
    EnvPush {
        app_id: String,
        file: String,
        build_time: bool,
        is_secret: bool,
    },
    SelfUpdate {
        check_only: bool,
        version: Option<String>,
        repo: String,
    },
    UpdateCheck,
    UpdateStatus,
    UpdateHead {
        version: Option<String>,
    },
    UpdateAgents {
        version: Option<String>,
    },
    Help,
}

fn parse_flag_value(items: &[String], flag: &str) -> Option<String> {
    items
        .iter()
        .position(|s| s == flag)
        .and_then(|idx| items.get(idx + 1))
        .cloned()
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Command, String> {
    let items: Vec<String> = args.into_iter().skip(1).collect();
    match items.first().map(String::as_str) {
        None | Some("-h") | Some("--help") | Some("help") => Ok(Command::Help),
        Some("health") => Ok(Command::Health),
        Some("whoami") => Ok(Command::Whoami),
        Some("nodes") => Ok(Command::Nodes),
        Some("apps") => Ok(Command::Apps),
        Some("deploy") => {
            let app_id = items
                .get(1)
                .filter(|s| !s.starts_with('-'))
                .cloned()
                .ok_or_else(|| "Usage: upberth deploy <app_id> [--wait]".to_string())?;
            let wait = items.iter().any(|s| s == "--wait" || s == "-w");
            Ok(Command::Deploy { app_id, wait })
        }
        Some("rollback") => {
            let app_id = items
                .get(1)
                .cloned()
                .ok_or_else(|| "Usage: upberth rollback <app_id> <deployment_id>".to_string())?;
            let deployment_id = items
                .get(2)
                .cloned()
                .ok_or_else(|| "Usage: upberth rollback <app_id> <deployment_id>".to_string())?;
            Ok(Command::Rollback {
                app_id,
                deployment_id,
            })
        }
        Some("logs") => {
            let deployment_id = items
                .get(1)
                .filter(|s| !s.starts_with('-'))
                .cloned()
                .ok_or_else(|| "Usage: upberth logs <deployment_id> [-f|--follow]".to_string())?;
            let follow = items.iter().any(|s| s == "-f" || s == "--follow");
            Ok(Command::Logs {
                deployment_id,
                follow,
            })
        }
        Some("exec") => {
            let app_id = items
                .get(1)
                .filter(|s| !s.starts_with('-'))
                .cloned()
                .ok_or_else(|| {
                    "Usage: upberth exec <app_id> [--service <name>] [--shell <sh>]".to_string()
                })?;
            let service = parse_flag_value(&items, "--service");
            let shell =
                parse_flag_value(&items, "--shell").unwrap_or_else(|| "/bin/sh".to_string());
            Ok(Command::Exec {
                app_id,
                service,
                shell,
            })
        }
        Some("env") => match items.get(1).map(String::as_str) {
            Some("pull") => {
                let app_id = items
                    .get(2)
                    .filter(|s| !s.starts_with('-'))
                    .cloned()
                    .ok_or_else(|| "Usage: upberth env pull <app_id> [--out <file>]".to_string())?;
                let out = parse_flag_value(&items, "--out");
                Ok(Command::EnvPull { app_id, out })
            }
            Some("push") => {
                let app_id = items
                    .get(2)
                    .filter(|s| !s.starts_with('-'))
                    .cloned()
                    .ok_or_else(|| {
                        "Usage: upberth env push <app_id> [--file .env] [--build-time] [--plain]"
                            .to_string()
                    })?;
                let file =
                    parse_flag_value(&items, "--file").unwrap_or_else(|| ".env".to_string());
                let build_time = items.iter().any(|s| s == "--build-time");
                let is_secret = !items.iter().any(|s| s == "--plain");
                Ok(Command::EnvPush {
                    app_id,
                    file,
                    build_time,
                    is_secret,
                })
            }
            Some(other) => Err(format!(
                "Unknown env subcommand `{other}`. Expected pull | push."
            )),
            None => Err("Usage: upberth env <pull|push> <app_id> [options]".to_string()),
        },
        Some("self-update") => {
            let check_only = items.iter().any(|s| s == "--check");
            let version = parse_flag_value(&items, "--version");
            let repo = parse_flag_value(&items, "--repo")
                .or_else(|| env::var("UPBERTH_RELEASE_REPO").ok())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Nxdus/upberth".into());
            Ok(Command::SelfUpdate {
                check_only,
                version,
                repo,
            })
        }
        Some("update") => match items.get(1).map(String::as_str) {
            Some("check") => Ok(Command::UpdateCheck),
            Some("status") | None => Ok(Command::UpdateStatus),
            Some("head") => Ok(Command::UpdateHead {
                version: parse_flag_value(&items, "--version"),
            }),
            Some("agents") => Ok(Command::UpdateAgents {
                version: parse_flag_value(&items, "--version"),
            }),
            Some(other) => Err(format!(
                "Unknown update subcommand `{other}`. Expected check | status | head | agents."
            )),
        },
        Some(other) => Err(format!("Unknown command `{other}`. Run `upberth --help`.")),
    }
}

fn print_help() {
    println!(
        "upberth {} — CLI for the Upberth Server Manager\n\n\
         ENVIRONMENT:\n\
         \tUPBERTH_URL           Control Plane base URL (default: http://127.0.0.1:8080)\n\
         \tUPBERTH_API_KEY       Workspace API key (ub_pat_...)\n\
         \tUPBERTH_RELEASE_REPO  GitHub repo for self-update (default: Nxdus/upberth)\n\n\
         COMMANDS:\n\
         \thealth                                 Check Control Plane health\n\
         \twhoami                                 Show version and connected agents\n\
         \tnodes                                  List workspace nodes\n\
         \tapps                                   List workspace applications\n\
         \tdeploy <app_id> [--wait]               Trigger a deployment (and stream until done)\n\
         \trollback <app_id> <deployment_id>      Roll back to a retained release\n\
         \tlogs <deployment_id> [-f|--follow]     Fetch or stream deployment logs\n\
         \texec <app_id> [--service S] [--shell]  Open an interactive shell inside a container\n\
         \tenv pull <app_id> [--out .env]         Export decrypted env vars to stdout or file\n\
         \tenv push <app_id> [--file .env] [...]  Bulk upload env vars (--build-time, --plain)\n\
         \tself-update [--check] [--version vX]   Update the `upberth` CLI binary\n\
         \tupdate status                          Show Head & Agent update status\n\
         \tupdate check                           Check GitHub Releases for a newer version\n\
         \tupdate head [--version vX]             Trigger Head update via updater sidecar\n\
         \tupdate agents [--version vX]           Trigger rolling update for online agents",
        env!("CARGO_PKG_VERSION")
    );
}

fn cli_asset_filename() -> String {
    let os = match env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let arch = match env::consts::ARCH {
        "amd64" => "x86_64",
        "arm64" => "aarch64",
        other => other,
    };
    let ext = if os == "windows" { ".exe" } else { "" };
    format!("upberth-{os}-{arch}{ext}")
}

fn parse_sha256sums_for_asset(contents: &str, asset_name: &str) -> Option<String> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?.to_ascii_lowercase();
        let file = parts.next()?.trim_start_matches('*').trim_start_matches("./");
        if (file == asset_name || file.ends_with(&format!("/{asset_name}")))
            && hash.len() == 64
            && hex::decode(&hash).is_ok()
        {
            return Some(hash);
        }
    }
    None
}

fn replace_executable(target: &Path, new_bytes: &[u8]) -> Result<String, String> {
    let parent = target
        .parent()
        .ok_or_else(|| "Current executable has no parent directory".to_string())?;
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("upberth");
    let staging = parent.join(format!(".{file_name}.update.tmp"));
    let backup = parent.join(format!(".{file_name}.bak"));

    std::fs::write(&staging, new_bytes)
        .map_err(|e| format!("Failed writing staged binary {}: {e}", staging.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed setting executable permissions: {e}"))?;
    }

    if backup.exists() {
        let _ = std::fs::remove_file(&backup);
    }
    std::fs::rename(target, &backup)
        .map_err(|e| format!("Failed backing up current binary: {e}"))?;
    if let Err(err) = std::fs::rename(&staging, target) {
        let _ = std::fs::rename(&backup, target);
        let _ = std::fs::remove_file(&staging);
        return Err(format!("Failed activating updated binary: {err}"));
    }
    Ok(backup.display().to_string())
}

async fn run_self_update(
    client: &reqwest::Client,
    check_only: bool,
    version_override: Option<String>,
    repo: &str,
) -> Result<(), String> {
    let current = env!("CARGO_PKG_VERSION");
    let target_version = if let Some(v) = version_override {
        v.trim().trim_start_matches('v').to_string()
    } else {
        let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let resp = client
            .get(&api_url)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", format!("upberth-cli/{current}"))
            .send()
            .await
            .map_err(|e| format!("Failed checking latest release: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("GitHub API returned HTTP {}", resp.status()));
        }
        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid GitHub API response: {e}"))?;
        body.get("tag_name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Release payload missing tag_name".to_string())?
            .trim()
            .trim_start_matches('v')
            .to_string()
    };

    if target_version == current {
        println!("upberth v{current} is already up to date.");
        return Ok(());
    }

    if check_only {
        println!("Update available: v{current} -> v{target_version}");
        println!("Run `upberth self-update` to install.");
        return Ok(());
    }

    let asset = cli_asset_filename();
    let base = format!("https://github.com/{repo}/releases/download/v{target_version}");
    let sums_url = format!("{base}/SHA256SUMS.txt");
    let bin_url = format!("{base}/{asset}");

    println!("Checking SHA256SUMS.txt for {asset} (v{target_version})...");
    let sums_resp = client
        .get(&sums_url)
        .header("User-Agent", format!("upberth-cli/{current}"))
        .send()
        .await
        .map_err(|e| format!("Failed downloading SHA256SUMS.txt: {e}"))?;
    if !sums_resp.status().is_success() {
        return Err(format!(
            "SHA256SUMS.txt request failed (HTTP {}); refusing unverified update",
            sums_resp.status()
        ));
    }
    let sums_text = sums_resp
        .text()
        .await
        .map_err(|e| format!("Failed reading SHA256SUMS.txt: {e}"))?;
    let expected_sha = parse_sha256sums_for_asset(&sums_text, &asset)
        .ok_or_else(|| format!("Checksum for {asset} not found in SHA256SUMS.txt"))?;

    println!("Downloading {bin_url}...");
    let bin_resp = client
        .get(&bin_url)
        .header("User-Agent", format!("upberth-cli/{current}"))
        .send()
        .await
        .map_err(|e| format!("Failed downloading {asset}: {e}"))?;
    if !bin_resp.status().is_success() {
        return Err(format!("Download failed (HTTP {})", bin_resp.status()));
    }
    let bytes = bin_resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading downloaded binary: {e}"))?;
    if bytes.is_empty() {
        return Err("Downloaded binary is empty".into());
    }

    let actual_sha = hex::encode(Sha256::digest(&bytes));
    if !bool::from(actual_sha.as_bytes().ct_eq(expected_sha.as_bytes())) {
        return Err(format!(
            "SHA-256 mismatch (expected {expected_sha}, got {actual_sha}); aborting"
        ));
    }

    let exe_path =
        env::current_exe().map_err(|e| format!("Failed locating current executable: {e}"))?;
    let backup = replace_executable(&exe_path, &bytes)?;
    println!(
        "Updated upberth v{current} -> v{target_version} (sha256={}, backup={backup})",
        &actual_sha[..12]
    );
    Ok(())
}

fn parse_dotenv(contents: &str) -> Result<Vec<(String, String)>, String> {
    let mut items = Vec::new();
    for (idx, raw_line) in contents.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            return Err(format!("Invalid .env line {}: expected KEY=value", idx + 1));
        };
        let key = key_raw.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("Invalid env key `{key}` on line {}", idx + 1));
        }
        let val_trimmed = val_raw.trim();
        let value = if val_trimmed.len() >= 2
            && ((val_trimmed.starts_with('"') && val_trimmed.ends_with('"'))
                || (val_trimmed.starts_with('\'') && val_trimmed.ends_with('\'')))
        {
            val_trimmed[1..val_trimmed.len() - 1].to_string()
        } else {
            val_trimmed.to_string()
        };
        items.push((key.to_string(), value));
    }
    Ok(items)
}

fn format_dotenv_value(value: &str) -> String {
    if value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || c == '#' || c == '"' || c == '\'' || c == '=')
    {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        value.to_string()
    }
}

fn build_ws_url_for_base(base_url: &str, app_id: &str, ticket: &str, shell: &str) -> String {
    let ws_base = base_url
        .trim_end_matches('/')
        .replace("https://", "wss://")
        .replace("http://", "ws://");
    let encoded_shell = shell.replace('/', "%2F");
    format!("{ws_base}/api/v1/applications/{app_id}/terminal/ws?ticket={ticket}&shell={encoded_shell}")
}

fn apply_auth(req: reqwest::RequestBuilder, api_key: Option<&str>) -> reqwest::RequestBuilder {
    match api_key {
        Some(key) => req.bearer_auth(key),
        None => req,
    }
}

fn print_sse_log_line(data: &str) {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(data) {
        let stream = val
            .get("stream")
            .and_then(|v| v.as_str())
            .unwrap_or("system");
        let line = val.get("line").and_then(|v| v.as_str()).unwrap_or(data);
        if stream == "stderr" {
            eprintln!("[err] {line}");
        } else {
            println!("{line}");
        }
    } else {
        println!("{data}");
    }
}

async fn stream_deployment_logs(
    client: &reqwest::Client,
    base_url: &str,
    api_key: Option<&str>,
    deployment_id: &str,
) -> Result<(), String> {
    let url = format!("{base_url}/api/v1/deployments/{deployment_id}/logs/stream");
    let mut resp = apply_auth(client.get(&url), api_key)
        .header("Accept", "text/event-stream")
        .send()
        .await
        .map_err(|e| format!("Failed opening log stream: {e}"))?;
    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Log stream failed: {body}"));
    }

    let mut buffer = String::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Log stream interrupted: {e}"))?
    {
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim_end_matches('\r').to_string();
            buffer.drain(..=pos);
            if let Some(data) = line.strip_prefix("data:") {
                let trimmed = data.trim();
                if !trimmed.is_empty() && trimmed != "keep-alive" {
                    print_sse_log_line(trimmed);
                }
            }
        }
    }
    Ok(())
}

async fn run_deploy_wait(
    client: &reqwest::Client,
    base_url: &str,
    api_key: Option<&str>,
    app_id: &str,
) -> Result<i32, String> {
    let resp = apply_auth(
        client.post(format!("{base_url}/api/v1/applications/{app_id}/deploy")),
        api_key,
    )
    .send()
    .await
    .map_err(|e| format!("Failed to trigger deploy: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("Deploy request failed (HTTP {status}): {text}"));
    }
    let dep: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Invalid deploy response: {e}"))?;
    let dep_id = dep
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Deploy response missing `id`".to_string())?
        .to_string();
    eprintln!("Deployment {dep_id} started; streaming logs...");

    let stream_client = client.clone();
    let stream_base = base_url.to_string();
    let stream_key = api_key.map(ToString::to_string);
    let stream_dep_id = dep_id.clone();
    let log_task = tokio::spawn(async move {
        let _ = stream_deployment_logs(
            &stream_client,
            &stream_base,
            stream_key.as_deref(),
            &stream_dep_id,
        )
        .await;
    });

    let list_url = format!("{base_url}/api/v1/applications/{app_id}/deployments");
    let final_phase = loop {
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let Ok(resp) = apply_auth(client.get(&list_url), api_key).send().await else {
            continue;
        };
        let Ok(json) = resp.json::<serde_json::Value>().await else {
            continue;
        };
        let Some(phase) = json
            .get("deployments")
            .and_then(|v| v.as_array())
            .and_then(|arr| {
                arr.iter()
                    .find(|d| d.get("id").and_then(|id| id.as_str()) == Some(dep_id.as_str()))
            })
            .and_then(|d| d.get("status"))
            .and_then(|s| s.as_str())
        else {
            continue;
        };
        if matches!(phase, "running" | "failed" | "rolled_back") {
            break phase.to_string();
        }
    };

    tokio::time::sleep(Duration::from_millis(400)).await;
    log_task.abort();
    eprintln!("Deployment {dep_id} finished with status: {final_phase}");
    Ok(if final_phase == "running" { 0 } else { 1 })
}

async fn run_exec(
    client: &reqwest::Client,
    base_url: &str,
    api_key: Option<&str>,
    app_id: &str,
    service: Option<&str>,
    shell: &str,
) -> Result<(), String> {
    let mut url = format!("{base_url}/api/v1/applications/{app_id}/terminal/ticket");
    if let Some(svc) = service {
        url.push_str(&format!("?service={svc}"));
    }
    let resp = apply_auth(client.post(&url), api_key)
        .send()
        .await
        .map_err(|e| format!("Failed requesting terminal ticket: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("Ticket request failed (HTTP {status}): {text}"));
    }
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Invalid ticket payload: {e}"))?;
    let ticket = json
        .get("ticket")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Ticket response missing `ticket`".to_string())?;
    let container = json
        .get("container_name")
        .and_then(|v| v.as_str())
        .unwrap_or("container");
    let ws_url = build_ws_url_for_base(base_url, app_id, ticket, shell);

    eprintln!("Connected to {container} ({shell}). Press Ctrl-C or type `exit` to close.");
    let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .map_err(|e| format!("WebSocket connection failed: {e}"))?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    let writer = tokio::spawn(async move {
        let mut stdin = tokio::io::stdin();
        let mut buf = [0u8; 1024];
        loop {
            match stdin.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let data = String::from_utf8_lossy(&buf[..n]).to_string();
                    if ws_tx.send(WsMessage::Text(data.into())).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = ws_tx.send(WsMessage::Close(None)).await;
    });

    let mut stdout = tokio::io::stdout();
    while let Some(msg) = ws_rx.next().await {
        match msg {
            Ok(WsMessage::Text(text)) => {
                let _ = stdout.write_all(text.as_bytes()).await;
                let _ = stdout.flush().await;
            }
            Ok(WsMessage::Binary(bin)) => {
                let _ = stdout.write_all(&bin).await;
                let _ = stdout.flush().await;
            }
            Ok(WsMessage::Close(_)) | Err(_) => break,
            _ => {}
        }
    }
    writer.abort();
    let _ = io::stdout().flush();
    Ok(())
}

async fn run_env_pull(
    client: &reqwest::Client,
    base_url: &str,
    api_key: Option<&str>,
    app_id: &str,
    out_path: Option<&str>,
) -> Result<(), String> {
    let url = format!("{base_url}/api/v1/applications/{app_id}/env?reveal=true");
    let resp = apply_auth(client.get(&url), api_key)
        .send()
        .await
        .map_err(|e| format!("Failed fetching env vars: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("env pull failed (HTTP {status}): {text}"));
    }
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Invalid env response: {e}"))?;
    let mut lines = Vec::new();
    if let Some(vars) = json.get("env_vars").and_then(|v| v.as_array()) {
        for var in vars {
            let key = var.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let value = var.get("value").and_then(|v| v.as_str()).unwrap_or("");
            if !key.is_empty() {
                lines.push(format!("{key}={}", format_dotenv_value(value)));
            }
        }
    }
    let output = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };
    if let Some(path) = out_path {
        std::fs::write(path, output).map_err(|e| format!("Failed writing {path}: {e}"))?;
        eprintln!("Wrote {} variables to {path}.", lines.len());
    } else {
        print!("{output}");
    }
    Ok(())
}

async fn run_env_push(
    client: &reqwest::Client,
    base_url: &str,
    api_key: Option<&str>,
    app_id: &str,
    file_path: &str,
    build_time: bool,
    is_secret: bool,
) -> Result<(), String> {
    let contents = std::fs::read_to_string(file_path)
        .map_err(|e| format!("Failed reading {file_path}: {e}"))?;
    let pairs = parse_dotenv(&contents)?;
    if pairs.is_empty() {
        eprintln!("No variables found in {file_path}.");
        return Ok(());
    }
    let items: Vec<serde_json::Value> = pairs
        .iter()
        .map(|(k, v)| {
            serde_json::json!({
                "key": k,
                "value": v,
                "is_build_time": build_time,
                "is_secret": is_secret,
            })
        })
        .collect();
    let url = format!("{base_url}/api/v1/applications/{app_id}/env/bulk");
    let resp = apply_auth(client.put(&url), api_key)
        .json(&serde_json::json!({ "items": items }))
        .send()
        .await
        .map_err(|e| format!("Failed uploading env vars: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("env push failed (HTTP {status}): {text}"));
    }
    eprintln!("Pushed {} variables from {file_path}.", pairs.len());
    Ok(())
}

#[tokio::main]
async fn main() {
    let cmd = match parse_args(env::args()) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(2);
        }
    };

    if matches!(cmd, Command::Help) {
        print_help();
        return;
    }

    let client = reqwest::Client::new();

    if let Command::SelfUpdate {
        check_only,
        version,
        repo,
    } = cmd
    {
        if let Err(err) = run_self_update(&client, check_only, version, &repo).await {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
        return;
    }

    let base_url = env::var("UPBERTH_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8080".into())
        .trim_end_matches('/')
        .to_string();
    let api_key = env::var("UPBERTH_API_KEY").ok().filter(|s| !s.is_empty());

    match cmd {
        Command::Deploy { app_id, wait: true } => {
            match run_deploy_wait(&client, &base_url, api_key.as_deref(), &app_id).await {
                Ok(code) => std::process::exit(code),
                Err(err) => {
                    eprintln!("error: {err}");
                    std::process::exit(1);
                }
            }
        }
        Command::Logs {
            deployment_id,
            follow: true,
        } => {
            if let Err(err) =
                stream_deployment_logs(&client, &base_url, api_key.as_deref(), &deployment_id).await
            {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
            return;
        }
        Command::Exec {
            app_id,
            service,
            shell,
        } => {
            if let Err(err) = run_exec(
                &client,
                &base_url,
                api_key.as_deref(),
                &app_id,
                service.as_deref(),
                &shell,
            )
            .await
            {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
            return;
        }
        Command::EnvPull { app_id, out } => {
            if let Err(err) = run_env_pull(
                &client,
                &base_url,
                api_key.as_deref(),
                &app_id,
                out.as_deref(),
            )
            .await
            {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
            return;
        }
        Command::EnvPush {
            app_id,
            file,
            build_time,
            is_secret,
        } => {
            if let Err(err) = run_env_push(
                &client,
                &base_url,
                api_key.as_deref(),
                &app_id,
                &file,
                build_time,
                is_secret,
            )
            .await
            {
                eprintln!("error: {err}");
                std::process::exit(1);
            }
            return;
        }
        other => {
            let (method, path, body): (reqwest::Method, String, Option<serde_json::Value>) =
                match other {
                    Command::Health => (reqwest::Method::GET, "/health".to_string(), None),
                    Command::Whoami => (
                        reqwest::Method::GET,
                        "/api/v1/system/version".to_string(),
                        None,
                    ),
                    Command::Nodes => (
                        reqwest::Method::GET,
                        "/api/v1/workspace/nodes".to_string(),
                        None,
                    ),
                    Command::Apps => (
                        reqwest::Method::GET,
                        "/api/v1/applications".to_string(),
                        None,
                    ),
                    Command::Deploy { app_id, .. } => (
                        reqwest::Method::POST,
                        format!("/api/v1/applications/{app_id}/deploy"),
                        None,
                    ),
                    Command::Rollback {
                        app_id,
                        deployment_id,
                    } => (
                        reqwest::Method::POST,
                        format!(
                            "/api/v1/applications/{app_id}/deployments/{deployment_id}/rollback"
                        ),
                        None,
                    ),
                    Command::Logs { deployment_id, .. } => (
                        reqwest::Method::GET,
                        format!("/api/v1/deployments/{deployment_id}/logs"),
                        None,
                    ),
                    Command::UpdateCheck => (
                        reqwest::Method::POST,
                        "/api/v1/system/updates/check".to_string(),
                        None,
                    ),
                    Command::UpdateStatus => (
                        reqwest::Method::GET,
                        "/api/v1/system/updates".to_string(),
                        None,
                    ),
                    Command::UpdateHead { version } => (
                        reqwest::Method::POST,
                        "/api/v1/system/updates/head".to_string(),
                        Some(serde_json::json!({ "target_version": version })),
                    ),
                    Command::UpdateAgents { version } => (
                        reqwest::Method::POST,
                        "/api/v1/system/updates/agents".to_string(),
                        Some(serde_json::json!({ "target_version": version })),
                    ),
                    _ => unreachable!(),
                };

            let mut req = apply_auth(
                client.request(method, format!("{base_url}{path}")),
                api_key.as_deref(),
            );
            if let Some(payload) = body {
                req = req.json(&payload);
            }

            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    let text = resp.text().await.unwrap_or_default();
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                        println!("{}", serde_json::to_string_pretty(&json).unwrap_or(text));
                    } else {
                        println!("{text}");
                    }
                    if !status.is_success() {
                        std::process::exit(1);
                    }
                }
                Err(err) => {
                    eprintln!("error: failed to reach {base_url}: {err}");
                    std::process::exit(1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_subcommands() {
        assert_eq!(
            parse_args(["upberth".into(), "health".into()]).unwrap(),
            Command::Health
        );
        assert_eq!(
            parse_args(["upberth".into(), "deploy".into(), "app-123".into()]).unwrap(),
            Command::Deploy {
                app_id: "app-123".into(),
                wait: false,
            }
        );
        assert_eq!(
            parse_args([
                "upberth".into(),
                "deploy".into(),
                "app-123".into(),
                "--wait".into()
            ])
            .unwrap(),
            Command::Deploy {
                app_id: "app-123".into(),
                wait: true,
            }
        );
        assert_eq!(
            parse_args(["upberth".into(), "logs".into(), "dep-1".into(), "-f".into()]).unwrap(),
            Command::Logs {
                deployment_id: "dep-1".into(),
                follow: true,
            }
        );
        assert_eq!(
            parse_args([
                "upberth".into(),
                "exec".into(),
                "app-1".into(),
                "--service".into(),
                "api".into(),
                "--shell".into(),
                "/bin/bash".into(),
            ])
            .unwrap(),
            Command::Exec {
                app_id: "app-1".into(),
                service: Some("api".into()),
                shell: "/bin/bash".into(),
            }
        );
        assert_eq!(
            parse_args([
                "upberth".into(),
                "env".into(),
                "push".into(),
                "app-1".into(),
                "--file".into(),
                ".env.prod".into(),
                "--build-time".into(),
            ])
            .unwrap(),
            Command::EnvPush {
                app_id: "app-1".into(),
                file: ".env.prod".into(),
                build_time: true,
                is_secret: true,
            }
        );
        assert_eq!(
            parse_dotenv("# comment\nexport FOO=\"bar baz\"\nPORT=3000\n").unwrap(),
            vec![
                ("FOO".to_string(), "bar baz".to_string()),
                ("PORT".to_string(), "3000".to_string()),
            ]
        );
        assert_eq!(
            parse_args([
                "upberth".into(),
                "rollback".into(),
                "app-1".into(),
                "dep-2".into()
            ])
            .unwrap(),
            Command::Rollback {
                app_id: "app-1".into(),
                deployment_id: "dep-2".into()
            }
        );
        assert_eq!(
            parse_args(["upberth".into(), "self-update".into(), "--check".into()]).unwrap(),
            Command::SelfUpdate {
                check_only: true,
                version: None,
                repo: "Nxdus/upberth".into(),
            }
        );
        assert_eq!(
            parse_args([
                "upberth".into(),
                "update".into(),
                "head".into(),
                "--version".into(),
                "0.1.2".into(),
            ])
            .unwrap(),
            Command::UpdateHead {
                version: Some("0.1.2".into())
            }
        );
        assert!(parse_args(["upberth".into(), "deploy".into()]).is_err());
        assert!(parse_args(["upberth".into(), "update".into(), "bogus".into()]).is_err());
    }

    #[test]
    fn parses_sha256sums_for_cli_asset() {
        let sample = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc  upberth-linux-x86_64\n";
        assert_eq!(
            parse_sha256sums_for_asset(sample, "upberth-linux-x86_64").unwrap(),
            "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"
        );
        assert!(parse_sha256sums_for_asset(sample, "missing").is_none());
    }
}
