use axum::http::Method;
use rmcp::{
    model::{
        ListResourceTemplatesResult, ListResourcesResult, ReadResourceResult, Resource,
        ResourceContents, ResourceTemplate,
    },
    ErrorData as McpError,
};
use serde_json::json;

use crate::{
    mcp::{
        auth::McpAuthContext,
        response::{invoke_api_raw, url_encode},
        skill,
    },
    state::AppState,
};

pub fn list_resources() -> ListResourcesResult {
    let mut resources = vec![
        make_resource("upberth://skill", "Upberth Skill", "Complete Upberth MCP operator guide (SKILL.md)", "text/markdown"),
        make_resource("upberth://templates", "App Templates Catalog", "Compact index of Upberth's one-click application templates", "application/json"),
        make_resource("upberth://workspace/overview", "Workspace Overview", "Live snapshot of nodes, projects, applications, services, deployments, and active alerts", "application/json"),
        make_resource("upberth://system/version", "System Version", "Upberth server version, protocol version, and MCP endpoint info", "application/json"),
    ];
    for file in skill::SKILL_FILES.iter().skip(1) {
        if let Some(section) = file.section {
            resources.push(make_resource(
                format!("upberth://skill/{section}"),
                file.title,
                format!("Upberth skill reference guide: {section}"),
                "text/markdown",
            ));
        }
    }
    ListResourcesResult {
        resources,
        next_cursor: None,
        meta: None,
        result_type: None,
        ttl_ms: None,
        cache_scope: None,
    }
}

pub fn list_resource_templates() -> ListResourceTemplatesResult {
    let mut tpl = ResourceTemplate::new("upberth://skill/{section}", "Upberth Skill Reference");
    tpl.title = Some("Upberth Skill Reference".into());
    tpl.description = Some(
        "Read a specific Upberth skill reference markdown guide (clients, deploy-and-runtime, env-and-secrets, domains-and-networking, ops-backups-and-alerts)."
            .into(),
    );
    tpl.mime_type = Some("text/markdown".into());
    ListResourceTemplatesResult {
        resource_templates: vec![tpl],
        next_cursor: None,
        meta: None,
        result_type: None,
        ttl_ms: None,
        cache_scope: None,
    }
}

fn make_resource(
    uri: impl Into<String>,
    name: impl Into<String>,
    description: impl Into<String>,
    mime_type: impl Into<String>,
) -> Resource {
    let mut r = Resource::new(uri, name);
    r.description = Some(description.into());
    r.mime_type = Some(mime_type.into());
    r
}

fn text_resource_result(uri: &str, mime_type: &str, text: String) -> ReadResourceResult {
    ReadResourceResult::new(vec![ResourceContents::TextResourceContents {
        uri: uri.into(),
        mime_type: Some(mime_type.into()),
        text,
        meta: None,
    }])
}

pub async fn read_resource(
    state: &AppState,
    auth: &McpAuthContext,
    uri: &str,
) -> Result<ReadResourceResult, McpError> {
    if uri == "upberth://skill" {
        return Ok(text_resource_result(
            uri,
            "text/markdown",
            skill::main_skill_markdown().to_string(),
        ));
    }
    if let Some(section) = uri.strip_prefix("upberth://skill/") {
        let Some(content) = skill::reference_markdown(section) else {
            return Err(McpError::resource_not_found(
                format!("Unknown skill section: {section}"),
                None,
            ));
        };
        return Ok(text_resource_result(uri, "text/markdown", content.to_string()));
    }
    if uri == "upberth://templates" {
        match invoke_api_raw(state, auth, Method::GET, "/api/v1/templates", None).await {
            Ok((status, value)) if status.is_success() => {
                let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
                return Ok(text_resource_result(uri, "application/json", text));
            }
            Ok((_, value)) => {
                return Err(McpError::internal_error(value.to_string(), None));
            }
            Err(_) => {
                return Err(McpError::internal_error("Failed loading templates catalog", None));
            }
        }
    }
    if uri == "upberth://system/version" {
        let public_url = state.config.public_url.trim_end_matches('/');
        let version_info = invoke_api_raw(state, auth, Method::GET, "/api/v1/system/version", None)
            .await
            .ok()
            .filter(|(s, _)| s.is_success())
            .map(|(_, v)| v)
            .unwrap_or_else(|| json!({ "version": env!("CARGO_PKG_VERSION") }));
        let payload = json!({
            "server": version_info,
            "mcp_url": format!("{public_url}/mcp"),
            "skill_url": format!("{public_url}/api/v1/mcp/skill"),
            "connected_nodes": state.online_node_count().await,
        });
        return Ok(text_resource_result(
            uri,
            "application/json",
            serde_json::to_string_pretty(&payload).unwrap_or_default(),
        ));
    }
    if uri == "upberth://workspace/overview" {
        let deps_path = format!("/api/v1/deployments?limit={}", url_encode("10"));
        let (nodes, projects, apps, services, alerts, deployments) = tokio::join!(
            invoke_api_raw(state, auth, Method::GET, "/api/v1/workspace/nodes", None),
            invoke_api_raw(state, auth, Method::GET, "/api/v1/projects", None),
            invoke_api_raw(state, auth, Method::GET, "/api/v1/applications", None),
            invoke_api_raw(state, auth, Method::GET, "/api/v1/services", None),
            invoke_api_raw(state, auth, Method::GET, "/api/v1/alerts/incidents", None),
            invoke_api_raw(state, auth, Method::GET, &deps_path, None),
        );
        let unwrap = |r: Result<(axum::http::StatusCode, serde_json::Value), _>| {
            r.ok()
                .filter(|(s, _)| s.is_success())
                .map(|(_, v)| v)
                .unwrap_or_else(|| json!(null))
        };
        let payload = json!({
            "workspace": auth.session.workspace,
            "user": auth.session.user,
            "nodes": unwrap(nodes),
            "projects": unwrap(projects),
            "applications": unwrap(apps),
            "services": unwrap(services),
            "active_incidents": unwrap(alerts),
            "recent_deployments": unwrap(deployments),
        });
        let text = serde_json::to_string_pretty(&payload).unwrap_or_default();
        return Ok(text_resource_result(uri, "application/json", text));
    }

    Err(McpError::resource_not_found(
        format!("Unknown resource URI: {uri}"),
        None,
    ))
}
