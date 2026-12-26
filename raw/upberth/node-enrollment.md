# Upberth node enrollment

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/crates/upberth-server/src/routes.rs
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** crates/upberth-server/src/routes.rs (lines 181–342, verbatim excerpt)

```rust
    pub expires_at: DateTime<Utc>,
    pub command: String,
    pub windows_command: String,
    pub docker_command: String,
}

pub async fn create_enroll_token(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateEnrollTokenRequest>,
) -> Result<Json<CreateEnrollTokenResponse>, ApiErr> {
    let raw_token = generate_token("ub_enroll");
    let expires_at = state
        .repo
        .create_enrollment_token(
            sess.workspace.id,
            sess.user.id,
            &sha256_hex(&raw_token),
            body.node_name_hint.as_deref(),
            15,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let server_url = state.config.public_url.trim_end_matches('/');
    let clean_hint = body
        .node_name_hint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let sh_name_flag = clean_hint
        .map(|name| format!(" --name '{}'", name.replace('\'', "'\\''")))
        .unwrap_or_default();
    let ps_name_flag = clean_hint
        .map(|name| format!(" -Name '{}'", name.replace('\'', "''")))
        .unwrap_or_default();
    let docker_name_flag = clean_hint
        .map(|name| format!(" -e UPBERTH_NODE_NAME='{}'", name.replace('\'', "'\\''")))
        .unwrap_or_default();

    let command = format!(
        "curl -fsSL {server_url}/install-node.sh | sudo sh -s -- --token {raw_token}{sh_name_flag}"
    );
    let windows_command = format!(
        "& ([scriptblock]::Create((irm {server_url}/install-node.ps1))) -Token {raw_token}{ps_name_flag}"
    );
    let docker_command = format!(
        "docker run -d --name upberth-agent --restart unless-stopped -v /var/run/docker.sock:/var/run/docker.sock -v upberth_agent_data:/var/lib/upberth-agent -e UPBERTH_CONTROL_PLANE_URL={server_url} -e UPBERTH_ENROLL_TOKEN={raw_token}{docker_name_flag} ghcr.io/nxdus/upberth-agent:latest"
    );

    Ok(Json(CreateEnrollTokenResponse {
        token: raw_token,
        expires_at,
        command,
        windows_command,
        docker_command,
    }))
}

#[derive(Debug, Deserialize)]
pub struct NodeEnrollRequest {
    pub token: String,
    pub node_name: Option<String>,
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub client_cert_pem: Option<String>,
    pub cert_fingerprint_sha256: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct NodeEnrollResponse {
    pub node_id: Uuid,
    pub node_name: String,
    pub agent_token: String,
    pub ws_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cert_fingerprint_sha256: Option<String>,
}

pub async fn enroll_node(
    State(state): State<AppState>,
    Json(body): Json<NodeEnrollRequest>,
) -> Result<Json<NodeEnrollResponse>, ApiErr> {
    let raw_agent_token = generate_token("ub_node");
    let node = state
        .repo
        .enroll_node_with_token(
            &sha256_hex(&body.token),
            body.node_name.as_deref(),
            &body.hostname,
            &body.os,
            &body.arch,
            &sha256_hex(&raw_agent_token),
        )
        .await
        .map_err(|err| match err.as_str() {
            "invalid_enrollment_token" | "enrollment_token_used" | "enrollment_token_expired" => {
                err_json(StatusCode::UNAUTHORIZED, err)
            }
            _ => err_json(StatusCode::INTERNAL_SERVER_ERROR, err),
        })?;

    let bound_fingerprint = if let Some(pem) = body
        .client_cert_pem
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(crate::mtls::fingerprint_from_pem(pem).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?)
    } else if let Some(raw) = body
        .cert_fingerprint_sha256
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(
            crate::mtls::normalize_fingerprint(raw)
                .ok_or_else(|| err_json(StatusCode::BAD_REQUEST, "Invalid cert_fingerprint_sha256"))?,
        )
    } else {
        None
    };

    if let Some(fp) = bound_fingerprint.as_deref() {
        let _ = state
            .repo
            .set_node_cert_fingerprint(node.workspace_id, node.id, Some(fp))
            .await;
    }

    let ws_base = state
        .config
        .public_url
        .trim_end_matches('/')
        .replace("https://", "wss://")
        .replace("http://", "ws://");

    Ok(Json(NodeEnrollResponse {
        node_id: node.id,
        node_name: node.name,
        agent_token: raw_agent_token,
        ws_url: format!("{ws_base}/agent/ws"),
        cert_fingerprint_sha256: bound_fingerprint,
    }))
}

#[derive(Debug, Serialize)]
pub struct ProjectsResponse {
    pub projects: Vec<ProjectRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateProjectRequest {
    pub name: Option<String>,
    pub description: Option<String>,
```
