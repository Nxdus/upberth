pub mod auth;
pub mod prompts;
pub mod resources;
pub mod response;
pub mod skill;
pub mod tools;

use std::sync::Arc;

use axum::{
    http::request::Parts,
    middleware,
    routing::get,
    Router,
};
use rmcp::{
    model::{
        Implementation, CallToolRequestParams, CallToolResponse, GetPromptRequestParams,
        GetPromptResponse, ListPromptsResult, ListResourceTemplatesResult, ListResourcesResult,
        ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse,
        ServerCapabilities, ServerConfig,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    },
    ErrorData as McpError, RoleServer, ServerHandler,
};
use serde_json::Value;

use crate::{mcp::auth::McpAuthContext, state::AppState};

#[derive(Clone)]
pub struct UpberthMcpServer {
    state: AppState,
}

impl UpberthMcpServer {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    fn auth_from_context(context: &RequestContext<RoleServer>) -> Result<McpAuthContext, McpError> {
        let parts = context
            .extensions
            .get::<Parts>()
            .ok_or_else(|| McpError::internal_error("Missing HTTP request context", None))?;
        parts
            .extensions
            .get::<McpAuthContext>()
            .cloned()
            .ok_or_else(|| McpError::internal_error("Missing authenticated MCP context", None))
    }
}

impl ServerHandler for UpberthMcpServer {
    fn get_info(&self) -> ServerConfig {
        let capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_prompts()
            .build();
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("upberth", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Upberth PaaS & Server Manager MCP Server. Read resource `upberth://skill` first for workflows, RBAC notes, secret-masking defaults, and troubleshooting recipes.",
            )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(tools::list_tools_result())
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let auth = Self::auth_from_context(&context)?;
        let args = request
            .arguments
            .map(Value::Object)
            .unwrap_or_else(|| Value::Object(Default::default()));
        match tools::dispatch(&self.state, &auth, &request.name, &args, &context).await {
            Some(result) => Ok(CallToolResponse::Complete(result)),
            None => Err(McpError::invalid_params(
                format!("Unknown tool: {}", request.name),
                None,
            )),
        }
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        Ok(resources::list_resources())
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        Ok(resources::list_resource_templates())
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let auth = Self::auth_from_context(&context)?;
        let result = resources::read_resource(&self.state, &auth, &request.uri).await?;
        Ok(ReadResourceResponse::Complete(result))
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        Ok(prompts::list_prompts())
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, McpError> {
        let result = prompts::get_prompt(&request.name, request.arguments.as_ref())?;
        Ok(GetPromptResponse::Complete(result))
    }
}

fn allowed_hosts_for(public_url: &str) -> Vec<String> {
    let mut hosts = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "[::1]".to_string(),
        "0.0.0.0".to_string(),
    ];
    if let Ok(url) = reqwest::Url::parse(public_url) {
        if let Some(host) = url.host_str() {
            hosts.push(host.to_string());
            if let Some(port) = url.port() {
                hosts.push(format!("{host}:{port}"));
            }
        }
    }
    if let Ok(extra) = std::env::var("UPBERTH_MCP_ALLOWED_HOSTS") {
        for item in extra.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            hosts.push(item.to_string());
        }
    }
    hosts
}

