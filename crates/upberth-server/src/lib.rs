pub mod auth;
pub mod config;
pub mod crypto;
pub mod compose;
mod domains;
mod env_detection;
pub mod github;
pub mod host_containers;
pub mod ports;
pub mod mailer;
pub mod mcp;
pub mod models;
pub mod mtls;
pub mod notifier;
pub mod oauth;
pub mod ops_store;
pub mod phase2;
pub mod phase3;
mod service_domains;
pub mod phase4;
pub mod phase5_git;
pub mod phase5_ops;
pub mod registries;
pub mod repo;
pub mod routes;
pub mod s3;
pub mod sso;
pub mod state;
pub mod tailscale_sidecar;
pub mod team_store;
pub mod templates;
pub mod totp;
pub mod updates;
pub mod ws;

use axum::{
    routing::{delete, get, patch, post, put},
    Router,
};
use state::AppState;
use tower_http::{cors::CorsLayer, trace::TraceLayer};

pub fn build_api_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(routes::health))
        // Headless node 1-line installer scripts
        .route("/install-node.sh", get(routes::install_node_sh))
        .route("/install-node.ps1", get(routes::install_node_ps1))
        // Auth & workspace bootstrap
        .route("/api/v1/auth/me", get(auth::auth_me))
        .route("/api/v1/auth/setup", post(auth::setup))
        .route("/api/v1/auth/login", post(auth::login))
        .route("/api/v1/auth/login/2fa", post(auth::login_two_factor))
        .route("/api/v1/auth/logout", post(auth::logout))
        .route("/api/v1/auth/providers", get(sso::list_auth_providers))
        .route("/api/v1/auth/password/forgot", post(auth::forgot_password))
        .route("/api/v1/auth/password/reset", post(auth::reset_password))
        .route("/api/v1/auth/2fa/status", get(auth::two_factor_status))
        .route("/api/v1/auth/2fa/setup", post(auth::two_factor_setup))
        .route("/api/v1/auth/2fa/enable", post(auth::two_factor_enable))
        .route("/api/v1/auth/2fa/disable", post(auth::two_factor_disable))
        .route("/api/v1/auth/oauth/github/start", get(sso::github_start))
        .route("/api/v1/auth/oauth/github/callback", get(sso::github_callback))
        .route("/api/v1/auth/oauth/oidc/start", get(sso::oidc_start))
        .route("/api/v1/auth/oauth/oidc/callback", get(sso::oidc_callback))
        // Nodes & enrollment
        .route("/api/v1/nodes", get(routes::list_nodes))
        .route("/api/v1/workspace/nodes", get(routes::list_workspace_nodes))
        .route("/api/v1/nodes/enroll-token", post(routes::create_enroll_token))
        .route("/api/v1/nodes/enroll", post(routes::enroll_node))
        .route("/api/v1/nodes/{id}/update-agent", post(mtls::update_node_agent))
        .route("/api/v1/nodes/{id}/mtls-cert", post(mtls::bind_node_client_cert))
        .route(
            "/api/v1/nodes/{id}/fans",
            get(routes::get_node_fans).post(routes::control_node_fans),
        )
        // Projects & applications
        .route(
            "/api/v1/projects",
            get(routes::list_projects).post(routes::create_project),
        )
        .route(
            "/api/v1/projects/{id}",
            get(routes::get_project)
                .patch(routes::update_project)
                .delete(routes::delete_project),
        )
        // Multi-environment & shared env vars per project
        .route(
            "/api/v1/projects/{id}/environments",
            get(registries::list_environments).post(registries::create_environment),
        )
        .route(
            "/api/v1/projects/{id}/environments/{env_id}",
            delete(registries::delete_environment),
        )
        .route(
            "/api/v1/projects/{id}/env",
            get(registries::list_shared_env_vars).put(registries::upsert_shared_env_var),
        )
        .route(
            "/api/v1/projects/{id}/env/{env_var_id}",
            delete(registries::delete_shared_env_var),
        )
        // Private container registries
        .route(
            "/api/v1/registries",
            get(registries::list_registries).post(registries::create_registry),
        )
        .route(
            "/api/v1/registries/{id}",
            delete(registries::delete_registry),
        )
        .route(
            "/api/v1/applications",
            get(routes::list_applications).post(routes::create_application),
        )
        .route(
            "/api/v1/applications/{id}",
            get(routes::get_application)
                .patch(phase2::update_application)
                .delete(routes::delete_application),
        )
        .route(
            "/api/v1/applications/{id}/webhook-secret",
            post(routes::rotate_webhook_secret),
        )
        .route(
            "/api/v1/applications/{id}/build-file",
            get(github::preview_build_file),
        )
        .route("/api/v1/applications/{id}/compose-services", get(compose::detect_services))
        // One-Click App Templates catalog & deploy
        .route("/api/v1/templates", get(templates::list_templates))
        .route(
            "/api/v1/templates/{template_id}/deploy",
            post(templates::deploy_template),
        )
        // Phase 2: Pre-deploy diff, rollback, container controls, terminal, PR previews
        .route(
            "/api/v1/applications/{id}/diff",
            get(phase2::pre_deploy_diff),
        )
        .route(
            "/api/v1/applications/{id}/deployments/{dep_id}/rollback",
            post(phase2::rollback_deployment),
        )
        .route(
            "/api/v1/applications/{id}/container/{action}",
            post(phase2::container_action),
        )
        .route(
            "/api/v1/applications/{id}/terminal/ticket",
            post(phase2::create_terminal_ticket),
        )
        .route(
            "/api/v1/applications/{id}/terminal/ws",
            get(ws::terminal_ws_handler),
        )
        .route(
            "/api/v1/applications/{id}/exec",
            post(phase2::exec_application_command),
        )
        .route(
            "/api/v1/applications/{id}/previews",
            get(phase2::list_previews),
        )
        .route(
            "/api/v1/applications/{id}/volumes",
            get(phase2::list_volumes).put(phase2::upsert_volume),
        )
        .route(
            "/api/v1/applications/{id}/volumes/{volume_id}",
            delete(phase2::delete_volume),
        )
        .route(
            "/api/v1/applications/{id}/service-links",
            get(phase2::list_service_links).post(phase2::create_service_link),
        )
        .route(
            "/api/v1/applications/{id}/service-links/{service_id}",
            delete(phase2::delete_service_link),
        )
        // Phase 5: Cron jobs, volume backups, uptime checks, deploy keys, fan curves, app migrate
        .route(
            "/api/v1/applications/{id}/cron-jobs",
            get(phase5_ops::list_cron_jobs).post(phase5_ops::create_cron_job),
        )
        .route(
            "/api/v1/applications/{id}/cron-jobs/{job_id}",
            delete(phase5_ops::delete_cron_job),
        )
        .route(
            "/api/v1/applications/{id}/cron-jobs/{job_id}/run",
            post(phase5_ops::run_cron_job_now),
        )
        .route(
            "/api/v1/applications/{id}/volume-backups",
            get(phase5_ops::list_volume_backups).post(phase5_ops::create_volume_backup_policy),
        )
        .route(
            "/api/v1/applications/{id}/volume-backups/{policy_id}/run",
            post(phase5_ops::trigger_volume_backup),
        )
        .route(
            "/api/v1/applications/{id}/migrate",
            post(phase5_git::migrate_application),
        )
        .route(
            "/api/v1/uptime/checks",
            get(phase5_ops::list_uptime_checks).post(phase5_ops::create_uptime_check),
        )
        .route(
            "/api/v1/uptime/checks/{id}",
            delete(phase5_ops::delete_uptime_check),
        )
        .route(
            "/api/v1/nodes/{id}/fan-curves",
            get(phase5_ops::list_fan_curves).put(phase5_ops::upsert_fan_curve),
        )
        .route(
            "/api/v1/git/deploy-keys",
            get(phase5_git::list_deploy_keys).post(phase5_git::create_deploy_key),
        )
        .route(
            "/api/v1/git/deploy-keys/{id}",
            delete(phase5_git::delete_deploy_key),
        )
        .route(
            "/api/v1/webhooks/git/{provider}/{app_id}",
            post(phase5_git::generic_git_webhook),
        )
        // Encrypted env variables
        .route(
            "/api/v1/applications/{id}/env-suggestions",
            get(env_detection::suggestions),
        )
        .route(
            "/api/v1/applications/{id}/env",
            get(routes::list_env_vars).put(routes::upsert_env_var),
        )
        .route(
            "/api/v1/applications/{id}/env/bulk",
            axum::routing::put(routes::upsert_env_vars_bulk),
        )
        .route(
            "/api/v1/applications/{id}/env/{key}",
            delete(routes::delete_env_var),
        )
        // Routes (Caddy domains)
        .route(
            "/api/v1/applications/{id}/routes",
            get(routes::list_routes).post(routes::create_route),
        )
        .route(
            "/api/v1/applications/{id}/routes/{route_id}",
            axum::routing::patch(routes::update_route).delete(routes::delete_route),
        )
        .route(
            "/api/v1/applications/{id}/tailscale-sidecar",
            get(tailscale_sidecar::get_sidecar)
                .put(tailscale_sidecar::upsert_sidecar)
                .delete(tailscale_sidecar::delete_sidecar),
        )
        // Global live invalidation SSE stream
        .route("/api/v1/events/stream", get(routes::stream_events))
        // Deployments & live SSE logs
        .route("/api/v1/deployments", get(routes::list_workspace_deployments))
        .route("/api/v1/deployments/history", get(routes::deployment_history))
        .route("/api/v1/deployments/{id}", get(routes::deployment_detail))
        .route("/api/v1/applications/{id}/deploy", post(routes::trigger_deploy))
        .route(
            "/api/v1/applications/{id}/deployments",
            get(routes::list_deployments),
        )
        .route(
            "/api/v1/deployments/{id}/logs",
            get(routes::get_deployment_logs),
        )
        .route(
            "/api/v1/deployments/{id}/logs/stream",
            get(routes::stream_deployment_logs),
        )
        // Signed GitHub webhook (push + pull_request previews)
        .route(
            "/api/v1/webhooks/github/{app_id}",
            post(routes::github_webhook),
        )
        .route(
            "/api/v1/webhooks/github-app/{connection_id}",
            post(github::github_app_webhook),
        )
        // GitHub App & PAT Connections (Vercel-style repo import)
        .route(
            "/api/v1/github/connections",
            get(github::list_github_connections),
        )
        .route(
            "/api/v1/github/connections/pat",
            post(github::connect_github_pat),
        )
        .route(
            "/api/v1/github/connections/{id}",
            delete(github::delete_github_connection),
        )
        .route(
            "/api/v1/github/app/manifest",
            post(github::create_github_app_manifest),
        )
        .route(
            "/api/v1/github/app/exchange",
            post(github::exchange_github_app_manifest),
        )
        .route(
            "/api/v1/github/connections/{id}/installation",
            post(github::attach_github_app_installation),
        )
        .route(
            "/api/v1/github/connections/{id}/sync",
            post(github::sync_github_app_installation),
        )
        .route(
            "/api/v1/github/connections/{id}/repos",
            get(github::list_github_repos),
        )
        .route(
            "/api/v1/github/connections/{id}/repos/{owner}/{repo}/inspect",
            get(github::inspect_github_repo),
        )
        // Domains & Wildcard Routing
        .route(
            "/api/v1/domains/settings",
            get(domains::get_domain_settings).put(domains::update_domain_settings),
        )
        .route(
            "/api/v1/domains/detect-ip",
            get(domains::detect_public_ip),
        )
        .route("/api/v1/domains/status", get(domains::get_dns_status))
        .route("/api/v1/domains/verify", post(domains::verify_domains))
        .route(
            "/api/v1/domains/connect",
            get(domains::get_domain_connect_status).post(domains::sign_domain_connect),
        )
        // Phase 3: Managed services, S3 backups, metrics, alerts, notifications, prune
        .route(
            "/api/v1/services",
            get(phase3::list_services).post(phase3::create_service),
        )
        .route(
            "/api/v1/services/{id}",
            get(phase3::get_service)
                .patch(phase3::update_service)
                .delete(phase3::delete_service),
        )
        .route(
            "/api/v1/services/{id}/connection",
            get(phase3::get_service_connection),
        )
        .route(
            "/api/v1/services/{id}/domain",
            get(service_domains::get).put(service_domains::put).delete(service_domains::delete),
        )
        .route(
            "/api/v1/services/{id}/container/{action}",
            post(phase3::service_container_action),
        )
        .route(
            "/api/v1/backups/policies",
            get(phase3::list_backup_policies).post(phase3::create_backup_policy),
        )
        .route(
            "/api/v1/backups/policies/{id}",
            delete(phase3::delete_backup_policy),
        )
        .route(
            "/api/v1/backups/policies/{id}/run",
            post(phase3::trigger_backup_policy),
        )
        .route("/api/v1/backups/runs", get(phase3::list_backup_runs))
        .route(
            "/api/v1/backups/runs/{id}/restore",
            post(phase3::restore_backup_run),
        )
        .route(
            "/api/v1/nodes/{id}/metrics",
            get(phase3::get_node_metrics),
        )
        .route(
            "/api/v1/nodes/{id}/routes",
            get(routes::list_node_routes),
        )
        .route(
            "/api/v1/nodes/{id}/proxy/reconcile",
            post(routes::reconcile_node_proxy),
        )
        .route(
            "/api/v1/nodes/{id}/proxy/{action}",
            post(routes::control_node_proxy),
        )
        .route(
            "/api/v1/nodes/{id}/tailscale/{action}",
            post(routes::control_node_tailscale),
        )
        .route(
            "/api/v1/nodes/{id}/prune",
            post(phase3::prune_node_docker),
        )
        .route(
            "/api/v1/nodes/{id}/containers",
            get(host_containers::list_node_containers),
        )
        .route(
            "/api/v1/nodes/{id}/containers/action",
            post(host_containers::control_node_containers),
        )
        .route("/api/v1/nodes/{id}/ports", get(ports::list_node_ports))
        .route("/api/v1/nodes/{id}/ports/check", post(ports::check_node_ports))
        .route(
            "/api/v1/nodes/{id}/ports/suggest",
            get(ports::suggest_node_ports),
        )
        .route(
            "/api/v1/applications/{id}/compose-ports/parse",
            post(ports::parse_application_compose_ports),
        )
        .route(
            "/api/v1/applications/{id}/compose-ports",
            put(ports::save_application_compose_ports),
        )
        .route(
            "/api/v1/templates/{template_id}/check-ports",
            post(ports::check_template_ports),
        )
        .route(
            "/api/v1/nodes/{id}/cleanup-policy",
            get(phase3::get_node_cleanup_policy).put(phase3::update_node_cleanup_policy),
        )
        .route(
            "/api/v1/alerts/rules",
            get(phase3::list_alert_rules).post(phase3::create_alert_rule),
        )
        .route(
            "/api/v1/alerts/rules/{id}",
            delete(phase3::delete_alert_rule),
        )
        .route("/api/v1/alerts/events", get(phase3::list_alert_events))
        .route("/api/v1/alerts/incidents", get(phase3::list_alert_incidents))
        .route("/api/v1/alerts/events/{id}", get(phase3::get_alert_detail))
        .route(
            "/api/v1/notifications/channels",
            get(phase3::list_notification_channels).post(phase3::create_notification_channel),
        )
        .route(
            "/api/v1/notifications/channels/{id}",
            delete(phase3::delete_notification_channel),
        )
        .route(
            "/api/v1/notifications/channels/{id}/test",
            post(phase3::test_notification_channel),
        )
        // Phase 4: Multi-workspace, team invitations, RBAC, API keys, audit logs, version
        .route(
            "/api/v1/workspaces",
            get(phase4::list_workspaces).post(phase4::create_workspace),
        )
        .route(
            "/api/v1/workspaces/{id}/switch",
            post(phase4::switch_workspace),
        )
        .route(
            "/api/v1/workspaces/{id}/onboarding",
            put(phase4::complete_workspace_onboarding),
        )
        .route("/api/v1/workspace/members", get(phase4::list_members))
        .route(
            "/api/v1/workspace/members/{user_id}",
            patch(phase4::update_member_role).delete(phase4::remove_member),
        )
        .route(
            "/api/v1/workspace/invitations",
            get(phase4::list_invitations).post(phase4::create_invitation),
        )
        .route(
            "/api/v1/invitations/accept",
            post(phase4::accept_invitation),
        )
        .route(
            "/api/v1/api-keys",
            get(phase4::list_api_keys).post(phase4::create_api_key),
        )
        .route("/api/v1/api-keys/{id}", delete(phase4::revoke_api_key))
        .route("/api/v1/audit-logs", get(phase4::list_audit_logs))
        .route("/api/v1/audit-logs/export", get(phase4::export_audit_logs))
        .route("/api/v1/system/version", get(phase4::system_version))
        .route("/api/v1/system/updates", get(updates::get_system_updates))
        .route(
            "/api/v1/system/updates/check",
            post(updates::post_check_updates),
        )
        .route(
            "/api/v1/system/updates/settings",
            put(updates::put_update_settings),
        )
        .route(
            "/api/v1/system/updates/head",
            post(updates::post_update_head),
        )
        .route(
            "/api/v1/system/updates/agents",
            post(updates::post_update_agents_rolling),
        )
        .route(
            "/api/v1/system/updates/history",
            get(updates::get_update_history),
        )
        // Agent WebSocket
        .route("/agent/ws", get(ws::agent_ws_handler))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

pub fn build_router(state: AppState) -> Router {
    let mcp = mcp::mcp_router(state.clone());
    let oauth = oauth::oauth_router();
    build_api_router(state.clone())
        .merge(mcp.with_state(state.clone()))
        .merge(oauth.with_state(state))
}
