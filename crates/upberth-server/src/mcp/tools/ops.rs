use axum::http::Method;
use rmcp::model::CallToolResult;
use serde_json::{json, Value};

use crate::mcp::{
    auth::McpAuthContext,
    response::{
        api_err_to_tool, bound_log_text, err_tool, invoke_api, invoke_api_raw,
        mask_service_connection, ok_json, url_encode, MAX_LOG_BYTES,
    },
    tools::{opt_bool, opt_str, opt_u64, req_str},
};
use crate::state::AppState;

pub async fn handle_services(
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
        "list" => invoke_api(state, auth, Method::GET, "/api/v1/services", None).await,
        "create" => invoke_api(state, auth, Method::POST, "/api/v1/services", payload).await,
        "get" | "update" | "delete" | "connection" | "container_action" => {
            let id = match req_str(args, "service_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let base = format!("/api/v1/services/{}", url_encode(id));
            match action {
                "get" => invoke_api(state, auth, Method::GET, &base, None).await,
                "update" => invoke_api(state, auth, Method::PATCH, &base, payload).await,
                "delete" => invoke_api(state, auth, Method::DELETE, &base, None).await,
                "connection" => {
                    let reveal = opt_bool(args, "reveal").unwrap_or(false);
                    match invoke_api_raw(state, auth, Method::GET, &format!("{base}/connection"), None).await {
                        Ok((s, v)) if s.is_success() => {
                            if reveal {
                                state
                                    .record_audit(
                                        auth.session.workspace.id,
                                        Some(auth.session.user.id),
                                        "mcp.secret_revealed",
                                        "service",
                                        id.to_string(),
                                        json!({ "scope": "connection" }),
                                    )
                                    .await;
                            }
                            ok_json(mask_service_connection(v, reveal))
                        }
                        Ok((s, v)) => api_err_to_tool(s, v),
                        Err(e) => e,
                    }
                }
                "container_action" => {
                    let sub = match req_str(args, "container_action") {
                        Ok(v) => v,
                        Err(e) => return e,
                    };
                    let tail = opt_u64(args, "tail").unwrap_or(200).clamp(1, 2000) as usize;
                    match invoke_api_raw(
                        state,
                        auth,
                        Method::POST,
                        &format!("{base}/container/{}", url_encode(sub)),
                        payload,
                    )
                    .await
                    {
                        Ok((s, mut v)) if s.is_success() => {
                            if sub == "logs" {
                                if let Some(out) = v.get("output").and_then(Value::as_str).map(String::from) {
                                    let (bounded, truncated) = bound_log_text(&out, tail, MAX_LOG_BYTES);
                                    if let Some(obj) = v.as_object_mut() {
                                        obj.insert("output".into(), Value::String(bounded));
                                        obj.insert("truncated".into(), Value::Bool(truncated));
                                    }
                                }
                            }
                            ok_json(v)
                        }
                        Ok((s, v)) => api_err_to_tool(s, v),
                        Err(e) => e,
                    }
                }
                _ => unreachable!(),
            }
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_services action: {action}")),
    }
}

pub async fn handle_deployments(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
) -> CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    match action {
        "list" => {
            if let Some(app_id) = opt_str(args, "application_id") {
                invoke_api(
                    state,
                    auth,
                    Method::GET,
                    &format!("/api/v1/applications/{}/deployments", url_encode(app_id)),
                    None,
                )
                .await
            } else {
                let limit = opt_u64(args, "limit").unwrap_or(30);
                invoke_api(
                    state,
                    auth,
                    Method::GET,
                    &format!("/api/v1/deployments?limit={limit}"),
                    None,
                )
                .await
            }
        }
        "history" => {
            let mut qs_parts = Vec::new();
            if let Some(limit) = opt_u64(args, "limit") {
                qs_parts.push(format!("limit={limit}"));
            }
            if let Some(status) = opt_str(args, "status") {
                qs_parts.push(format!("status={}", url_encode(status)));
            }
            if let Some(app_id) = opt_str(args, "application_id") {
                qs_parts.push(format!("application_id={}", url_encode(app_id)));
            }
            let qs = if qs_parts.is_empty() {
                String::new()
            } else {
                format!("?{}", qs_parts.join("&"))
            };
            invoke_api(state, auth, Method::GET, &format!("/api/v1/deployments/history{qs}"), None).await
        }
        "get" => {
            let dep_id = match req_str(args, "deployment_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/deployments/{}", url_encode(dep_id)),
                None,
            )
            .await
        }
        "logs" => {
            let dep_id = match req_str(args, "deployment_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let tail = opt_u64(args, "tail").unwrap_or(200).clamp(1, 2000) as usize;
            match invoke_api_raw(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/deployments/{}/logs", url_encode(dep_id)),
                None,
            )
            .await
            {
                Ok((s, mut v)) if s.is_success() => {
                    if let Some(arr) = v.get("logs").and_then(Value::as_array) {
                        let total = arr.len();
                        let truncated = total > tail;
                        let slice: Vec<Value> = if truncated {
                            arr[total - tail..].to_vec()
                        } else {
                            arr.clone()
                        };
                        if let Some(obj) = v.as_object_mut() {
                            obj.insert("logs".into(), Value::Array(slice));
                            obj.insert("truncated".into(), Value::Bool(truncated));
                            obj.insert("total_lines".into(), json!(total));
                        }
                    }
                    ok_json(v)
                }
                Ok((s, v)) => api_err_to_tool(s, v),
                Err(e) => e,
            }
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_deployments action: {action}")),
    }
}

pub async fn handle_backups(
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
        "policies_list" => invoke_api(state, auth, Method::GET, "/api/v1/backups/policies", None).await,
        "policy_create" => invoke_api(state, auth, Method::POST, "/api/v1/backups/policies", payload).await,
        "policy_delete" => {
            let id = match req_str(args, "policy_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/backups/policies/{}", url_encode(id)),
                None,
            )
            .await
        }
        "policy_run" => {
            let id = match req_str(args, "policy_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/backups/policies/{}/run", url_encode(id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        "runs_list" => invoke_api(state, auth, Method::GET, "/api/v1/backups/runs", None).await,
        "restore" => {
            let id = match req_str(args, "run_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/backups/runs/{}/restore", url_encode(id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_backups action: {action}")),
    }
}

pub async fn handle_git(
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
        "connections_list" => {
            invoke_api(state, auth, Method::GET, "/api/v1/github/connections", None).await
        }
        "connection_create_pat" => {
            invoke_api(state, auth, Method::POST, "/api/v1/github/connections/pat", payload).await
        }
        "connection_delete" => {
            let id = match req_str(args, "connection_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/github/connections/{}", url_encode(id)),
                None,
            )
            .await
        }
        "app_manifest" => invoke_api(state, auth, Method::POST, "/api/v1/github/app/manifest", payload).await,
        "app_exchange" => invoke_api(state, auth, Method::POST, "/api/v1/github/app/exchange", payload).await,
        "installation_set" => {
            let id = match req_str(args, "connection_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/github/connections/{}/installation", url_encode(id)),
                payload,
            )
            .await
        }
        "sync" => {
            let id = match req_str(args, "connection_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/github/connections/{}/sync", url_encode(id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        "repos_list" => {
            let id = match req_str(args, "connection_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/github/connections/{}/repos", url_encode(id)),
                None,
            )
            .await
        }
        "repo_inspect" => {
            let id = match req_str(args, "connection_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let owner = match req_str(args, "owner") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let repo = match req_str(args, "repo") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let qs = match opt_str(args, "branch") {
                Some(b) => format!("?branch={}", url_encode(b)),
                None => String::new(),
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!(
                    "/api/v1/github/connections/{}/repos/{}/{}/inspect{qs}",
                    url_encode(id),
                    url_encode(owner),
                    url_encode(repo)
                ),
                None,
            )
            .await
        }
        "deploy_keys_list" => {
            invoke_api(state, auth, Method::GET, "/api/v1/git/deploy-keys", None).await
        }
        "deploy_key_create" => {
            invoke_api(state, auth, Method::POST, "/api/v1/git/deploy-keys", payload).await
        }
        "deploy_key_delete" => {
            let id = match req_str(args, "key_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/git/deploy-keys/{}", url_encode(id)),
                None,
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_git action: {action}")),
    }
}

pub async fn handle_registries(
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
        "list" => invoke_api(state, auth, Method::GET, "/api/v1/registries", None).await,
        "create" => invoke_api(state, auth, Method::POST, "/api/v1/registries", payload).await,
        "delete" => {
            let id = match req_str(args, "registry_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/registries/{}", url_encode(id)),
                None,
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_registries action: {action}")),
    }
}

pub async fn handle_observability(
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
        "alert_rules_list" => invoke_api(state, auth, Method::GET, "/api/v1/alerts/rules", None).await,
        "alert_rule_create" => invoke_api(state, auth, Method::POST, "/api/v1/alerts/rules", payload).await,
        "alert_rule_delete" => {
            let id = match req_str(args, "id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/alerts/rules/{}", url_encode(id)),
                None,
            )
            .await
        }
        "alert_events_list" => invoke_api(state, auth, Method::GET, "/api/v1/alerts/events", None).await,
        "alert_event_get" => {
            let id = match req_str(args, "id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/alerts/events/{}", url_encode(id)),
                None,
            )
            .await
        }
        "incidents_list" => invoke_api(state, auth, Method::GET, "/api/v1/alerts/incidents", None).await,
        "uptime_checks_list" => invoke_api(state, auth, Method::GET, "/api/v1/uptime/checks", None).await,
        "uptime_check_create" => invoke_api(state, auth, Method::POST, "/api/v1/uptime/checks", payload).await,
        "uptime_check_delete" => {
            let id = match req_str(args, "id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/uptime/checks/{}", url_encode(id)),
                None,
            )
            .await
        }
        "notification_channels_list" => {
            invoke_api(state, auth, Method::GET, "/api/v1/notifications/channels", None).await
        }
        "notification_channel_create" => {
            invoke_api(state, auth, Method::POST, "/api/v1/notifications/channels", payload).await
        }
        "notification_channel_delete" => {
            let id = match req_str(args, "id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/notifications/channels/{}", url_encode(id)),
                None,
            )
            .await
        }
        "notification_channel_test" => {
            let id = match req_str(args, "id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/notifications/channels/{}/test", url_encode(id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        _ => err_tool(
            400,
            "invalid_action",
            format!("Unknown upberth_observability action: {action}"),
        ),
    }
}
