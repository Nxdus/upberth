use rmcp::{
    model::{
        GetPromptResult, ListPromptsResult, Prompt, PromptArgument, PromptMessage, Role,
    },
    ErrorData as McpError,
};
use serde_json::Map;

fn arg(name: &str, description: &str, required: bool) -> PromptArgument {
    PromptArgument::new(name).with_description(description).with_required(required)
}

pub fn list_prompts() -> ListPromptsResult {
    ListPromptsResult {
        prompts: vec![
            Prompt::new(
                "deploy-app",
                Some("Run a safe pre-deploy check, deploy an Upberth application with progress tracking, and verify routes/health."),
                Some(vec![arg("application_id", "Target Upberth application UUID", true)]),
            ),
            Prompt::new(
                "debug-unhealthy-app",
                Some("Diagnose an unhealthy or failing Upberth application using deployment logs, container logs, stats, and alert incidents."),
                Some(vec![arg("application_id", "Target Upberth application UUID", true)]),
            ),
            Prompt::new(
                "onboard-node-and-domain",
                Some("Walk through enrolling a node, verifying proxy/ports, configuring wildcard/panel domains, verifying DNS, and routing an app."),
                Some(vec![arg("domain", "Base domain (e.g. example.com)", false)]),
            ),
            Prompt::new(
                "backup-and-restore-check",
                Some("Audit S3 backup policies, recent backup runs, and app volume backups, then produce a restore readiness checklist."),
                None,
            ),
        ],
        next_cursor: None,
        meta: None,
        result_type: None,
        ttl_ms: None,
        cache_scope: None,
    }
}

pub fn get_prompt(
    name: &str,
    arguments: Option<&Map<String, serde_json::Value>>,
) -> Result<GetPromptResult, McpError> {
    let get_str = |key: &str| {
        arguments
            .and_then(|m| m.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or("")
    };

    let (description, text) = match name {
        "deploy-app" => {
            let app_id = get_str("application_id");
            (
                "Deploy Upberth application with pre-flight checks",
                format!(
                    "Deploy Upberth application `{app_id}` safely:\n\
                    1. Call `upberth_applications(action: \"get\", application_id: \"{app_id}\")` and `diff`.\n\
                    2. Check `upberth_app_config(action: \"env_suggestions\")` and `env_list` (keep secrets masked).\n\
                    3. If Compose-based, call `compose_ports_parse` and `upberth_node_host(action: \"ports_check\")`.\n\
                    4. Deploy with `upberth_app_runtime(action: \"deploy\", application_id: \"{app_id}\", wait: true, timeout_secs: 300)`.\n\
                    5. Verify container health (`container_action: \"inspect\"`) and routes (`upberth_routes_domains(action: \"routes_list\")`).\n\
                    6. Summarize result and provide rollback ID if anything looks wrong."
                ),
            )
        }
        "debug-unhealthy-app" => {
            let app_id = get_str("application_id");
            (
                "Debug an unhealthy Upberth application",
                format!(
                    "Diagnose Upberth application `{app_id}`:\n\
                    1. Call `upberth_applications(action: \"get\", application_id: \"{app_id}\")`.\n\
                    2. Call `upberth_deployments(action: \"list\", application_id: \"{app_id}\")` and read `logs` for the latest deployment.\n\
                    3. Call `upberth_app_runtime(action: \"container_action\", application_id: \"{app_id}\", container_action: \"inspect\")`, `logs` (tail 200), and `stats`.\n\
                    4. Check `upberth_observability(action: \"incidents_list\")` and `upberth_nodes(action: \"metrics\")` for the target node.\n\
                    5. Summarize the root cause, cite exact log lines, and propose the minimal fix (or rollback command)."
                ),
            )
        }
        "onboard-node-and-domain" => {
            let domain = get_str("domain");
            let domain_hint = if domain.is_empty() {
                "the user's domain"
            } else {
                domain
            };
            (
                "Onboard a node and configure domain routing",
                format!(
                    "Onboard a node and configure {domain_hint} on Upberth:\n\
                    1. Call `upberth_nodes(action: \"list\")` and `upberth_nodes(action: \"enroll_token\")` if adding a new node.\n\
                    2. Call `upberth_routes_domains(action: \"detect_ip\")` and `domain_settings_get`.\n\
                    3. Confirm `wildcard_domain` and `panel_domain` with the user, then update via `domain_settings_set` (`admin`+ required).\n\
                    4. Verify DNS via `upberth_routes_domains(action: \"dns_verify\")` (or offer `domain_connect_sign` if `domain_connect_status` is enabled).\n\
                    5. Check Caddy proxy status via `upberth_nodes(action: \"proxy_control\", proxy_action: \"status\")`."
                ),
            )
        }
        "backup-and-restore-check" => (
            "Audit backup policies and restore readiness",
            "Audit Upberth backups and restore readiness:\n\
            1. Call `upberth_services(action: \"list\")` and `upberth_applications(action: \"list\")`.\n\
            2. Call `upberth_backups(action: \"policies_list\")` and `runs_list`.\n\
            3. For each stateful application, check `upberth_app_jobs(action: \"volume_backups_list\")`.\n\
            4. Flag any database/service without an active policy or with failed/stale runs.\n\
            5. Present a clear restore readiness checklist without executing `restore`.".to_string(),
        ),
        _ => {
            return Err(McpError::invalid_params(
                format!("Unknown prompt: {name}"),
                None,
            ))
        }
    };

    Ok(GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
        .with_description(description))
}
