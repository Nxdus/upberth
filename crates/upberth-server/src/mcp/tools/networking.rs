use axum::http::Method;
use rmcp::model::CallToolResult;
use serde_json::{json, Value};

use crate::mcp::{
    auth::McpAuthContext,
    response::{api_err_to_tool, err_tool, invoke_api, invoke_api_raw, ok_json, url_encode},
    tools::{opt_str, req_str},
};
use crate::state::AppState;

pub async fn handle_routes_domains(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
) -> CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let payload = args.get("payload").cloned();
    match action {
        "routes_list" => {
            let app_id = match req_str(args, "application_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/applications/{}/routes", url_encode(app_id)),
                None,
            )
            .await
        }
        "route_create" => {
            let app_id = match req_str(args, "application_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/applications/{}/routes", url_encode(app_id)),
                payload,
            )
            .await
        }
        "route_update" => {
            let app_id = match req_str(args, "application_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let route_id = match req_str(args, "route_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::PATCH,
                &format!(
                    "/api/v1/applications/{}/routes/{}",
                    url_encode(app_id),
                    url_encode(route_id)
                ),
                payload,
            )
            .await
        }
        "route_delete" => {
            let app_id = match req_str(args, "application_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let route_id = match req_str(args, "route_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!(
                    "/api/v1/applications/{}/routes/{}",
                    url_encode(app_id),
                    url_encode(route_id)
                ),
                None,
            )
            .await
        }
        "domain_settings_get" => invoke_api(state, auth, Method::GET, "/api/v1/domains/settings", None).await,
        "domain_settings_set" => invoke_api(state, auth, Method::PUT, "/api/v1/domains/settings", payload).await,
        "detect_ip" => invoke_api(state, auth, Method::GET, "/api/v1/domains/detect-ip", None).await,
        "dns_status" => {
            let host = match req_str(args, "host") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/domains/status?host={}", url_encode(host)),
                None,
            )
            .await
        }
        "dns_verify" => invoke_api(state, auth, Method::POST, "/api/v1/domains/verify", payload).await,
        "domain_connect_status" => {
            invoke_api(state, auth, Method::GET, "/api/v1/domains/connect", None).await
        }
        "domain_connect_sign" => {
            invoke_api(state, auth, Method::POST, "/api/v1/domains/connect", payload).await
        }
        _ => err_tool(
            400,
            "invalid_action",
            format!("Unknown upberth_routes_domains action: {action}"),
        ),
    }
}

pub async fn handle_templates(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
) -> CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let payload = args.get("payload").cloned();
    match action {
        "list" | "get" => {
            let (s, v) = match invoke_api_raw(state, auth, Method::GET, "/api/v1/templates", None).await {
                Ok(res) => res,
                Err(e) => return e,
            };
            if !s.is_success() {
                return api_err_to_tool(s, v);
            }
            let items = v
                .get("templates")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if action == "get" {
                let tid = match req_str(args, "template_id") {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                return match items
                    .into_iter()
                    .find(|t| t.get("id").and_then(Value::as_str) == Some(tid))
                {
                    Some(t) => ok_json(t),
                    None => err_tool(404, "not_found", format!("Template not found: {tid}")),
                };
            }
            let query = opt_str(args, "query").map(|q| q.to_ascii_lowercase());
            let category = opt_str(args, "category").map(|c| c.to_ascii_lowercase());
            let filtered: Vec<Value> = items
                .into_iter()
                .filter(|t| {
                    if let Some(ref cat) = category {
                        let tc = t
                            .get("category")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if !tc.contains(cat) {
                            return false;
                        }
                    }
                    if let Some(ref q) = query {
                        let hay = format!(
                            "{} {} {}",
                            t.get("id").and_then(Value::as_str).unwrap_or(""),
                            t.get("name").and_then(Value::as_str).unwrap_or(""),
                            t.get("description").and_then(Value::as_str).unwrap_or(""),
                        )
                        .to_ascii_lowercase();
                        if !hay.contains(q) {
                            return false;
                        }
                    }
                    true
                })
                .map(|t| {
                    json!({
                        "id": t.get("id"),
                        "name": t.get("name"),
                        "category": t.get("category"),
                        "description": t.get("description"),
                        "requires_domain": t.get("requires_domain"),
                        "kind": t.get("kind"),
                    })
                })
                .collect();
            ok_json(json!({ "count": filtered.len(), "templates": filtered }))
        }
        "check_ports" => {
            let tid = match req_str(args, "template_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/templates/{}/check-ports", url_encode(tid)),
                payload,
            )
            .await
        }
        "deploy" => {
            let tid = match req_str(args, "template_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/templates/{}/deploy", url_encode(tid)),
                payload,
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_templates action: {action}")),
    }
}
