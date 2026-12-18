pub mod auth;
pub mod config;
pub mod crypto;
pub mod models;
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
        .route("/api/v1/projects", get(routes::list_projects).post(routes::create_project))
        .route(
            "/api/v1/applications",
            get(routes::list_applications).post(routes::create_application),
        )
        .route(
            "/api/v1/applications/{id}",
            get(routes::get_application).delete(routes::delete_application),
        )
        .route(
            "/api/v1/applications/{id}/webhook-secret",
            post(routes::rotate_webhook_secret),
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
        // Signed GitHub webhook
        .route("/api/v1/webhooks/github/{app_id}", post(routes::github_webhook))
        // Agent WebSocket
        .route("/agent/ws", get(ws::agent_ws_handler))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
