use std::time::Duration;

use axum::http::Method;
use rmcp::{
    model::{CallToolResult, ProgressNotificationParam},
    service::RequestContext,
    RoleServer,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::mcp::{
    auth::McpAuthContext,
    response::{
        api_err_to_tool, bound_log_text, err_tool, invoke_api, invoke_api_raw, mask_env_list,
        ok_json, url_encode, MAX_LOG_BYTES,
    },
    tools::{opt_bool, opt_str, opt_u64, req_str},
};
use crate::state::AppState;

pub async fn handle_projects(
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
        "list" => invoke_api(state, auth, Method::GET, "/api/v1/projects", None).await,
        "get" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(state, auth, Method::GET, &format!("/api/v1/projects/{}", url_encode(id)), None).await
        }
        "create" => invoke_api(state, auth, Method::POST, "/api/v1/projects", payload).await,
        "update" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(state, auth, Method::PATCH, &format!("/api/v1/projects/{}", url_encode(id)), payload).await
        }
        "delete" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(state, auth, Method::DELETE, &format!("/api/v1/projects/{}", url_encode(id)), None).await
        }
        "environments_list" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/projects/{}/environments", url_encode(id)),
                None,
            )
            .await
        }
        "environment_create" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("/api/v1/projects/{}/environments", url_encode(id)),
                payload,
            )
            .await
        }
        "environment_delete" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let env_id = match req_str(args, "environment_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!(
                    "/api/v1/projects/{}/environments/{}",
                    url_encode(id),
                    url_encode(env_id)
                ),
                None,
            )
            .await
        }
        "shared_env_list" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let reveal = opt_bool(args, "reveal").unwrap_or(false);
            let mut qs = if reveal { "?reveal=true".to_string() } else { String::new() };
            if let Some(env_id) = opt_str(args, "environment_id") {
                let sep = if qs.is_empty() { "?" } else { "&" };
                qs.push_str(&format!("{sep}environment_id={}", url_encode(env_id)));
            }
            match invoke_api_raw(
                state,
                auth,
                Method::GET,
                &format!("/api/v1/projects/{}/env{qs}", url_encode(id)),
                None,
            )
            .await
            {
                Ok((s, v)) if s.is_success() => {
                    if reveal {
                        state
                            .record_audit(
                                auth.session.workspace.id,
                                Some(auth.session.user.id),
                                "mcp.secret_revealed",
                                "project",
                                id.to_string(),
                                json!({ "scope": "shared_env" }),
                            )
                            .await;
                    }
                    ok_json(mask_env_list(v, reveal))
                }
                Ok((s, v)) => api_err_to_tool(s, v),
                Err(e) => e,
            }
        }
        "shared_env_set" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::PUT,
                &format!("/api/v1/projects/{}/env", url_encode(id)),
                payload,
            )
            .await
        }
        "shared_env_delete" => {
            let id = match req_str(args, "project_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let env_var_id = match req_str(args, "env_var_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!(
                    "/api/v1/projects/{}/env/{}",
                    url_encode(id),
                    url_encode(env_var_id)
                ),
                None,
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_projects action: {action}")),
    }
}