pub fn mcp_router(state: AppState) -> Router<AppState> {
    let allowed_hosts = allowed_hosts_for(&state.config.public_url);
    let mut config = StreamableHttpServerConfig::default();
    config.legacy_session_mode = false;
    config.json_response = true;
    config.allowed_hosts = allowed_hosts;

    let factory_state = state.clone();
    let mcp_service = StreamableHttpService::new(
        move || Ok(UpberthMcpServer::new(factory_state.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    );

    let protected = Router::new()
        .route_service("/mcp", mcp_service)
        .layer(middleware::from_fn_with_state(
            state,
            auth::require_mcp_auth,
        ));

    Router::new()
        .route("/api/v1/mcp/skill", get(skill::get_skill))
        .route("/api/v1/mcp/skill/{section}", get(skill::get_skill_section))
        .merge(protected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_all_20_domain_tools() {
        let list = tools::list_tools_result();
        assert_eq!(list.tools.len(), 20);
        let names: Vec<&str> = list.tools.iter().map(|t| t.name.as_ref()).collect();
        for expected in [
            "upberth_system",
            "upberth_workspaces",
            "upberth_members",
            "upberth_api_keys",
            "upberth_audit",
            "upberth_nodes",
            "upberth_node_host",
            "upberth_projects",
            "upberth_applications",
            "upberth_app_runtime",
            "upberth_app_config",
            "upberth_app_jobs",
            "upberth_routes_domains",
            "upberth_templates",
            "upberth_services",
            "upberth_deployments",
            "upberth_backups",
            "upberth_git",
            "upberth_registries",
            "upberth_observability",
        ] {
            assert!(names.contains(&expected), "Missing tool: {expected}");
        }
    }

    #[test]
    fn skill_bundle_and_zip_work() {
        assert!(skill::main_skill_markdown().contains("name: upberth"));
        assert!(skill::reference_markdown("clients").is_some());
        let zip = skill::build_stored_zip(vec![("a.txt", b"hello")]);
        assert!(zip.starts_with(b"PK\x03\x04"));
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"));
    }

    #[tokio::test]
    async fn end_to_end_mcp_pat_oauth_skill_and_rbac() {
        use axum::{
            body::{to_bytes, Body},
            http::{header, Method, Request, StatusCode},
        };
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        use serde_json::{json, Value};
        use sha2::{Digest, Sha256};
        use tower::ServiceExt;

        let config = crate::config::ServerConfig::test_default();
        let repo = crate::repo::Repository::in_memory();
        let state = AppState::new(config, repo);
        let app = crate::build_router(state.clone());

        // 1. Unauthenticated /mcp returns 401 with RFC 9728 WWW-Authenticate header
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/mcp")
                    .header(header::HOST, "127.0.0.1:8080")
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::ACCEPT, "application/json, text/event-stream")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        let www = res
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(www.contains("/.well-known/oauth-protected-resource"));

        // 2. OAuth discovery metadata endpoints work
        let prm = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/.well-known/oauth-protected-resource")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(prm.status(), StatusCode::OK);
        let prm_json: Value =
            serde_json::from_slice(&to_bytes(prm.into_body(), 1024 * 64).await.unwrap()).unwrap();
        assert_eq!(prm_json["resource"], "http://127.0.0.1:8080/mcp");

        // 3. Skill HTTP endpoints work (markdown, json, zip)
        let sk_json = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/mcp/skill?format=json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sk_json.status(), StatusCode::OK);
        let sk_val: Value =
            serde_json::from_slice(&to_bytes(sk_json.into_body(), 1024 * 256).await.unwrap())
                .unwrap();
        assert_eq!(sk_val["files"].as_array().unwrap().len(), 6);

        let sk_zip = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/mcp/skill?format=zip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sk_zip.status(), StatusCode::OK);
        assert_eq!(
            sk_zip.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/zip"
        );
        let zip_bytes = to_bytes(sk_zip.into_body(), 1024 * 512).await.unwrap();
        assert!(zip_bytes.starts_with(b"PK\x03\x04"));

        // 4. Bootstrap owner user & mint a PAT
        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "email": "owner@example.com",
                            "display_name": "Owner",
                            "password": "very-strong-password-123",
                            "workspace_name": "Primary"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(setup_res.status(), StatusCode::OK);
        let cookie = setup_res
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        let key_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/api-keys")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "name": "mcp-test", "role": "owner" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(key_res.status(), StatusCode::CREATED);
        let key_val: Value =
            serde_json::from_slice(&to_bytes(key_res.into_body(), 1024 * 64).await.unwrap())
                .unwrap();
        let pat = key_val["secret"].as_str().unwrap().to_string();

        // 5. MCP initialize + tools/list + tools/call + resources/read using PAT
        let mcp_post = |app: Router, bearer: String, payload: Value| async move {
            let resp = app
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/mcp")
                        .header(header::HOST, "127.0.0.1:8080")
                        .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
                        .header(header::CONTENT_TYPE, "application/json")
                        .header(header::ACCEPT, "application/json, text/event-stream")
                        .body(Body::from(payload.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = resp.status();
            let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
            let text = String::from_utf8_lossy(&bytes).to_string();
            (status, text)
        };

        let (st, init_body) = mcp_post(
            app.clone(),
            pat.clone(),
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": { "name": "test-client", "version": "1.0.0" }
                }
            }),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "MCP initialize failed: {init_body}");
        assert!(init_body.contains("upberth"), "init body: {init_body}");

        let (st, list_body) = mcp_post(
            app.clone(),
            pat.clone(),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list",
                "params": {}
            }),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "MCP tools/list failed: {list_body}");
        assert!(list_body.contains("upberth_app_runtime"));
        assert!(list_body.contains("upberth_routes_domains"));

        let (st, call_body) = mcp_post(
            app.clone(),
            pat.clone(),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "upberth_system",
                    "arguments": { "action": "health" }
                }
            }),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "MCP tools/call failed: {call_body}");
        assert!(call_body.contains("upberth-server"), "call body: {call_body}");

        let (st, skill_res_body) = mcp_post(
            app.clone(),
            pat.clone(),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "resources/read",
                "params": { "uri": "upberth://skill" }
            }),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "MCP resources/read failed: {skill_res_body}");
        assert!(skill_res_body.contains("Upberth MCP Operator Skill"));

        // 6. Full OAuth 2.1 DCR -> authorize decision -> token exchange -> /mcp -> revoke -> 401
        let dcr_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/oauth/register")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "client_name": "Claude Web Test",
                            "redirect_uris": ["https://claude.ai/api/mcp/auth_callback"]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dcr_res.status(), StatusCode::CREATED);
        let dcr_val: Value =
            serde_json::from_slice(&to_bytes(dcr_res.into_body(), 1024 * 64).await.unwrap())
                .unwrap();
        let client_id = dcr_val["client_id"].as_str().unwrap().to_string();

        let verifier = "b".repeat(64);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let dec_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/oauth/authorize/decision")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "approved": true,
                            "client_id": client_id,
                            "redirect_uri": "https://claude.ai/api/mcp/auth_callback",
                            "code_challenge": challenge,
                            "state": "xyz123"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dec_res.status(), StatusCode::OK);
        let dec_val: Value =
            serde_json::from_slice(&to_bytes(dec_res.into_body(), 1024 * 64).await.unwrap())
                .unwrap();
        let redirect_url = reqwest::Url::parse(dec_val["redirect_url"].as_str().unwrap()).unwrap();
        let code = redirect_url
            .query_pairs()
            .find(|(k, _)| k == "code")
            .unwrap()
            .1
            .to_string();

        let form_body = format!(
            "grant_type=authorization_code&code={code}&redirect_uri=https://claude.ai/api/mcp/auth_callback&client_id={client_id}&code_verifier={verifier}"
        );
        let tok_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/oauth/token")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(form_body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tok_res.status(), StatusCode::OK);
        let tok_val: Value =
            serde_json::from_slice(&to_bytes(tok_res.into_body(), 1024 * 64).await.unwrap())
                .unwrap();
        let oauth_access = tok_val["access_token"].as_str().unwrap().to_string();
        assert!(oauth_access.starts_with("ub_oauth_"));

        let (st, oauth_call) = mcp_post(
            app.clone(),
            oauth_access.clone(),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "upberth_templates",
                    "arguments": { "action": "list", "query": "postgres" }
                }
            }),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "OAuth MCP call failed: {oauth_call}");
        assert!(oauth_call.contains("templates"));

        // List connected clients, revoke grant, confirm /mcp immediately returns 401
        let clients_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/oauth/clients")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(clients_res.status(), StatusCode::OK);
        let clients_val: Value =
            serde_json::from_slice(&to_bytes(clients_res.into_body(), 1024 * 64).await.unwrap())
                .unwrap();
        let grant_id = clients_val["clients"][0]["grant_id"].as_str().unwrap();

        let rev_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!("/api/v1/oauth/clients/{grant_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rev_res.status(), StatusCode::NO_CONTENT);

        let (st_after, _) = mcp_post(
            app.clone(),
            oauth_access,
            json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/list", "params": {} }),
        )
        .await;
        assert_eq!(st_after, StatusCode::UNAUTHORIZED);

        // 7. RBAC hardening: viewer API key gets 403 on hardened mutating endpoints
        let viewer_key_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/api-keys")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({ "name": "viewer-key", "role": "viewer" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let viewer_key_val: Value = serde_json::from_slice(
            &to_bytes(viewer_key_res.into_body(), 1024 * 64)
                .await
                .unwrap(),
        )
        .unwrap();
        let viewer_pat = viewer_key_val["secret"].as_str().unwrap();

        for (method, path, body) in [
            (Method::POST, "/api/v1/registries", json!({ "name": "r", "server": "ghcr.io", "username": "u", "password": "p" })),
            (Method::POST, "/api/v1/git/deploy-keys", json!({ "name": "k", "private_key": "pk" })),
            (Method::PUT, "/api/v1/domains/settings", json!({ "panel_domain": "panel.example.com" })),
            (Method::POST, "/api/v1/uptime/checks", json!({ "name": "u", "url": "https://example.com" })),
        ] {
            let r = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header(header::AUTHORIZATION, format!("Bearer {viewer_pat}"))
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(body.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::FORBIDDEN, "Expected 403 for viewer on {path}");
        }
    }
}
