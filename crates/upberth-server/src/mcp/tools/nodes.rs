use axum::http::Method;
use serde_json::{json, Value};

use crate::mcp::{
    auth::McpAuthContext,
    response::{api_err_to_tool, bound_log_text, err_tool, invoke_api, invoke_api_raw, ok_json, url_encode, MAX_LOG_BYTES},
    tools::{opt_str, opt_u64, req_str},
};
use crate::state::AppState;

pub async fn handle_nodes(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
) -> rmcp::model::CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let payload = args.get("payload").cloned();
    match action {
        // Always use workspace-scoped endpoint (never unauthenticated /api/v1/nodes)
        "list" => invoke_api(state, auth, Method::GET, "/api/v1/workspace/nodes", None).await,
        "enroll_token" => {
            match invoke_api_raw(
                state,
                auth,
                Method::POST,
                "/api/v1/nodes/enroll-token",
                payload.or_else(|| Some(json!({}))),
            )
            .await
            {
                Ok((s, mut v)) if s.is_success() => {
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert("sensitive".into(), json!(true));
                    }
                    ok_json(v)
                }
                Ok((s, v)) => api_err_to_tool(s, v),
                Err(e) => e,
            }
        }
        "update_agent" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/nodes/{}/update-agent", url_encode(node_id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        "mtls_cert_bind" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/nodes/{}/mtls-cert", url_encode(node_id)),
                payload,
            )
            .await
        }
        "metrics" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let range = opt_str(args, "range").unwrap_or("1h");
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!(
                    "/api/v1/nodes/{}/metrics?range={}",
                    url_encode(node_id),
                    url_encode(range)
                ),
                None,
            )
            .await
        }
        "routes" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/nodes/{}/routes", url_encode(node_id)),
                None,
            )
            .await
        }
        "proxy_reconcile" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/nodes/{}/proxy/reconcile", url_encode(node_id)),
                payload,
            )
            .await
        }
        "proxy_control" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let sub = match req_str(args, "proxy_action") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!(
                    "/api/v1/nodes/{}/proxy/{}",
                    url_encode(node_id),
                    url_encode(sub)
                ),
                payload,
            )
            .await
        }
        "tailscale_control" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let sub = match req_str(args, "tailscale_action") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!(
                    "/api/v1/nodes/{}/tailscale/{}",
                    url_encode(node_id),
                    url_encode(sub)
                ),
                payload,
            )
            .await
        }
        "cleanup_policy_get" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/nodes/{}/cleanup-policy", url_encode(node_id)),
                None,
            )
            .await
        }
        "cleanup_policy_set" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::PUT,
                &format!("/api/v1/nodes/{}/cleanup-policy", url_encode(node_id)),
                payload,
            )
            .await
        }
        "prune" => {
            let node_id = match req_str(args, "node_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/nodes/{}/prune", url_encode(node_id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_nodes action: {action}")),
    }
}

pub async fn handle_node_host(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
) -> rmcp::model::CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let node_id = match req_str(args, "node_id") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let payload = args.get("payload").cloned();
    match action {
        "containers_list" => {
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/nodes/{}/containers", url_encode(node_id)),
                None,
            )
            .await
        }
        "container_action" => {
            let tail = opt_u64(args, "tail").unwrap_or(200).clamp(1, 2000) as usize;
            match invoke_api_raw(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/nodes/{}/containers/action", url_encode(node_id)),
                payload,
            )
            .await
            {
                Ok((s, mut v)) if s.is_success() => {
                    if let Some(out) = v.get("output").and_then(Value::as_str).map(String::from) {
                        let (bounded, truncated) = bound_log_text(&out, tail, MAX_LOG_BYTES);
                        if let Some(obj) = v.as_object_mut() {
                            obj.insert("output".into(), Value::String(bounded));
                            if truncated {
                                obj.insert("truncated".into(), Value::Bool(true));
                            }
                        }
                    }
                    ok_json(v)
                }
                Ok((s, v)) => api_err_to_tool(s, v),
                Err(e) => e,
            }
        }
        "fans_get" => {
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/nodes/{}/fans", url_encode(node_id)),
                None,
            )
            .await
        }
        "fans_control" => {
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/nodes/{}/fans", url_encode(node_id)),
                payload,
            )
            .await
        }
        "fan_curves_get" => {
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/nodes/{}/fan-curves", url_encode(node_id)),
                None,
            )
            .await
        }
        "fan_curves_set" => {
            invoke_api(
                state,
                auth,
                Method::PUT,
                &format!("/api/v1/nodes/{}/fan-curves", url_encode(node_id)),
                payload,
            )
            .await
        }
        "ports_list" => {
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/nodes/{}/ports", url_encode(node_id)),
                None,
            )
            .await
        }
        "ports_check" => {
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/nodes/{}/ports/check", url_encode(node_id)),
                payload,
            )
            .await
        }
        "ports_suggest" => {
            let count = opt_u64(args, "count").unwrap_or(1);
            let port = opt_u64(args, "port")
                .map(|p| p.to_string())
                .or_else(|| opt_str(args, "preferred").map(String::from))
                .unwrap_or_else(|| "8080".to_string());
            let mut qs = format!("?port={}&count={count}", url_encode(&port));
            if let Some(proto) = opt_str(args, "protocol") {
                qs.push_str(&format!("&protocol={}", url_encode(proto)));
            }
            if let Some(host_ip) = opt_str(args, "host_ip") {
                qs.push_str(&format!("&host_ip={}", url_encode(host_ip)));
            }
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/nodes/{}/ports/suggest{qs}", url_encode(node_id)),
                None,
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_node_host action: {action}")),
    }
}
