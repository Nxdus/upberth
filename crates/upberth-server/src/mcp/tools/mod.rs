pub mod apps;
pub mod networking;
pub mod nodes;
pub mod ops;
pub mod system;

use std::sync::Arc;

use rmcp::{
    model::{CallToolResult, JsonObject, ListToolsResult, Tool},
    service::RequestContext,
    RoleServer,
};
use serde_json::{json, Value};

use crate::{
    mcp::{
        auth::McpAuthContext,
        response::err_tool,
    },
    state::AppState,
};

pub fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, CallToolResult> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| err_tool(400, "missing_argument", format!("Missing required string argument: {key}")))
}

pub fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

pub fn opt_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

pub fn opt_u64(args: &Value, key: &str) -> Option<u64> {
    args.get(key).and_then(Value::as_u64)
}

fn schema_obj(actions: &[&str], extra_props: Value) -> Arc<JsonObject> {
    let mut props = serde_json::Map::new();
    props.insert(
        "action".into(),
        json!({
            "type": "string",
            "enum": actions,
            "description": "Operation to perform."
        }),
    );
    if let Value::Object(extra) = extra_props {
        for (k, v) in extra {
            props.insert(k, v);
        }
    }
    props.entry("payload".to_string()).or_insert_with(|| {
        json!({
            "type": "object",
            "description": "JSON request body passed to mutating actions (mirrors the Upberth REST API schema)."
        })
    });

    let mut root = JsonObject::new();
    root.insert("type".into(), json!("object"));
    root.insert("required".into(), json!(["action"]));
    root.insert("properties".into(), Value::Object(props));
    Arc::new(root)
}

fn make_tool(name: &'static str, description: &'static str, actions: &[&str], extra_props: Value) -> Tool {
    Tool::new(name, description, schema_obj(actions, extra_props))
}

