use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use upberth_protocol::{AgentUpdateCommand, AgentUpdateResponse};

fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<String, String> {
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

pub async fn run_self_update(cmd: AgentUpdateCommand) -> AgentUpdateResponse {
    let previous_version = env!("CARGO_PKG_VERSION").to_string();
    let url = cmd.download_url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return AgentUpdateResponse {
            request_id: cmd.request_id,
            success: false,
            previous_version,
            target_version: cmd.target_version,
            message: String::new(),
            error: Some("Download URL must start with http:// or https://".into()),
        };
    }

    let resp = match reqwest::Client::new().get(url).send().await {
        Ok(r) => r,
        Err(err) => {
            return AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some(format!("Failed downloading agent binary: {err}")),
            };
        }
    };
    if !resp.status().is_success() {
        return AgentUpdateResponse {
            request_id: cmd.request_id,
            success: false,
            previous_version,
            target_version: cmd.target_version,
            message: String::new(),
            error: Some(format!("Download returned HTTP {}", resp.status())),
        };
    }

    let bytes = match resp.bytes().await {
        Ok(b) if !b.is_empty() => b,
        Ok(_) => {
            return AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some("Downloaded agent binary is empty".into()),
            };
        }
        Err(err) => {
            return AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some(format!("Failed reading downloaded binary: {err}")),
            };
        }
    };

    let actual_sha = if let Some(expected) = cmd.sha256.as_deref().filter(|s| !s.trim().is_empty()) {
        match verify_sha256(&bytes, expected) {
            Ok(h) => h,
            Err(err) => {
                return AgentUpdateResponse {
                    request_id: cmd.request_id,
                    success: false,
                    previous_version,
                    target_version: cmd.target_version,
                    message: String::new(),
                    error: Some(err),
                };
            }
        }
    } else {
        hex::encode(Sha256::digest(&bytes))
    };

    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(err) => {
            return AgentUpdateResponse {
                request_id: cmd.request_id,
                success: false,
                previous_version,
                target_version: cmd.target_version,
                message: String::new(),
                error: Some(format!("Could not locate current executable: {err}")),
            };
        }
    };

    match replace_executable(&exe_path, &bytes) {
        Ok(backup) => AgentUpdateResponse {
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
        Err(err) => AgentUpdateResponse {
            request_id: cmd.request_id,
            success: false,
            previous_version,
            target_version: cmd.target_version,
            message: String::new(),
            error: Some(err),
        },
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
        assert!(verify_sha256(data, "0000000000000000000000000000000000000000000000000000000000000000").is_err());
        assert!(verify_sha256(data, "not-hex").is_err());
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
