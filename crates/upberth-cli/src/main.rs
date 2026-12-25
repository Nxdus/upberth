use std::{env, path::Path};

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Health,
    Whoami,
    Nodes,
    Apps,
    Deploy { app_id: String },
    Rollback { app_id: String, deployment_id: String },
    Logs { deployment_id: String },
    SelfUpdate {
        check_only: bool,
        version: Option<String>,
        repo: String,
    },
    UpdateCheck,
    UpdateStatus,
    UpdateHead { version: Option<String> },
    UpdateAgents { version: Option<String> },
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
                .cloned()
                .ok_or_else(|| "Usage: upberth deploy <app_id>".to_string())?;
            Ok(Command::Deploy { app_id })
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
                .cloned()
                .ok_or_else(|| "Usage: upberth logs <deployment_id>".to_string())?;
            Ok(Command::Logs { deployment_id })
        }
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
         \tdeploy <app_id>                        Trigger a deployment\n\
         \trollback <app_id> <deployment_id>      Roll back to a retained release\n\
         \tlogs <deployment_id>                   Fetch deployment logs\n\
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

    let (method, path, body): (reqwest::Method, String, Option<serde_json::Value>) = match cmd {
        Command::Health => (reqwest::Method::GET, "/health".to_string(), None),
        Command::Whoami => (reqwest::Method::GET, "/api/v1/system/version".to_string(), None),
        Command::Nodes => (reqwest::Method::GET, "/api/v1/workspace/nodes".to_string(), None),
        Command::Apps => (reqwest::Method::GET, "/api/v1/applications".to_string(), None),
        Command::Deploy { app_id } => (
            reqwest::Method::POST,
            format!("/api/v1/applications/{app_id}/deploy"),
            None,
        ),
        Command::Rollback {
            app_id,
            deployment_id,
        } => (
            reqwest::Method::POST,
            format!("/api/v1/applications/{app_id}/deployments/{deployment_id}/rollback"),
            None,
        ),
        Command::Logs { deployment_id } => (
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
        Command::Help | Command::SelfUpdate { .. } => unreachable!(),
    };

    let mut req = client.request(method, format!("{base_url}{path}"));
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }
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
                app_id: "app-123".into()
            }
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
