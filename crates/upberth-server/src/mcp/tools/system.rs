use axum::http::Method;
use serde_json::{json, Value};

use crate::mcp::{
    auth::McpAuthContext,
    response::{err_tool, invoke_api, invoke_api_raw, ok_json, url_encode},
    tools::{opt_str, opt_u64, req_str},
};
use crate::state::AppState;

pub async fn handle_system(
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
        "health" => invoke_api(state, auth, Method::GET, "/health", None).await,
        "version" => invoke_api(state, auth, Method::GET, "/api/v1/system/version", None).await,
        "updates_status" => invoke_api(state, auth, Method::GET, "/api/v1/system/updates", None).await,
        "updates_check" => invoke_api(state, auth, Method::POST, "/api/v1/system/updates/check", payload).await,
        "updates_settings_get" => {
            match invoke_api_raw(state, auth, Method::GET, "/api/v1/system/updates", None).await {
                Ok((s, v)) if s.is_success() => ok_json(v.get("settings").cloned().unwrap_or(v)),
                Ok((s, v)) => crate::mcp::response::api_err_to_tool(s, v),
                Err(e) => e,
            }
        }
        "updates_settings_update" => {
            invoke_api(state, auth, Method::PUT, "/api/v1/system/updates/settings", payload).await
        }
        "updates_head" => invoke_api(state, auth, Method::POST, "/api/v1/system/updates/head", payload).await,
        "updates_agents" => invoke_api(state, auth, Method::POST, "/api/v1/system/updates/agents", payload).await,
        "updates_history" => {
            let limit = opt_u64(args, "limit").unwrap_or(50);
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/system/updates/history?limit={limit}"),
                None,
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_system action: {action}")),
    }
}

pub async fn handle_workspaces(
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
        "list" => invoke_api(state, auth, Method::GET, "/api/v1/workspaces", None).await,
        "create" => invoke_api(state, auth, Method::POST, "/api/v1/workspaces", payload).await,
        "switch" => {
            let ws_id_str = match req_str(args, "workspace_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let Ok(ws_id) = uuid::Uuid::parse_str(ws_id_str) else {
                return err_tool(400, "bad_request", "workspace_id must be a valid UUID");
            };
            let Some(grant_id) = auth.oauth_grant_id else {
                return err_tool(
                    400,
                    "pat_single_workspace",
                    "Personal Access Tokens (ub_pat_*) are bound to a single workspace. Connect via OAuth 2.1 to switch workspaces over MCP.",
                );
            };
            let membership = match state
                .repo
                .get_user_session_by_id(auth.session.user.id, ws_id)
                .await
            {
                Ok(Some(s)) => s.workspace,
                Ok(None) => return err_tool(403, "forbidden", "Not a member of the target workspace"),
                Err(e) => return err_tool(500, "internal_error", e),
            };
            if let Err(e) = state.oauth.switch_grant_workspace(grant_id, ws_id).await {
                return err_tool(500, "internal_error", e);
            }
            ok_json(json!({
                "switched": true,
                "active_workspace": membership,
            }))
        }
        "onboarding_update" => {
            let ws_id = opt_str(args, "workspace_id")
                .map(String::from)
                .unwrap_or_else(|| auth.session.workspace.id.to_string());
            invoke_api(
                state,
                auth,
                Method::PUT,
                &format!("/api/v1/workspaces/{}/onboarding", url_encode(&ws_id)),
                payload.or_else(|| Some(json!({ "completed": true }))),
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_workspaces action: {action}")),
    }
}

pub async fn handle_members(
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
        "list" => invoke_api(state, auth, Method::GET, "/api/v1/workspace/members", None).await,
        "update_role" => {
            let user_id = match req_str(args, "user_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::PATCH,
                &format!("/api/v1/workspace/members/{}", url_encode(user_id)),
                payload,
            )
            .await
        }
        "remove" => {
            let user_id = match req_str(args, "user_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/workspace/members/{}", url_encode(user_id)),
                None,
            )
            .await
        }
        "invitations_list" => {
            invoke_api(state, auth, Method::GET, "/api/v1/workspace/invitations", None).await
        }
        "invitation_create" => {
            invoke_api(state, auth, Method::POST, "/api/v1/workspace/invitations", payload).await
        }
        "invitation_accept" => {
            invoke_api(state, auth, Method::POST, "/api/v1/invitations/accept", payload).await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_members action: {action}")),
    }
}

pub async fn handle_api_keys(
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
        "list" => invoke_api(state, auth, Method::GET, "/api/v1/api-keys", None).await,
        "create" => {
            match invoke_api_raw(state, auth, Method::POST, "/api/v1/api-keys", payload).await {
                Ok((s, mut v)) if s.is_success() => {
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert("sensitive".into(), json!(true));
                        obj.insert(
                            "notice".into(),
                            json!("One-time API key secret; store securely and do not commit it."),
                        );
                    }
                    ok_json(v)
                }
                Ok((s, v)) => crate::mcp::response::api_err_to_tool(s, v),
                Err(e) => e,
            }
        }
        "revoke" => {
            let key_id = match req_str(args, "api_key_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("/api/v1/api-keys/{}", url_encode(key_id)),
                None,
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_api_keys action: {action}")),
    }
}

pub async fn handle_audit(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
) -> rmcp::model::CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let limit = opt_u64(args, "limit").unwrap_or(50);
    match action {
        "list" => {
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/audit-logs?limit={limit}"),
                None,
            )
            .await
        }
        "export" => {
            let format = opt_str(args, "format").unwrap_or("json");
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!(
                    "/api/v1/audit-logs/export?format={}&limit={limit}",
                    url_encode(format)
                ),
                None,
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_audit action: {action}")),
    }
}