pub fn all_tools() -> Vec<Tool> {
    vec![
        make_tool(
            "upberth_system",
            "Server health, version, and Head/agent system updates (`admin`+ for mutations).",
            &[
                "health",
                "version",
                "updates_status",
                "updates_check",
                "updates_settings_get",
                "updates_settings_update",
                "updates_head",
                "updates_agents",
                "updates_history",
            ],
            json!({ "limit": { "type": "integer", "description": "Max history items (default 50)." } }),
        ),
        make_tool(
            "upberth_workspaces",
            "List, create, update onboarding, or switch active workspace (switching requires OAuth 2.1 token).",
            &["list", "create", "switch", "onboarding_update"],
            json!({ "workspace_id": { "type": "string", "description": "Target workspace UUID." } }),
        ),
        make_tool(
            "upberth_members",
            "Manage workspace members, RBAC roles, and invitations (`admin`+ for mutations).",
            &["list", "update_role", "remove", "invitations_list", "invitation_create", "invitation_accept"],
            json!({ "user_id": { "type": "string", "description": "Target member user UUID." } }),
        ),
        make_tool(
            "upberth_api_keys",
            "List, create (one-time secret), and revoke Personal Access Tokens (`ub_pat_*`).",
            &["list", "create", "revoke"],
            json!({ "api_key_id": { "type": "string", "description": "API key UUID to revoke." } }),
        ),
        make_tool(
            "upberth_audit",
            "Query or export workspace audit logs.",
            &["list", "export"],
            json!({
                "limit": { "type": "integer", "description": "Max entries (default 50)." },
                "format": { "type": "string", "enum": ["json", "csv"], "description": "Export format." }
            }),
        ),
        make_tool(
            "upberth_nodes",
            "Manage workspace-scoped nodes: list, enroll token, agent updates, mTLS, metrics, Caddy proxy, Tailscale, cleanup policy, and Docker prune.",
            &[
                "list",
                "enroll_token",
                "update_agent",
                "mtls_cert_bind",
                "metrics",
                "routes",
                "proxy_reconcile",
                "proxy_control",
                "tailscale_control",
                "cleanup_policy_get",
                "cleanup_policy_set",
                "prune",
            ],
            json!({
                "node_id": { "type": "string", "description": "Target node UUID." },
                "range": { "type": "string", "description": "Metrics window (e.g. 1h, 24h, 7d)." },
                "proxy_action": { "type": "string", "enum": ["start", "stop", "restart", "status"] },
                "tailscale_action": { "type": "string", "enum": ["status", "up", "down"] }
            }),
        ),
        make_tool(
            "upberth_node_host",
            "Manage node host Docker containers, hardware fan controls/curves, and host port inspection/conflict checks.",
            &[
                "containers_list",
                "container_action",
                "fans_get",
                "fans_control",
                "fan_curves_get",
                "fan_curves_set",
                "ports_list",
                "ports_check",
                "ports_suggest",
            ],
            json!({
                "node_id": { "type": "string", "description": "Target node UUID." },
                "tail": { "type": "integer", "description": "Log tail lines (default 200, max 2000)." },
                "count": { "type": "integer", "description": "Number of suggested free ports." },
                "port": { "type": "integer", "description": "Preferred host port for ports_suggest (default 8080)." },
                "preferred": { "type": "string", "description": "Alias for preferred port on ports_suggest." },
                "protocol": { "type": "string", "enum": ["tcp", "udp"], "description": "Protocol for ports_suggest (default tcp)." },
                "host_ip": { "type": "string", "description": "Host bind IP for ports_suggest (default 0.0.0.0)." }
            }),
        ),
        make_tool(
            "upberth_projects",
            "Manage projects, environments, and project-level shared env vars (secrets masked unless `reveal: true`).",
            &[
                "list",
                "get",
                "create",
                "update",
                "delete",
                "environments_list",
                "environment_create",
                "environment_delete",
                "shared_env_list",
                "shared_env_set",
                "shared_env_delete",
            ],
            json!({
                "project_id": { "type": "string" },
                "environment_id": { "type": "string" },
                "env_var_id": { "type": "string" },
                "reveal": { "type": "boolean", "description": "Decrypt secret values (audit-logged). Default false." }
            }),
        ),
        make_tool(
            "upberth_applications",
            "Manage applications: CRUD, build-file preview, Compose services & port overrides, pre-deploy diff, previews, migrate, and webhook secret rotation.",
            &[
                "list",
                "get",
                "create",
                "update",
                "delete",
                "build_file",
                "compose_services",
                "diff",
                "previews",
                "migrate",
                "compose_ports_parse",
                "compose_ports_set",
                "rotate_webhook_secret",
            ],
            json!({ "application_id": { "type": "string" } }),
        ),
        make_tool(
            "upberth_app_runtime",
            "Deploy (optional bounded wait ≤600s with progress notifications), list deployments, rollback, container actions/logs snapshot, and one-shot non-interactive exec (default 30s, max 300s, 64 KiB cap/stream).",
            &["deploy", "deployments_list", "rollback", "container_action", "exec"],
            json!({
                "application_id": { "type": "string" },
                "deployment_id": { "type": "string" },
                "container_action": { "type": "string", "enum": ["start", "stop", "restart", "inspect", "logs", "stats"] },
                "service": { "type": "string", "description": "Optional Compose service name." },
                "command": { "type": "string", "description": "Shell command for one-shot `exec`." },
                "wait": { "type": "boolean", "description": "Wait for deploy completion with progress notifications." },
                "timeout_secs": { "type": "integer", "description": "Timeout in seconds (exec: 1-300 default 30; deploy wait: 5-600 default 300)." },
                "tail": { "type": "integer", "description": "Log tail lines (default 200, max 2000)." }
            }),
        ),
        make_tool(
            "upberth_app_config",
            "Manage app env vars (masked unless `reveal: true`), env suggestions, volumes, service links, and per-app Tailscale sidecars.",
            &[
                "env_list",
                "env_set",
                "env_bulk_set",
                "env_delete",
                "env_suggestions",
                "volumes_list",
                "volume_upsert",
                "volume_delete",
                "service_links_list",
                "service_link_create",
                "service_link_delete",
                "tailscale_sidecar_get",
                "tailscale_sidecar_set",
                "tailscale_sidecar_delete",
            ],
            json!({
                "application_id": { "type": "string" },
                "key": { "type": "string", "description": "Env variable key for env_delete." },
                "volume_id": { "type": "string" },
                "service_id": { "type": "string" },
                "reveal": { "type": "boolean", "description": "Decrypt secret values (audit-logged). Default false." }
            }),
        ),
        make_tool(
            "upberth_app_jobs",
            "Manage per-application cron jobs and volume backup policies/runs.",
            &[
                "cron_list",
                "cron_create",
                "cron_delete",
                "cron_run",
                "volume_backups_list",
                "volume_backup_create",
                "volume_backup_run",
            ],
            json!({
                "application_id": { "type": "string" },
                "job_id": { "type": "string" },
                "policy_id": { "type": "string" }
            }),
        ),
        make_tool(
            "upberth_routes_domains",
            "Manage Caddy app routes, workspace domain settings, server public IP detection, DNS status/verify, and Cloudflare Domain Connect signing.",
            &[
                "routes_list",
                "route_create",
                "route_update",
                "route_delete",
                "domain_settings_get",
                "domain_settings_set",
                "detect_ip",
                "dns_status",
                "dns_verify",
                "domain_connect_status",
                "domain_connect_sign",
            ],
            json!({
                "application_id": { "type": "string" },
                "route_id": { "type": "string" },
                "host": { "type": "string", "description": "Hostname for dns_status." }
            }),
        ),
        make_tool(
            "upberth_templates",
            "Browse/search Upberth's 88 one-click templates, check host port conflicts, and deploy templates.",
            &["list", "get", "check_ports", "deploy"],
            json!({
                "template_id": { "type": "string" },
                "query": { "type": "string", "description": "Filter templates by name/id/description." },
                "category": { "type": "string", "description": "Filter templates by category." }
            }),
        ),
        make_tool(
            "upberth_services",
            "Manage managed databases/caches/storage/search services (`postgres`, `redis`, `seaweedfs`, `mysql`, `mariadb`, `mongodb`, `valkey`, `meilisearch`). Connection secrets masked unless `reveal: true`.",
            &["list", "get", "create", "update", "delete", "connection", "container_action"],
            json!({
                "service_id": { "type": "string" },
                "container_action": { "type": "string", "enum": ["start", "stop", "restart", "inspect", "logs"] },
                "reveal": { "type": "boolean", "description": "Decrypt connection password/URL (audit-logged). Default false." },
                "tail": { "type": "integer", "description": "Log tail lines (default 200, max 2000)." }
            }),
        ),
        make_tool(
            "upberth_deployments",
            "Query workspace deployments, filter deployment history, inspect details, and read bounded deployment logs.",
            &["list", "history", "get", "logs"],
            json!({
                "application_id": { "type": "string" },
                "deployment_id": { "type": "string" },
                "status": { "type": "string" },
                "limit": { "type": "integer" },
                "tail": { "type": "integer", "description": "Max log lines returned (default 200, max 2000)." }
            }),
        ),
        make_tool(
            "upberth_backups",
            "Manage S3 backup policies, trigger backups, list runs, and restore a backup run.",
            &["policies_list", "policy_create", "policy_delete", "policy_run", "runs_list", "restore"],
            json!({
                "policy_id": { "type": "string" },
                "run_id": { "type": "string" }
            }),
        ),
        make_tool(
            "upberth_git",
            "Manage GitHub connections (PAT & GitHub App manifest/sync/repos/inspect) and generic Git SSH deploy keys.",
            &[
                "connections_list",
                "connection_create_pat",
                "connection_delete",
                "app_manifest",
                "app_exchange",
                "installation_set",
                "sync",
                "repos_list",
                "repo_inspect",
                "deploy_keys_list",
                "deploy_key_create",
                "deploy_key_delete",
            ],
            json!({
                "connection_id": { "type": "string" },
                "key_id": { "type": "string" },
                "owner": { "type": "string" },
                "repo": { "type": "string" },
                "branch": { "type": "string" }
            }),
        ),
        make_tool(
            "upberth_registries",
            "Manage private container registries (GHCR, Docker Hub, ECR, Harbor).",
            &["list", "create", "delete"],
            json!({ "registry_id": { "type": "string" } }),
        ),
        make_tool(
            "upberth_observability",
            "Manage alert rules, events, incidents, HTTP uptime checks, and notification channels (Discord, Slack, HMAC webhook).",
            &[
                "alert_rules_list",
                "alert_rule_create",
                "alert_rule_delete",
                "alert_events_list",
                "alert_event_get",
                "incidents_list",
                "uptime_checks_list",
                "uptime_check_create",
                "uptime_check_delete",
                "notification_channels_list",
                "notification_channel_create",
                "notification_channel_delete",
                "notification_channel_test",
            ],
            json!({ "id": { "type": "string", "description": "Target rule, event, check, or channel UUID." } }),
        ),
    ]
}

