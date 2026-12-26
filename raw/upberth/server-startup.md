# Upberth server startup

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/crates/upberth-server/src/main.rs
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** crates/upberth-server/src/main.rs

```rust
use sqlx::postgres::PgPoolOptions;
use tokio::net::TcpListener;
use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use upberth_server::{build_router, config::ServerConfig, repo::Repository, state::AppState};

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "upberth_server=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = ServerConfig::from_env();

    let repo = match &config.database_url {
        Some(url) => {
            info!("Connecting to PostgreSQL...");
            let pool = PgPoolOptions::new()
                .max_connections(10)
                .connect(url)
                .await
                .expect("Failed to connect to PostgreSQL");

            sqlx::migrate!("./migrations")
                .run(&pool)
                .await
                .expect("Failed to run PostgreSQL migrations");

            info!("PostgreSQL connected and migrations applied");
            let repo = Repository::postgres(pool);
            match repo.mark_all_nodes_offline().await {
                Ok(count) if count > 0 => {
                    info!(count, "Reset stale online nodes to offline on startup");
                }
                Ok(_) => {}
                Err(err) => {
                    warn!(error = %err, "Failed to reset stale node statuses on startup");
                }
            }
            repo
        }
        None => {
            warn!("DATABASE_URL not set; running in ephemeral in-memory dev mode without PostgreSQL");
            Repository::in_memory()
        }
    };

    let bind_addr = config.bind_addr;
    let state = AppState::new(config, repo);
    upberth_server::phase3::spawn_cleanup_scheduler(state.clone());
    upberth_server::phase3::spawn_backup_scheduler(state.clone());
    upberth_server::updates::spawn_update_scheduler(state.clone());
    let app = build_router(state);

    let listener = TcpListener::bind(bind_addr)
        .await
        .expect("Failed to bind TCP listener");
    info!(%bind_addr, "upberth-server listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server exited with error");
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    info!("Shutdown signal received, stopping upberth-server");
}
```
