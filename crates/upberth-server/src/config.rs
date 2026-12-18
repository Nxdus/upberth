use std::net::SocketAddr;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: SocketAddr,
    pub public_url: String,
    pub database_url: Option<String>,
    pub master_key: String,
    pub agent_token: String,
    pub heartbeat_interval_secs: u64,
    pub secure_cookies: bool,
}

impl ServerConfig {
    pub fn from_env() -> Self {
        let bind_addr = std::env::var("UPBERTH_BIND_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:8080".into())
            .parse()
            .expect("UPBERTH_BIND_ADDR must be a valid socket address (e.g. 127.0.0.1:8080)");

        let public_url = std::env::var("UPBERTH_PUBLIC_URL")
            .unwrap_or_else(|_| format!("http://{bind_addr}"));

        let database_url = std::env::var("DATABASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty());

        let master_key = std::env::var("UPBERTH_MASTER_KEY")
            .unwrap_or_else(|_| "dev-only-insecure-master-key-change-me-32bytes".into());

        let agent_token = std::env::var("UPBERTH_AGENT_TOKEN")
            .unwrap_or_else(|_| "dev-bootstrap-token".into());

        let heartbeat_interval_secs = std::env::var("UPBERTH_HEARTBEAT_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(5);

        let secure_cookies = std::env::var("UPBERTH_SECURE_COOKIES")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        Self {
            bind_addr,
            public_url,
            database_url,
            master_key,
            agent_token,
            heartbeat_interval_secs,
            secure_cookies,
        }
    }
}
