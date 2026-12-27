use std::net::SocketAddr;

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
    pub tls_mode: String,
}

#[derive(Debug, Clone)]
pub struct GitHubOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Clone)]
pub struct OidcSsoConfig {
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub display_name: String,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: SocketAddr,
    pub public_url: String,
    pub web_url: Option<String>,
    pub domain_connect_signer_url: String,
    pub database_url: Option<String>,
    pub master_key: String,
    pub agent_token: String,
    pub heartbeat_interval_secs: u64,
    pub secure_cookies: bool,
    pub mtls_required: bool,
    pub agent_release_base_url: Option<String>,
    pub release_repo: String,
    pub updater_url: Option<String>,
    pub updater_token: Option<String>,
    pub smtp: Option<SmtpConfig>,
    pub github_oauth: Option<GitHubOAuthConfig>,
    pub oidc_sso: Option<OidcSsoConfig>,
    pub allow_sso_signup: bool,
}

impl ServerConfig {
    pub fn from_env() -> Self {
        let bind_addr = std::env::var("UPBERTH_BIND_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:8080".into())
            .parse()
            .expect("UPBERTH_BIND_ADDR must be a valid socket address (e.g. 127.0.0.1:8080)");

        let public_url = std::env::var("UPBERTH_PUBLIC_URL")
            .unwrap_or_else(|_| format!("http://{bind_addr}"));

        let web_url = std::env::var("UPBERTH_WEB_URL")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty());

        let domain_connect_signer_url = std::env::var("UPBERTH_DOMAIN_CONNECT_SIGNER_URL")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "https://domainconnect.upberth.nxdus.com".into());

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

        let mtls_required = std::env::var("UPBERTH_MTLS_REQUIRED")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        let agent_release_base_url = std::env::var("UPBERTH_AGENT_RELEASE_BASE_URL")
            .ok()
            .filter(|v| !v.trim().is_empty());

        let release_repo = std::env::var("UPBERTH_RELEASE_REPO")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "Nxdus/upberth".into());

        let updater_url = std::env::var("UPBERTH_UPDATER_URL")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty());

        let updater_token = std::env::var("UPBERTH_UPDATER_TOKEN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let smtp = std::env::var("SMTP_HOST")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|host| SmtpConfig {
                host,
                port: std::env::var("SMTP_PORT")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(587),
                username: std::env::var("SMTP_USERNAME")
                    .ok()
                    .filter(|v| !v.trim().is_empty()),
                password: std::env::var("SMTP_PASSWORD")
                    .ok()
                    .filter(|v| !v.trim().is_empty()),
                from: std::env::var("SMTP_FROM")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
                    .unwrap_or_else(|| "Upberth <no-reply@upberth.local>".into()),
                tls_mode: std::env::var("SMTP_TLS")
                    .unwrap_or_else(|_| "starttls".into())
                    .to_ascii_lowercase(),
            });

        let github_oauth = match (
            std::env::var("GITHUB_OAUTH_CLIENT_ID")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            std::env::var("GITHUB_OAUTH_CLIENT_SECRET")
                .ok()
                .filter(|v| !v.trim().is_empty()),
        ) {
            (Some(client_id), Some(client_secret)) => Some(GitHubOAuthConfig {
                client_id,
                client_secret,
            }),
            _ => None,
        };

        let oidc_sso = match (
            std::env::var("OIDC_ISSUER_URL")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            std::env::var("OIDC_CLIENT_ID")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            std::env::var("OIDC_CLIENT_SECRET")
                .ok()
                .filter(|v| !v.trim().is_empty()),
        ) {
            (Some(issuer_url), Some(client_id), Some(client_secret)) => Some(OidcSsoConfig {
                issuer_url,
                client_id,
                client_secret,
                display_name: std::env::var("OIDC_DISPLAY_NAME")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
                    .unwrap_or_else(|| "SSO".into()),
            }),
            _ => None,
        };

        let allow_sso_signup = std::env::var("UPBERTH_ALLOW_SSO_SIGNUP")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        Self {
            bind_addr,
            public_url,
            web_url,
            domain_connect_signer_url,
            database_url,
            master_key,
            agent_token,
            heartbeat_interval_secs,
            secure_cookies,
            mtls_required,
            agent_release_base_url,
            release_repo,
            updater_url,
            updater_token,
            smtp,
            github_oauth,
            oidc_sso,
            allow_sso_signup,
        }
    }
}

#[cfg(test)]
impl ServerConfig {
    pub fn test_default() -> Self {
        Self {
            bind_addr: "127.0.0.1:0".parse().unwrap(),
            public_url: "http://127.0.0.1:8080".into(),
            web_url: Some("http://127.0.0.1:3000".into()),
            domain_connect_signer_url: "https://domainconnect.upberth.nxdus.com".into(),
            database_url: None,
            master_key: "unit-test-master-key-32bytes-000".into(),
            agent_token: "test-token".into(),
            heartbeat_interval_secs: 5,
            secure_cookies: false,
            mtls_required: false,
            agent_release_base_url: None,
            release_repo: "Nxdus/upberth".into(),
            updater_url: None,
            updater_token: None,
            smtp: None,
            github_oauth: None,
            oidc_sso: None,
            allow_sso_signup: false,
        }
    }
}
