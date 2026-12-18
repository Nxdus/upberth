pub mod auth;
pub mod config;
pub mod crypto;
pub mod models;
pub mod notifier;
pub mod ops_store;
pub mod phase2;
pub mod phase3;
pub mod repo;
pub mod routes;
pub mod state;
pub mod ws;

use axum::{
    routing::{delete, get, post},
    Router,
};
use state::AppState;
use tower_http::{cors::CorsLayer, trace::TraceLayer};

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(routes::health))
        // Auth & workspace bootstrap
        .route("/api/v1/auth/me", get(auth::auth_me))
        .route("/api/v1/auth/setup", post(auth::setup))
        .route("/api/v1/auth/login", post(auth::login))
        .route("/api/v1/auth/logout", post(auth::logout))
        // Nodes & enrollment
        .route("/api/v1/nodes", get(routes::list_nodes))
        .route("/api/v1/workspace/nodes", get(routes::list_workspace_nodes))
        .route("/api/v1/nodes/enroll-token", post(routes::create_enroll_token))
        .route("/api/v1/nodes/enroll", post(routes::enroll_node))
        // Projects & applications
        .route(
            "/api/v1/projects",
            get(routes::list_projects).post(routes::create_project),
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
            "/api/v1/applications/{id}/previews",
            get(phase2::list_previews),
        )
        // Encrypted env variables
        .route(
            "/api/v1/applications/{id}/env",
            get(routes::list_env_vars).put(routes::upsert_env_var),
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
            delete(routes::delete_route),
        )
        // Deployments & live SSE logs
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
        // Phase 3: Managed services, S3 backups, metrics, alerts, notifications, prune
        .route(
            "/api/v1/services",
            get(phase3::list_services).post(phase3::create_service),
        )
        .route(
            "/api/v1/services/{id}",
            delete(phase3::delete_service),
        )
        .route(
            "/api/v1/services/{id}/connection",
            get(phase3::get_service_connection),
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
            "/api/v1/nodes/{id}/prune",
            post(phase3::prune_node_docker),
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
        // Agent WebSocket
        .route("/agent/ws", get(ws::agent_ws_handler))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