pub fn list_tools_result() -> ListToolsResult {
    ListToolsResult {
        tools: all_tools(),
        next_cursor: None,
        meta: None,
        result_type: None,
        ttl_ms: None,
        cache_scope: None,
    }
}

pub async fn dispatch(
    state: &AppState,
    auth: &McpAuthContext,
    name: &str,
    args: &Value,
    context: &RequestContext<RoleServer>,
) -> Option<CallToolResult> {
    let result = match name {
        "upberth_system" => system::handle_system(state, auth, args).await,
        "upberth_workspaces" => system::handle_workspaces(state, auth, args).await,
        "upberth_members" => system::handle_members(state, auth, args).await,
        "upberth_api_keys" => system::handle_api_keys(state, auth, args).await,
        "upberth_audit" => system::handle_audit(state, auth, args).await,
        "upberth_nodes" => nodes::handle_nodes(state, auth, args).await,
        "upberth_node_host" => nodes::handle_node_host(state, auth, args).await,
        "upberth_projects" => apps::handle_projects(state, auth, args).await,
        "upberth_applications" => apps::handle_applications(state, auth, args).await,
        "upberth_app_runtime" => apps::handle_app_runtime(state, auth, args, context).await,
        "upberth_app_config" => apps::handle_app_config(state, auth, args).await,
        "upberth_app_jobs" => apps::handle_app_jobs(state, auth, args).await,
        "upberth_routes_domains" => networking::handle_routes_domains(state, auth, args).await,
        "upberth_templates" => networking::handle_templates(state, auth, args).await,
        "upberth_services" => ops::handle_services(state, auth, args).await,
        "upberth_deployments" => ops::handle_deployments(state, auth, args).await,
        "upberth_backups" => ops::handle_backups(state, auth, args).await,
        "upberth_git" => ops::handle_git(state, auth, args).await,
        "upberth_registries" => ops::handle_registries(state, auth, args).await,
        "upberth_observability" => ops::handle_observability(state, auth, args).await,
        _ => return None,
    };
    Some(result)
}
