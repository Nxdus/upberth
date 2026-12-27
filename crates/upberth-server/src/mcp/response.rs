use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
};
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::{mcp::auth::McpAuthContext, state::AppState};

pub const MASK_PLACEHOLDER: &str = "••••••••";
pub const MAX_LOG_BYTES: usize = 65_536;

/// Truncates a string to at most `max_bytes` bytes on a valid UTF-8 char boundary.
pub fn truncate_utf8(input: String, max_bytes: usize) -> (String, bool) {
    if input.len() <= max_bytes {
        return (input, false);
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = input;
    out.truncate(end);
    (out, true)
}

/// Tail-limits newline-delimited logs and enforces a byte cap safely on UTF-8 boundaries.
pub fn bound_log_text(raw: &str, tail: usize, max_bytes: usize) -> (String, bool) {
    let lines: Vec<&str> = raw.lines().collect();
    let mut truncated = false;
    let slice = if lines.len() > tail {
        truncated = true;
        &lines[lines.len() - tail..]
    } else {
        &lines[..]
    };
    let joined = slice.join("\n");
    let (capped, byte_truncated) = truncate_utf8(joined, max_bytes);
    (capped, truncated || byte_truncated)
}

/// Converts a JSON value into an MCP success `CallToolResult`.
pub fn ok_json(value: Value) -> CallToolResult {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    CallToolResult::success(vec![ContentBlock::text(text)])
}

/// Converts an error message and status into an MCP tool-level error `CallToolResult`.
pub fn err_tool(status: u16, code: &str, message: impl Into<String>) -> CallToolResult {
    let payload = json!({
        "error": message.into(),
        "code": code,
        "status": status,
    });
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
    CallToolResult::error(vec![ContentBlock::text(text)])
}

pub fn api_err_to_tool(status: StatusCode, body: Value) -> CallToolResult {
    let message = body
        .get("error")
        .and_then(Value::as_str)
        .map(String::from)
        .unwrap_or_else(|| body.to_string());
    let code = match status {
        StatusCode::BAD_REQUEST => "bad_request",
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        StatusCode::NOT_FOUND => "not_found",
        StatusCode::CONFLICT => "conflict",
        StatusCode::UNPROCESSABLE_ENTITY => "unprocessable_entity",
        StatusCode::GATEWAY_TIMEOUT => "timeout",
        StatusCode::SERVICE_UNAVAILABLE => "unavailable",
        _ => "api_error",
    };
    err_tool(status.as_u16(), code, message)
}

/// Dispatches an internal REST call directly through `upberth-server`'s API router in-process,
/// forwarding the caller's exact Bearer token so RBAC, validation, and audit logging stay 100% consistent.
pub async fn invoke_api_raw(
    state: &AppState,
    auth: &McpAuthContext,
    method: Method,
    path_and_query: &str,
    body: Option<Value>,
) -> Result<(StatusCode, Value), CallToolResult> {
    let router = crate::build_api_router(state.clone());
    let mut builder = Request::builder()
        .method(method)
        .uri(path_and_query)
        .header(header::AUTHORIZATION, format!("Bearer {}", auth.raw_token));

    let req_body = if let Some(val) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(serde_json::to_vec(&val).unwrap_or_default())
    } else {
        Body::empty()
    };

    let req = builder
        .body(req_body)
        .map_err(|e| err_tool(500, "internal_error", format!("Failed building request: {e}")))?;

    let resp = router
        .oneshot(req)
        .await
        .map_err(|e| err_tool(500, "internal_error", format!("Internal dispatch error: {e}")))?;

    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 16 * 1024 * 1024)
        .await
        .map_err(|e| err_tool(500, "internal_error", format!("Failed reading response body: {e}")))?;

    if bytes.is_empty() {
        return Ok((status, json!({ "ok": status.is_success(), "status": status.as_u16() })));
    }
    let value = match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) => v,
        Err(_) => json!({ "text": String::from_utf8_lossy(&bytes).to_string() }),
    };
    Ok((status, value))
}

pub async fn invoke_api(
    state: &AppState,
    auth: &McpAuthContext,
    method: Method,
    path_and_query: &str,
    body: Option<Value>,
) -> CallToolResult {
    match invoke_api_raw(state, auth, method, path_and_query, body).await {
        Ok((status, value)) if status.is_success() => ok_json(value),
        Ok((status, value)) => api_err_to_tool(status, value),
        Err(tool_err) => tool_err,
    }
}