pub async fn handle_applications(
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
        "list" => invoke_api(state, auth, Method::GET, "/api/v1/applications", None).await,
        "create" => invoke_api(state, auth, Method::POST, "/api/v1/applications", payload).await,
        "get" | "update" | "delete" | "build_file" | "compose_services" | "diff" | "previews"
        | "migrate" | "compose_ports_parse" | "compose_ports_set" | "rotate_webhook_secret" => {
            let id = match req_str(args, "application_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let base = format!("/api/v1/applications/{}", url_encode(id));
            match action {
                "get" => invoke_api(state, auth, Method::GET, &base, None).await,
                "update" => invoke_api(state, auth, Method::PATCH, &base, payload).await,
                "delete" => invoke_api(state, auth, Method::DELETE, &base, None).await,
                "build_file" => invoke_api(state, auth, Method::GET, &format!("{base}/build-file"), None).await,
                "compose_services" => {
                    invoke_api(state, auth, Method::GET, &format!("{base}/compose-services"), None).await
                }
                "diff" => invoke_api(state, auth, Method::GET, &format!("{base}/diff"), None).await,
                "previews" => invoke_api(state, auth, Method::GET, &format!("{base}/previews"), None).await,
                "migrate" => invoke_api(state, auth, Method::POST, &format!("{base}/migrate"), payload).await,
                "compose_ports_parse" => {
                    invoke_api(state, auth, Method::POST, &format!("{base}/compose-ports/parse"), payload).await
                }
                "compose_ports_set" => {
                    invoke_api(state, auth, Method::PUT, &format!("{base}/compose-ports"), payload).await
                }
                "rotate_webhook_secret" => {
                    match invoke_api_raw(
                        state,
                        auth,
                        Method::POST,
                        &format!("{base}/webhook-secret"),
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
                _ => unreachable!(),
            }
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_applications action: {action}")),
    }
}

pub async fn handle_app_runtime(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
    context: &RequestContext<RoleServer>,
) -> CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let app_id = match req_str(args, "application_id") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let payload = args.get("payload").cloned();
    let base = format!("/api/v1/applications/{}", url_encode(app_id));

    match action {
        "deploy" => {
            let wait = opt_bool(args, "wait").unwrap_or(false);
            let timeout_secs = opt_u64(args, "timeout_secs").unwrap_or(300).clamp(5, 600);
            let (status, dep) = match invoke_api_raw(
                state,
                auth,
                Method::POST,
                &format!("{base}/deploy"),
                payload.or_else(|| Some(json!({}))),
            )
            .await
            {
                Ok(res) => res,
                Err(e) => return e,
            };
            if !status.is_success() {
                return api_err_to_tool(status, dep);
            }
            if !wait {
                return ok_json(dep);
            }

            let dep_id_str = dep
                .get("id")
                .or_else(|| dep.get("deployment").and_then(|d| d.get("id")))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let Ok(dep_id) = Uuid::parse_str(&dep_id_str) else {
                return ok_json(dep);
            };

            let progress_token = context.meta.get_progress_token();
            let mut rx = state.subscribe_deploy_logs(dep_id).await;
            let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs);
            let mut step = 0.0_f64;

            loop {
                let (st_code, detail) = match invoke_api_raw(
                    state,
                    auth,
                    Method::GET,
                    &format!("/api/v1/deployments/{dep_id}"),
                    None,
                )
                .await
                {
                    Ok(res) => res,
                    Err(e) => return e,
                };
                if st_code.is_success() {
                    let dep_status = detail
                        .get("deployment")
                        .and_then(|d| d.get("status"))
                        .or_else(|| detail.get("status"))
                        .and_then(Value::as_str)
                        .unwrap_or("unknown");
                    if let Some(ref token) = progress_token {
                        step += 1.0;
                        let _ = context
                            .peer
                            .notify_progress(ProgressNotificationParam::new(
                                token.clone(),
                                step,
                            )
                            .with_message(format!("Deployment {dep_id}: {dep_status}")))
                            .await;
                    }
                    if matches!(
                        dep_status,
                        "running" | "succeeded" | "failed" | "cancelled" | "rolled_back" | "live" | "superseded" | "stopped"
                    ) {
                        let logs = invoke_api_raw(
                            state,
                            auth,
                            Method::GET,
                            &format!("/api/v1/deployments/{dep_id}/logs"),
                            None,
                        )
                        .await
                        .ok()
                        .filter(|(s, _)| s.is_success())
                        .map(|(_, v)| v);
                        return ok_json(json!({
                            "deployment": detail,
                            "status": dep_status,
                            "timed_out": false,
                            "logs_tail": logs,
                        }));
                    }
                }

                if tokio::time::Instant::now() >= deadline {
                    return ok_json(json!({
                        "deployment_id": dep_id,
                        "status": "still_running",
                        "timed_out": true,
                        "message": format!("Deployment did not finish within {timeout_secs}s. Continue polling with upberth_deployments(action: \"get\" | \"logs\")."),
                    }));
                }

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(2)) => {}
                    msg = rx.recv() => {
                        if let Ok(chunk) = msg {
                            if let Some(ref token) = progress_token {
                                step += 0.1;
                                let _ = context
                                    .peer
                                    .notify_progress(ProgressNotificationParam::new(
                                        token.clone(),
                                        step,
                                    )
                                    .with_message(chunk.line))
                                    .await;
                            }
                        }
                    }
                }
            }
        }
        "deployments_list" => {
            invoke_api(state, auth, Method::GET, &format!("{base}/deployments"), None).await
        }
        "rollback" => {
            let dep_id = match req_str(args, "deployment_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("{base}/deployments/{}/rollback", url_encode(dep_id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        "container_action" => {
            let sub = match req_str(args, "container_action") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let qs = match opt_str(args, "service") {
                Some(svc) => format!("?service={}", url_encode(svc)),
                None => String::new(),
            };
            let tail = opt_u64(args, "tail").unwrap_or(200).clamp(1, 2000) as usize;
            match invoke_api_raw(
                state,
                auth,
                Method::POST,
                &format!("{base}/container/{}{qs}", url_encode(sub)),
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
        "exec" => {
            let command = match req_str(args, "command") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let body = json!({
                "command": command,
                "service": opt_str(args, "service"),
                "timeout_secs": opt_u64(args, "timeout_secs").unwrap_or(30).clamp(1, 300),
                "max_output_bytes": 65_536,
            });
            invoke_api(state, auth, Method::POST, &format!("{base}/exec"), Some(body)).await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_app_runtime action: {action}")),
    }
}

pub async fn handle_app_config(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
) -> CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let app_id = match req_str(args, "application_id") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let payload = args.get("payload").cloned();
    let base = format!("/api/v1/applications/{}", url_encode(app_id));

    match action {
        "env_list" => {
            let reveal = opt_bool(args, "reveal").unwrap_or(false);
            let qs = if reveal { "?reveal=true" } else { "" };
            match invoke_api_raw(state, auth, Method::GET, &format!("{base}/env{qs}"), None).await {
                Ok((s, v)) if s.is_success() => {
                    if reveal {
                        state
                            .record_audit(
                                auth.session.workspace.id,
                                Some(auth.session.user.id),
                                "mcp.secret_revealed",
                                "application",
                                app_id.to_string(),
                                json!({ "scope": "env" }),
                            )
                            .await;
                    }
                    ok_json(mask_env_list(v, reveal))
                }
                Ok((s, v)) => api_err_to_tool(s, v),
                Err(e) => e,
            }
        }
        "env_set" => invoke_api(state, auth, Method::PUT, &format!("{base}/env"), payload).await,
        "env_bulk_set" => invoke_api(state, auth, Method::PUT, &format!("{base}/env/bulk"), payload).await,
        "env_delete" => {
            let key = match req_str(args, "key") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("{base}/env/{}", url_encode(key)),
                None,
            )
            .await
        }
        "env_suggestions" => {
            invoke_api(state, auth, Method::GET, &format!("{base}/env-suggestions"), None).await
        }
        "volumes_list" => invoke_api(state, auth, Method::GET, &format!("{base}/volumes"), None).await,
        "volume_upsert" => invoke_api(state, auth, Method::PUT, &format!("{base}/volumes"), payload).await,
        "volume_delete" => {
            let volume_id = match req_str(args, "volume_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("{base}/volumes/{}", url_encode(volume_id)),
                None,
            )
            .await
        }
        "service_links_list" => {
            invoke_api(state, auth, Method::GET, &format!("{base}/service-links"), None).await
        }
        "service_link_create" => {
            invoke_api(state, auth, Method::POST, &format!("{base}/service-links"), payload).await
        }
        "service_link_delete" => {
            let service_id = match req_str(args, "service_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("{base}/service-links/{}", url_encode(service_id)),
                None,
            )
            .await
        }
        "tailscale_sidecar_get" => {
            invoke_api(state, auth, Method::GET, &format!("{base}/tailscale-sidecar"), None).await
        }
        "tailscale_sidecar_set" => {
            invoke_api(state, auth, Method::PUT, &format!("{base}/tailscale-sidecar"), payload).await
        }
        "tailscale_sidecar_delete" => {
            invoke_api(state, auth, Method::DELETE, &format!("{base}/tailscale-sidecar"), None).await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_app_config action: {action}")),
    }
}

pub async fn handle_app_jobs(
    state: &AppState,
    auth: &McpAuthContext,
    args: &Value,
) -> CallToolResult {
    let action = match req_str(args, "action") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let app_id = match req_str(args, "application_id") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let payload = args.get("payload").cloned();
    let base = format!("/api/v1/applications/{}", url_encode(app_id));

    match action {
        "cron_list" => invoke_api(state, auth, Method::GET, &format!("{base}/cron-jobs"), None).await,
        "cron_create" => invoke_api(state, auth, Method::POST, &format!("{base}/cron-jobs"), payload).await,
        "cron_delete" => {
            let job_id = match req_str(args, "job_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::DELETE,
                &format!("{base}/cron-jobs/{}", url_encode(job_id)),
                None,
            )
            .await
        }
        "cron_run" => {
            let job_id = match req_str(args, "job_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("{base}/cron-jobs/{}/run", url_encode(job_id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        "volume_backups_list" => {
            invoke_api(state, auth, Method::GET, &format!("{base}/volume-backups"), None).await
        }
        "volume_backup_create" => {
            invoke_api(state, auth, Method::POST, &format!("{base}/volume-backups"), payload).await
        }
        "volume_backup_run" => {
            let policy_id = match req_str(args, "policy_id") {
                Ok(v) => v,
                Err(e) => return e,
            };
            invoke_api(
                state,
                auth,
                Method::POST,
                &format!("{base}/volume-backups/{}/run", url_encode(policy_id)),
                payload.or_else(|| Some(json!({}))),
            )
            .await
        }
        _ => err_tool(400, "invalid_action", format!("Unknown upberth_app_jobs action: {action}")),
    }
}