/// Masks secret values in an env-var list response unless `reveal == true`.
pub fn mask_env_list(mut val: Value, reveal: bool) -> Value {
    if reveal {
        return val;
    }
    let key = if val.get("env_vars").is_some() {
        "env_vars"
    } else if val.get("variables").is_some() {
        "variables"
    } else {
        "env"
    };
    if let Some(arr) = val.get_mut(key).and_then(Value::as_array_mut) {
        for item in arr.iter_mut() {
            let is_secret = item
                .get("is_secret")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if is_secret {
                if let Some(obj) = item.as_object_mut() {
                    if obj.contains_key("value") {
                        obj.insert("value".into(), Value::String(MASK_PLACEHOLDER.into()));
                    }
                    if obj.contains_key("value_preview") {
                        obj.insert("value_preview".into(), Value::String(MASK_PLACEHOLDER.into()));
                    }
                    obj.insert("masked".into(), Value::Bool(true));
                }
            }
        }
    }
    val
}

/// Masks passwords & credential URLs in managed service connection responses unless `reveal == true`.
pub fn mask_service_connection(mut val: Value, reveal: bool) -> Value {
    if reveal {
        return val;
    }
    if let Some(obj) = val.as_object_mut() {
        for key in ["password", "root_password", "access_key", "secret_key", "master_key", "token"] {
            if obj.get(key).is_some_and(|v| !v.is_null()) {
                obj.insert(key.into(), Value::String(MASK_PLACEHOLDER.into()));
            }
        }
        if let Some(url) = obj.get("url").and_then(Value::as_str).map(String::from) {
            obj.insert("url".into(), Value::String(redact_url_password(&url)));
        }
        if let Some(uri) = obj.get("connection_string").and_then(Value::as_str).map(String::from) {
            obj.insert(
                "connection_string".into(),
                Value::String(redact_url_password(&uri)),
            );
        }
        obj.insert("masked".into(), Value::Bool(true));
    }
    val
}

pub fn redact_url_password(raw: &str) -> String {
    let Ok(mut url) = reqwest::Url::parse(raw) else {
        return raw.to_string();
    };
    if url.password().is_some() {
        let _ = url.set_password(Some("REDACTED"));
    }
    url.to_string()
}

/// Helper to encode a single query parameter value safely.
pub fn url_encode(raw: &str) -> String {
    reqwest::Url::parse_with_params("http://x/", &[("v", raw)])
        .ok()
        .and_then(|u| u.query().map(|q| q.trim_start_matches("v=").to_string()))
        .unwrap_or_else(|| raw.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_env_secrets_by_default() {
        let input = json!({
            "variables": [
                { "key": "NODE_ENV", "is_secret": false, "value": "production" },
                { "key": "DB_PASS", "is_secret": true, "value": "supersecret" }
            ]
        });
        let masked = mask_env_list(input.clone(), false);
        assert_eq!(masked["variables"][0]["value"], "production");
        assert_eq!(masked["variables"][1]["value"], MASK_PLACEHOLDER);
        assert_eq!(masked["variables"][1]["masked"], true);

        let revealed = mask_env_list(input, true);
        assert_eq!(revealed["variables"][1]["value"], "supersecret");
    }

    #[test]
    fn masks_service_connection_url_and_password() {
        let input = json!({
            "host": "db.internal",
            "port": 5432,
            "password": "my-password",
            "connection_string": "postgres://upberth:my-password@db.internal:5432/app"
        });
        let masked = mask_service_connection(input, false);
        assert_eq!(masked["password"], MASK_PLACEHOLDER);
        assert_eq!(
            masked["connection_string"],
            "postgres://upberth:REDACTED@db.internal:5432/app"
        );
        assert_eq!(masked["masked"], true);
    }

    #[test]
    fn bounds_logs_on_utf8_boundaries() {
        let raw = "line1\nline2\nline3\nกขคง";
        let (out, truncated) = bound_log_text(raw, 2, 100);
        assert!(truncated);
        assert_eq!(out, "line3\nกขคง");
    }
}
