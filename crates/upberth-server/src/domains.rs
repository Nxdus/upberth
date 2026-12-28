use std::{collections::HashMap, net::IpAddr, sync::Arc, time::Duration};

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use tokio::sync::RwLock;
use tracing::warn;
use upberth_protocol::CustomTlsCert;
use uuid::Uuid;

use crate::{auth::AuthUser, routes::reconcile_workspace_node_proxy, state::AppState};

type ApiErr = (StatusCode, Json<Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(json!({ "error": msg.into() })))
}

#[derive(Debug, Clone, FromRow)]
pub struct DomainSettingsRow {
    pub workspace_id: Uuid,
    pub panel_domain: Option<String>,
    pub panel_auto_https: bool,
    pub panel_web_port: i32,
    pub panel_api_port: i32,
    pub wildcard_domain: Option<String>,
    pub wildcard_auto_https: bool,
    pub server_public_ip: Option<String>,
    pub origin_cert_pem: Option<String>,
    pub origin_key_ciphertext: Option<Vec<u8>>,
    pub origin_key_nonce: Option<Vec<u8>>,
    pub origin_cert_domains: Option<String>,
    pub origin_cert_fingerprint: Option<String>,
    pub updated_at: DateTime<Utc>,
}

impl DomainSettingsRow {
    pub fn default_for(workspace_id: Uuid) -> Self {
        Self {
            workspace_id,
            panel_domain: None,
            panel_auto_https: true,
            panel_web_port: 3000,
            panel_api_port: 8080,
            wildcard_domain: None,
            wildcard_auto_https: true,
            server_public_ip: None,
            origin_cert_pem: None,
            origin_key_ciphertext: None,
            origin_key_nonce: None,
            origin_cert_domains: None,
            origin_cert_fingerprint: None,
            updated_at: Utc::now(),
        }
    }

    pub fn into_public(self) -> DomainSettingsPublic {
        let panel_url = self.panel_domain.as_ref().map(|d| {
            let scheme = if self.panel_auto_https {
                "https"
            } else {
                "http"
            };
            format!("{scheme}://{d}")
        });
        let origin_cert_configured = self.origin_cert_pem.is_some()
            && self.origin_key_ciphertext.is_some()
            && self.origin_key_nonce.is_some();
        let origin_cert_domains = resolve_cert_domains(&self);
        DomainSettingsPublic {
            workspace_id: self.workspace_id,
            panel_domain: self.panel_domain,
            panel_url,
            panel_auto_https: self.panel_auto_https,
            panel_web_port: self.panel_web_port,
            panel_api_port: self.panel_api_port,
            wildcard_domain: self.wildcard_domain,
            wildcard_auto_https: self.wildcard_auto_https,
            server_public_ip: self.server_public_ip,
            origin_cert_configured,
            origin_cert_domains,
            origin_cert_fingerprint: self.origin_cert_fingerprint,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DomainSettingsPublic {
    pub workspace_id: Uuid,
    pub panel_domain: Option<String>,
    pub panel_url: Option<String>,
    pub panel_auto_https: bool,
    pub panel_web_port: i32,
    pub panel_api_port: i32,
    pub wildcard_domain: Option<String>,
    pub wildcard_auto_https: bool,
    pub server_public_ip: Option<String>,
    pub origin_cert_configured: bool,
    pub origin_cert_domains: Vec<String>,
    pub origin_cert_fingerprint: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct DomainStore {
    pg: Option<PgPool>,
    mem: Arc<RwLock<HashMap<Uuid, DomainSettingsRow>>>,
}

impl DomainStore {
    pub fn from_pool(pg: Option<PgPool>) -> Self {
        Self {
            pg,
            mem: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn get(&self, workspace_id: Uuid) -> Result<DomainSettingsRow, String> {
        if let Some(pool) = &self.pg {
            let row = sqlx::query_as::<_, DomainSettingsRow>(
                r#"
                SELECT workspace_id, panel_domain, panel_auto_https, panel_web_port, panel_api_port,
                       wildcard_domain, wildcard_auto_https, server_public_ip,
                       origin_cert_pem, origin_key_ciphertext, origin_key_nonce,
                       origin_cert_domains, origin_cert_fingerprint, updated_at
                FROM domain_settings
                WHERE workspace_id = $1
                "#,
            )
            .bind(workspace_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
            return Ok(row.unwrap_or_else(|| DomainSettingsRow::default_for(workspace_id)));
        }

        let guard = self.mem.read().await;
        Ok(guard
            .get(&workspace_id)
            .cloned()
            .unwrap_or_else(|| DomainSettingsRow::default_for(workspace_id)))
    }

    pub async fn upsert(&self, row: DomainSettingsRow) -> Result<DomainSettingsRow, String> {
        if let Some(pool) = &self.pg {
            let saved = sqlx::query_as::<_, DomainSettingsRow>(
                r#"
                INSERT INTO domain_settings (
                    workspace_id, panel_domain, panel_auto_https, panel_web_port, panel_api_port,
                    wildcard_domain, wildcard_auto_https, server_public_ip,
                    origin_cert_pem, origin_key_ciphertext, origin_key_nonce,
                    origin_cert_domains, origin_cert_fingerprint, updated_at
                )
                VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
                ON CONFLICT (workspace_id) DO UPDATE SET
                    panel_domain = EXCLUDED.panel_domain,
                    panel_auto_https = EXCLUDED.panel_auto_https,
                    panel_web_port = EXCLUDED.panel_web_port,
                    panel_api_port = EXCLUDED.panel_api_port,
                    wildcard_domain = EXCLUDED.wildcard_domain,
                    wildcard_auto_https = EXCLUDED.wildcard_auto_https,
                    server_public_ip = EXCLUDED.server_public_ip,
                    origin_cert_pem = EXCLUDED.origin_cert_pem,
                    origin_key_ciphertext = EXCLUDED.origin_key_ciphertext,
                    origin_key_nonce = EXCLUDED.origin_key_nonce,
                    origin_cert_domains = EXCLUDED.origin_cert_domains,
                    origin_cert_fingerprint = EXCLUDED.origin_cert_fingerprint,
                    updated_at = EXCLUDED.updated_at
                RETURNING workspace_id, panel_domain, panel_auto_https, panel_web_port, panel_api_port,
                          wildcard_domain, wildcard_auto_https, server_public_ip,
                          origin_cert_pem, origin_key_ciphertext, origin_key_nonce,
                          origin_cert_domains, origin_cert_fingerprint, updated_at
                "#,
            )
            .bind(row.workspace_id)
            .bind(&row.panel_domain)
            .bind(row.panel_auto_https)
            .bind(row.panel_web_port)
            .bind(row.panel_api_port)
            .bind(&row.wildcard_domain)
            .bind(row.wildcard_auto_https)
            .bind(&row.server_public_ip)
            .bind(&row.origin_cert_pem)
            .bind(&row.origin_key_ciphertext)
            .bind(&row.origin_key_nonce)
            .bind(&row.origin_cert_domains)
            .bind(&row.origin_cert_fingerprint)
            .bind(row.updated_at)
            .fetch_one(pool)
            .await
            .map_err(|e| e.to_string())?;
            return Ok(saved);
        }

        self.mem.write().await.insert(row.workspace_id, row.clone());
        Ok(row)
    }
}

pub fn normalize_domain(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let host_only = without_scheme
        .split('/')
        .next()
        .unwrap_or(without_scheme)
        .split(':')
        .next()
        .unwrap_or(without_scheme)
        .trim()
        .trim_start_matches("*.")
        .trim_end_matches('.')
        .to_ascii_lowercase();

    if host_only.is_empty() {
        return Ok(None);
    }

    if !host_only.contains('.')
        || host_only.starts_with('-')
        || host_only.ends_with('-')
        || host_only.contains("..")
        || !host_only
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err(format!("Invalid domain name: {raw}"));
    }

    Ok(Some(host_only))
}

#[allow(dead_code)]
pub fn build_wildcard_host(app_slug: &str, wildcard_domain: &str) -> String {
    let slug = app_slug
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let safe_slug = if slug.is_empty() {
        "app".to_string()
    } else {
        slug
    };
    let base = wildcard_domain
        .trim()
        .trim_start_matches("*.")
        .to_ascii_lowercase();
    format!("{safe_slug}.{base}")
}

fn origin_key_aad(workspace_id: Uuid) -> String {
    format!("{workspace_id}:origin_tls_key")
}

pub fn normalize_cert_domains(raw: &str) -> Result<Vec<String>, String> {
    let mut domains = Vec::new();
    for part in raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let without_scheme = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or(trimmed);
        let host = without_scheme
            .split('/')
            .next()
            .unwrap_or(without_scheme)
            .split(':')
            .next()
            .unwrap_or(without_scheme)
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let (is_wildcard, base) = match host.strip_prefix("*.") {
            Some(rest) => (true, rest),
            None => (false, host.as_str()),
        };
        if !base.contains('.')
            || base.starts_with('-')
            || base.ends_with('-')
            || base.contains("..")
            || !base
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        {
            return Err(format!("Invalid certificate domain pattern: {trimmed}"));
        }
        let pattern = if is_wildcard {
            format!("*.{base}")
        } else {
            base.to_string()
        };
        if !domains.contains(&pattern) {
            domains.push(pattern);
        }
    }
    Ok(domains)
}

fn resolve_cert_domains(row: &DomainSettingsRow) -> Vec<String> {
    if let Some(raw) = row.origin_cert_domains.as_deref() {
        if let Ok(list) = normalize_cert_domains(raw) {
            if !list.is_empty() {
                return list;
            }
        }
    }
    let mut out = Vec::new();
    if let Some(base) = row.wildcard_domain.as_deref() {
        out.push(base.to_string());
        out.push(format!("*.{base}"));
    }
    if let Some(panel) = row.panel_domain.as_deref() {
        let covered_by_wildcard = row
            .wildcard_domain
            .as_deref()
            .is_some_and(|base| panel.ends_with(&format!(".{base}")));
        if !covered_by_wildcard && !out.iter().any(|d| d == panel) {
            out.push(panel.to_string());
        }
    }
    out
}

pub fn validate_private_key_pem(pem: &str) -> Result<(), String> {
    let trimmed = pem.trim();
    const KINDS: [&str; 3] = ["PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"];
    for kind in KINDS {
        let begin = format!("-----BEGIN {kind}-----");
        let end = format!("-----END {kind}-----");
        if let Some(start_idx) = trimmed.find(&begin) {
            let after_begin = &trimmed[start_idx + begin.len()..];
            if let Some(end_idx) = after_begin.find(&end) {
                if !after_begin[..end_idx].trim().is_empty() {
                    return Ok(());
                }
            }
        }
    }
    Err("PEM private key block not found".into())
}

pub async fn build_workspace_tls_certs(state: &AppState, workspace_id: Uuid) -> Vec<CustomTlsCert> {
    let Ok(row) = state.domains.get(workspace_id).await else {
        return Vec::new();
    };
    let (Some(cert_pem), Some(ct), Some(nonce)) = (
        row.origin_cert_pem.clone(),
        row.origin_key_ciphertext.clone(),
        row.origin_key_nonce.clone(),
    ) else {
        return Vec::new();
    };
    let domains = resolve_cert_domains(&row);
    if domains.is_empty() {
        return Vec::new();
    }
    let key_pem = match state.secrets.decrypt(&ct, &nonce, &origin_key_aad(workspace_id)) {
        Ok(k) => k,
        Err(err) => {
            warn!(%workspace_id, %err, "Failed to decrypt Origin CA private key");
            return Vec::new();
        }
    };
    vec![CustomTlsCert {
        id: format!("ws-{}", workspace_id.simple()),
        domains,
        cert_pem,
        key_pem,
    }]
}

/// Returns the workspace's configured Panel URL if set, otherwise falls back to server config `public_url`.
pub async fn effective_public_url(state: &AppState, workspace_id: Uuid) -> String {
    if let Ok(settings) = state.domains.get(workspace_id).await {
        if let Some(domain) = settings.panel_domain.as_deref() {
            let scheme = if settings.panel_auto_https {
                "https"
            } else {
                "http"
            };
            return format!("{scheme}://{domain}");
        }
    }
    state.config.public_url.trim_end_matches('/').to_string()
}

// ---------- HTTP Handlers ----------

pub async fn get_domain_settings(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<DomainSettingsPublic>, ApiErr> {
    let row = state
        .domains
        .get(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(row.into_public()))
}

#[derive(Debug, Deserialize)]
pub struct UpdateDomainSettingsRequest {
    pub panel_domain: Option<String>,
    pub panel_auto_https: Option<bool>,
    pub panel_web_port: Option<i32>,
    pub panel_api_port: Option<i32>,
    pub wildcard_domain: Option<String>,
    pub wildcard_auto_https: Option<bool>,
    pub server_public_ip: Option<String>,
    pub origin_cert_pem: Option<String>,
    pub origin_key_pem: Option<String>,
    pub origin_cert_domains: Option<String>,
    pub clear_origin_cert: Option<bool>,
    pub reconcile_node_id: Option<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct UpdateDomainSettingsResponse {
    pub settings: DomainSettingsPublic,
    pub reconciled_routes: Option<usize>,
    pub reconcile_error: Option<String>,
}

pub async fn update_domain_settings(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<UpdateDomainSettingsRequest>,
) -> Result<Json<UpdateDomainSettingsResponse>, ApiErr> {
    if crate::team_store::role_rank(&sess.workspace.role) < crate::team_store::role_rank("admin") {
        return Err(err_json(
            StatusCode::FORBIDDEN,
            "This action requires an admin role or higher",
        ));
    }
    let mut row = state
        .domains
        .get(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let _domain_write = if body.panel_domain.is_some() {
        Some(crate::service_domains::DOMAIN_WRITES.lock().await)
    } else {
        None
    };
    if let Some(raw) = body.panel_domain.as_deref() {
        row.panel_domain =
            normalize_domain(raw).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
        if let Some(host) = &row.panel_domain {
            if state.ops.list_service_domains(sess.workspace.id).await
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
                .iter().any(|domain| &domain.host == host)
            {
                return Err(err_json(StatusCode::CONFLICT, "This domain is assigned to a managed service"));
            }
        }
    }
    if let Some(v) = body.panel_auto_https {
        row.panel_auto_https = v;
    }
    if let Some(port) = body.panel_web_port {
        if !(1..=65535).contains(&port) {
            return Err(err_json(StatusCode::BAD_REQUEST, "Invalid panel_web_port"));
        }
        row.panel_web_port = port;
    }
    if let Some(port) = body.panel_api_port {
        if !(1..=65535).contains(&port) {
            return Err(err_json(StatusCode::BAD_REQUEST, "Invalid panel_api_port"));
        }
        row.panel_api_port = port;
    }
    if let Some(raw) = body.wildcard_domain.as_deref() {
        row.wildcard_domain =
            normalize_domain(raw).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    }
    if let Some(v) = body.wildcard_auto_https {
        row.wildcard_auto_https = v;
    }
    if let Some(ip_raw) = body.server_public_ip {
        let ip = ip_raw.trim();
        if ip.is_empty() {
            row.server_public_ip = None;
        } else {
            ip.parse::<IpAddr>()
                .map_err(|_| err_json(StatusCode::BAD_REQUEST, "Invalid server IP address"))?;
            row.server_public_ip = Some(ip.to_string());
        }
    }

    if body.clear_origin_cert == Some(true) {
        row.origin_cert_pem = None;
        row.origin_key_ciphertext = None;
        row.origin_key_nonce = None;
        row.origin_cert_domains = None;
        row.origin_cert_fingerprint = None;
    } else {
        if let Some(raw_domains) = body.origin_cert_domains.as_deref() {
            let parsed = normalize_cert_domains(raw_domains)
                .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
            row.origin_cert_domains = if parsed.is_empty() {
                None
            } else {
                Some(parsed.join(", "))
            };
        }

        let cert_pem = body
            .origin_cert_pem
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let key_pem = body
            .origin_key_pem
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match (cert_pem, key_pem) {
            (Some(cert), Some(key)) => {
                let fp = crate::mtls::fingerprint_from_pem(cert)
                    .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
                validate_private_key_pem(key)
                    .map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
                let (ct, nonce) = state
                    .secrets
                    .encrypt(key, &origin_key_aad(sess.workspace.id))
                    .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
                row.origin_cert_pem = Some(cert.to_string());
                row.origin_key_ciphertext = Some(ct);
                row.origin_key_nonce = Some(nonce);
                row.origin_cert_fingerprint = Some(fp);
            }
            (Some(_), None) | (None, Some(_)) => {
                return Err(err_json(
                    StatusCode::BAD_REQUEST,
                    "Provide both Origin Certificate PEM and Private Key PEM",
                ));
            }
            (None, None) => {}
        }
    }

    row.updated_at = Utc::now();
    let saved = state
        .domains
        .upsert(row)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let origin_cert_configured = saved.origin_cert_pem.is_some()
        && saved.origin_key_ciphertext.is_some()
        && saved.origin_key_nonce.is_some();
    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "domain.settings.updated",
            "workspace",
            sess.workspace.id.to_string(),
            json!({
                "panel_domain": saved.panel_domain,
                "wildcard_domain": saved.wildcard_domain,
                "origin_cert_configured": origin_cert_configured,
                "origin_cert_fingerprint": saved.origin_cert_fingerprint,
            }),
        )
        .await;

    let mut reconciled_routes = None;
    let mut reconcile_error = None;
    if let Some(node_id) = body.reconcile_node_id {
        match reconcile_workspace_node_proxy(&state, sess.workspace.id, node_id).await {
            Ok(count) => reconciled_routes = Some(count),
            Err(e) => reconcile_error = Some(e),
        }
    }

    Ok(Json(UpdateDomainSettingsResponse {
        settings: saved.into_public(),
        reconciled_routes,
        reconcile_error,
    }))
}

#[derive(Debug, Serialize)]
pub struct DetectIpResponse {
    pub ip: String,
}

#[derive(Debug, Deserialize)]
struct IpifyBody {
    ip: String,
}

pub async fn detect_public_ip(AuthUser(_sess): AuthUser) -> Result<Json<DetectIpResponse>, ApiErr> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let res = client
        .get("https://api.ipify.org?format=json")
        .send()
        .await
        .map_err(|e| {
            err_json(
                StatusCode::BAD_GATEWAY,
                format!("Could not detect public IP: {e}"),
            )
        })?;

    let body: IpifyBody = res.json().await.map_err(|e| {
        err_json(
            StatusCode::BAD_GATEWAY,
            format!("Invalid IP lookup response: {e}"),
        )
    })?;

    Ok(Json(DetectIpResponse { ip: body.ip }))
}

// ---------------------------------------------------------------------------
// DNS status, DNS verification (with Cloudflare CIDR cache) & Domain Connect
// ---------------------------------------------------------------------------

pub(crate) fn is_valid_fqdn(raw: &str) -> bool {
    let host = raw.trim().to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    if host.is_empty() || host.len() > 253 || !host.contains('.') {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

pub(crate) fn ip_in_cidr(ip: IpAddr, cidr: &str) -> bool {
    let Some((base_str, prefix_str)) = cidr.split_once('/') else {
        return false;
    };
    let (Ok(base), Ok(prefix)) = (base_str.parse::<IpAddr>(), prefix_str.parse::<u8>()) else {
        return false;
    };
    match (ip, base) {
        (IpAddr::V4(addr), IpAddr::V4(net)) if prefix <= 32 => {
            let mask = if prefix == 0 {
                0u32
            } else {
                u32::MAX << (32 - prefix)
            };
            (u32::from(addr) & mask) == (u32::from(net) & mask)
        }
        (IpAddr::V6(addr), IpAddr::V6(net)) if prefix <= 128 => {
            let mask = if prefix == 0 {
                0u128
            } else {
                u128::MAX << (128 - prefix)
            };
            (u128::from(addr) & mask) == (u128::from(net) & mask)
        }
        _ => false,
    }
}

pub(crate) fn is_cloudflare_approval_url(
    value: &str,
    service: &str,
    hostname: &str,
    ip: &str,
) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    if url.scheme() != "https" || url.host_str() != Some("dash.cloudflare.com") {
        return false;
    }
    if url.port().is_some() || !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return false;
    }
    let expected_path = format!(
        "/domainconnect/v2/domainTemplates/providers/upberth.nxdus.com/services/{service}/apply"
    );
    if url.path() != expected_path {
        return false;
    }
    let mut params: HashMap<String, String> = HashMap::new();
    for (k, v) in url.query_pairs() {
        if params.insert(k.into_owned(), v.into_owned()).is_some() {
            return false;
        }
    }
    let allowed_with_host = ["domain", "groupId", "host", "ip", "key", "sig"];
    let allowed_without_host = ["domain", "groupId", "ip", "key", "sig"];
    let has_host = params.contains_key("host");
    let expected_keys: &[&str] = if has_host {
        &allowed_with_host
    } else {
        &allowed_without_host
    };
    if params.len() != expected_keys.len() || !expected_keys.iter().all(|k| params.contains_key(*k)) {
        return false;
    }
    let Ok(parsed_ip) = ip.parse::<IpAddr>() else {
        return false;
    };
    let expected_group = if parsed_ip.is_ipv4() { "ipv4" } else { "ipv6" };
    let domain = params.get("domain").map(String::as_str).unwrap_or("");
    let derived_host = match params.get("host").map(String::as_str) {
        Some(h) if !h.is_empty() => format!("{h}.{domain}"),
        _ => domain.to_string(),
    };
    !domain.is_empty()
        && derived_host == hostname
        && params.get("ip").map(String::as_str) == Some(ip)
        && params.get("groupId").map(String::as_str) == Some(expected_group)
        && params.get("key").is_some_and(|v| !v.is_empty())
        && params.get("sig").is_some_and(|v| !v.is_empty())
}

#[derive(Debug, Deserialize)]
struct DohAnswer {
    #[serde(rename = "type")]
    record_type: u16,
    data: String,
}

#[derive(Debug, Deserialize)]
struct DohResponse {
    #[serde(default)]
    #[serde(rename = "Answer")]
    answer: Vec<DohAnswer>,
}

async fn resolve_doh_addresses(host: &str, record_type: &str) -> Result<Vec<IpAddr>, String> {
    let want_type = match record_type {
        "A" => 1u16,
        "AAAA" => 28u16,
        _ => return Err("Unsupported record type".into()),
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| e.to_string())?;
    let res = client
        .get("https://dns.google/resolve")
        .query(&[("name", host), ("type", record_type)])
        .send()
        .await
        .map_err(|e| format!("DNS lookup failed: {e}"))?;
    if !res.status().is_success() {
        return Err(format!("DNS resolver returned HTTP {}", res.status()));
    }
    let body: DohResponse = res.json().await.map_err(|e| e.to_string())?;
    let addrs = body
        .answer
        .into_iter()
        .filter(|a| a.record_type == want_type)
        .filter_map(|a| a.data.trim().parse::<IpAddr>().ok())
        .collect();
    Ok(addrs)
}

#[derive(Debug, Clone, Deserialize)]
struct CloudflareIpsBody {
    result: CloudflareIpsResult,
}

#[derive(Debug, Clone, Deserialize)]
struct CloudflareIpsResult {
    #[serde(default)]
    ipv4_cidrs: Vec<String>,
    #[serde(default)]
    ipv6_cidrs: Vec<String>,
}

async fn fetch_cloudflare_cidrs(is_ipv4: bool) -> Result<Vec<String>, String> {
    type CloudflareIpsCache = RwLock<Option<(DateTime<Utc>, CloudflareIpsResult)>>;
    static CACHE: std::sync::OnceLock<CloudflareIpsCache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| RwLock::new(None));
    {
        let guard = cache.read().await;
        if let Some((fetched_at, ref data)) = *guard {
            if Utc::now().signed_duration_since(fetched_at).num_seconds() < 3600 {
                return Ok(if is_ipv4 {
                    data.ipv4_cidrs.clone()
                } else {
                    data.ipv6_cidrs.clone()
                });
            }
        }
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| e.to_string())?;
    let body: CloudflareIpsBody = client
        .get("https://api.cloudflare.com/client/v4/ips")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let out = if is_ipv4 {
        body.result.ipv4_cidrs.clone()
    } else {
        body.result.ipv6_cidrs.clone()
    };
    *cache.write().await = Some((Utc::now(), body.result));
    Ok(out)
}

#[derive(Debug, Deserialize)]
pub struct DnsStatusQuery {
    pub host: String,
}

pub async fn get_dns_status(
    AuthUser(_sess): AuthUser,
    axum::extract::Query(query): axum::extract::Query<DnsStatusQuery>,
) -> Result<Json<Value>, ApiErr> {
    let hostname = query
        .host
        .trim()
        .to_ascii_lowercase()
        .trim_end_matches('.')
        .to_string();
    if !is_valid_fqdn(&hostname) {
        return Err(err_json(StatusCode::BAD_REQUEST, "Invalid hostname"));
    }
    let (res_a, res_aaaa) = tokio::join!(
        resolve_doh_addresses(&hostname, "A"),
        resolve_doh_addresses(&hostname, "AAAA")
    );
    let resolves = res_a.as_ref().is_ok_and(|v| !v.is_empty())
        || res_aaaa.as_ref().is_ok_and(|v| !v.is_empty());
    if resolves {
        return Ok(Json(json!({ "status": "resolved", "hostname": hostname })));
    }
    if res_a.is_err() || res_aaaa.is_err() {
        return Err(err_json(StatusCode::BAD_GATEWAY, "DNS check unavailable"));
    }
    Ok(Json(json!({ "status": "missing", "hostname": hostname })))
}

#[derive(Debug, Deserialize)]
pub struct VerifyDomainsRequest {
    #[serde(default)]
    pub wildcard_domain: String,
    #[serde(default)]
    pub panel_domain: String,
    pub server_public_ip: String,
}

pub async fn verify_domains(
    AuthUser(_sess): AuthUser,
    Json(body): Json<VerifyDomainsRequest>,
) -> Result<Json<Value>, ApiErr> {
    let wildcard = body.wildcard_domain.trim().to_ascii_lowercase();
    let wildcard = wildcard.strip_prefix("*.").unwrap_or(&wildcard).trim_end_matches('.');
    let panel = body.panel_domain.trim().to_ascii_lowercase();
    let panel = panel.trim_end_matches('.');
    let ip_str = body.server_public_ip.trim();

    let probe = &Uuid::new_v4().simple().to_string()[..12];
    if !wildcard.is_empty() && !is_valid_fqdn(&format!("{probe}.{wildcard}")) {
        return Err(err_json(StatusCode::BAD_REQUEST, "Enter a valid Apps domain."));
    }
    if !panel.is_empty() && !is_valid_fqdn(panel) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Enter a valid Upberth panel domain.",
        ));
    }
    if wildcard.is_empty() && panel.is_empty() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Enter a domain or choose Skip for now.",
        ));
    }
    let expected_ip: IpAddr = ip_str
        .parse()
        .map_err(|_| err_json(StatusCode::BAD_REQUEST, "Enter a valid server IP address."))?;
    let record_type = if expected_ip.is_ipv4() { "A" } else { "AAAA" };

    let mut checks: Vec<(String, String)> = Vec::new();
    if !wildcard.is_empty() {
        checks.push((format!("*.{wildcard}"), format!("{probe}.{wildcard}")));
    }
    if !panel.is_empty() {
        checks.push((panel.to_string(), panel.to_string()));
    }

    let mut mismatches: Vec<(String, Vec<IpAddr>)> = Vec::new();
    for (label, query_host) in checks {
        let addresses = resolve_doh_addresses(&query_host, record_type)
            .await
            .map_err(|_| err_json(StatusCode::BAD_GATEWAY, "Could not check public DNS. Try again."))?;
        if addresses.is_empty() || !addresses.iter().all(|a| *a == expected_ip) {
            mismatches.push((label, addresses));
        }
    }

    let has_non_empty_mismatch = mismatches.iter().any(|(_, a)| !a.is_empty());
    let cf_cidrs = if has_non_empty_mismatch {
        fetch_cloudflare_cidrs(expected_ip.is_ipv4()).await.ok()
    } else {
        None
    };

    let failures: Vec<String> = mismatches
        .iter()
        .filter(|(_, addrs)| {
            let Some(ref cidrs) = cf_cidrs else {
                return true;
            };
            addrs.is_empty()
                || !addrs
                    .iter()
                    .all(|a| cidrs.iter().any(|cidr| ip_in_cidr(*a, cidr)))
        })
        .map(|(name, _)| name.clone())
        .collect();

    if !failures.is_empty() {
        return Err(err_json(
            StatusCode::UNPROCESSABLE_ENTITY,
            format!(
                "DNS is not ready for {}. Check the {record_type} record points to {expected_ip}, then try again.",
                failures.join(", ")
            ),
        ));
    }

    Ok(Json(json!({ "proxied": !mismatches.is_empty() })))
}

pub async fn get_domain_connect_status(
    AuthUser(_sess): AuthUser,
    State(state): State<AppState>,
) -> Json<Value> {
    let url = format!("{}/v1/status", state.config.domain_connect_signer_url);
    let enabled = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(2500))
        .build()
    {
        Ok(client) => match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => resp
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("enabled").and_then(Value::as_bool))
                .unwrap_or(false),
            _ => false,
        },
        Err(_) => false,
    };
    Json(json!({ "enabled": enabled }))
}

#[derive(Debug, Deserialize)]
pub struct DomainConnectDraft {
    pub hostname: String,
    pub ip: String,
}

#[derive(Debug, Deserialize)]
pub struct DomainConnectSignRequest {
    pub service: String,
    pub draft: Option<DomainConnectDraft>,
}

pub async fn sign_domain_connect(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<DomainConnectSignRequest>,
) -> Result<Json<Value>, ApiErr> {
    if crate::team_store::role_rank(&sess.workspace.role) < crate::team_store::role_rank("admin") {
        return Err(err_json(
            StatusCode::FORBIDDEN,
            "This action requires an admin role or higher",
        ));
    }
    let service = body.service.as_str();
    if service != "wildcard" && service != "panel" {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Choose a DNS record to connect.",
        ));
    }
    let settings = state
        .domains
        .get(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .into_public();

    let (hostname, ip) = match body.draft {
        Some(d) => (
            d.hostname.trim().to_ascii_lowercase(),
            d.ip.trim().to_string(),
        ),
        None => {
            let saved_host = if service == "wildcard" {
                settings.wildcard_domain.unwrap_or_default()
            } else {
                settings.panel_domain.unwrap_or_default()
            };
            (saved_host, settings.server_public_ip.unwrap_or_default())
        }
    };
    if !is_valid_fqdn(&hostname) || ip.parse::<IpAddr>().is_err() {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Enter a valid domain and server IP first.",
        ));
    }

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let sign_url = format!("{}/v1/sign", state.config.domain_connect_signer_url);
    let resp = client
        .post(sign_url)
        .json(&json!({ "service": service, "hostname": hostname, "ip": ip }))
        .send()
        .await
        .map_err(|_| {
            err_json(
                StatusCode::BAD_GATEWAY,
                "Could not prepare Cloudflare approval. Try again or download the zone file.",
            )
        })?;
    let status = resp.status();
    let result: Value = resp.json().await.map_err(|_| {
        err_json(
            StatusCode::BAD_GATEWAY,
            "The Upberth signing service returned an invalid response.",
        )
    })?;
    if !status.is_success() {
        let msg = result
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The Upberth signing service is unavailable.");
        return Err(err_json(
            StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
            msg,
        ));
    }
    let approval_url = result.get("url").and_then(Value::as_str).unwrap_or("");
    if !is_cloudflare_approval_url(approval_url, service, &hostname, &ip) {
        return Err(err_json(
            StatusCode::BAD_GATEWAY,
            "The signing service returned an invalid Cloudflare approval URL.",
        ));
    }
    Ok(Json(json!({ "url": approval_url })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_validates_domains() {
        assert_eq!(
            normalize_domain("  https://*.Apps.Example.COM/  ").unwrap(),
            Some("apps.example.com".into())
        );
        assert_eq!(normalize_domain("   ").unwrap(), None);
        assert!(normalize_domain("localhost").is_err());
        assert!(normalize_domain("bad domain.com").is_err());
    }

    #[test]
    fn builds_wildcard_host() {
        assert_eq!(
            build_wildcard_host("tiwder-app", "*.apps.example.com"),
            "tiwder-app.apps.example.com"
        );
    }

    #[test]
    fn validates_fqdn_cidr_and_cloudflare_approval_urls() {
        assert!(is_valid_fqdn("apps.example.com"));
        assert!(!is_valid_fqdn("localhost"));
        assert!(!is_valid_fqdn("-bad.example.com"));

        assert!(ip_in_cidr("104.21.10.5".parse().unwrap(), "104.16.0.0/13"));
        assert!(!ip_in_cidr("1.2.3.4".parse().unwrap(), "104.16.0.0/13"));
        assert!(ip_in_cidr(
            "2606:4700:4700::1111".parse().unwrap(),
            "2606:4700::/32"
        ));

        let valid_url = "https://dash.cloudflare.com/domainconnect/v2/domainTemplates/providers/upberth.nxdus.com/services/panel/apply?domain=example.com&host=upberth&ip=1.2.3.4&groupId=ipv4&key=k1&sig=s1";
        assert!(is_cloudflare_approval_url(valid_url, "panel", "upberth.example.com", "1.2.3.4"));
        assert!(!is_cloudflare_approval_url(valid_url, "wildcard", "upberth.example.com", "1.2.3.4"));
        assert!(!is_cloudflare_approval_url("https://evil.example.com/domainconnect", "panel", "upberth.example.com", "1.2.3.4"));
        assert!(!is_cloudflare_approval_url(&format!("{valid_url}#frag"), "panel", "upberth.example.com", "1.2.3.4"));
    }

    #[tokio::test]
    async fn domain_settings_panel_and_wildcard_routes_in_caddy() {
        use crate::{
            config::ServerConfig,
            repo::{CreateApplicationInput, Repository},
            routes::build_node_caddy_routes,
        };
        use upberth_protocol::BuildStrategy;

        let state = AppState::new(
            ServerConfig {
                bind_addr: "127.0.0.1:8080".parse().unwrap(),
                public_url: "http://127.0.0.1:8080".into(),
                database_url: None,
                master_key: "test-master-key-32-bytes-minimum!!".into(),
                agent_token: "test-agent-token".into(),
                heartbeat_interval_secs: 5,
                secure_cookies: false,
                ..ServerConfig::test_default()
            },
            Repository::in_memory(),
        );
        let ws = Uuid::new_v4();
        let node_id = Uuid::new_v4();

        let mut row = DomainSettingsRow::default_for(ws);
        row.panel_domain = Some("upberth.example.com".into());
        row.wildcard_domain = Some("apps.example.com".into());
        state.domains.upsert(row).await.unwrap();

        assert_eq!(
            effective_public_url(&state, ws).await,
            "https://upberth.example.com"
        );

        let project = state
            .repo
            .create_project(ws, "core", "Core")
            .await
            .unwrap();
        let app = state
            .repo
            .create_application(CreateApplicationInput {
                workspace_id: ws,
                project_id: project.id,
                environment_id: project.default_environment_id,
                node_id: Some(node_id),
                slug: "tiwder-app".into(),
                name: "tiwder-app".into(),
                build_strategy: BuildStrategy::Dockerfile,
                git_repository: None,
                git_branch: Some("main".into()),
                github_connection_id: None,
                github_repo_full_name: None,
                image: None,
                dockerfile_path: None,
                compose_path: None,
                inline_compose_yaml: None,
                inline_compose_files_json: None,
                compose_port_overrides_json: None,
                healthcheck_path: None,
                container_port: 4545,
                webhook_secret: None,
            })
            .await
            .unwrap();

        let host = build_wildcard_host(&app.slug, "apps.example.com");
        state
            .repo
            .create_route(
                ws,
                app.id,
                &host,
                "/",
                4545,
                true,
                None,
                upberth_protocol::RouteExposureMode::Domain,
                None,
                false,
                upberth_protocol::TailscaleProtocol::Https,
            )
            .await
            .unwrap();

        let caddy_routes = build_node_caddy_routes(&state, ws, node_id).await.unwrap();
        assert_eq!(caddy_routes.len(), 4);
        assert_eq!(caddy_routes[0].host, "upberth.example.com");
        assert_eq!(caddy_routes[0].path_prefix, "/api/v1/");
        assert_eq!(caddy_routes[1].path_prefix, "/agent/ws");
        assert_eq!(caddy_routes[2].path_prefix, "/");
        assert_eq!(caddy_routes[3].host, "tiwder-app.apps.example.com");
        assert_eq!(caddy_routes[3].upstream, "host.docker.internal:4545");
    }

    #[test]
    fn validates_cert_domains_and_private_keys() {
        assert_eq!(
            normalize_cert_domains("nxdus.com, *.NXDUS.COM\nhttps://upberth.nxdus.com/").unwrap(),
            vec!["nxdus.com", "*.nxdus.com", "upberth.nxdus.com"]
        );
        assert!(normalize_cert_domains("localhost").is_err());
        assert!(validate_private_key_pem(
            "-----BEGIN PRIVATE KEY-----\nMIIE\n-----END PRIVATE KEY-----"
        )
        .is_ok());
        assert!(validate_private_key_pem(
            "-----BEGIN EC PRIVATE KEY-----\nMHcC\n-----END EC PRIVATE KEY-----"
        )
        .is_ok());
        assert!(validate_private_key_pem("not a key").is_err());
    }

    #[tokio::test]
    async fn origin_cert_encrypts_at_rest_and_never_leaks_in_public_view() {
        use crate::{config::ServerConfig, repo::Repository};

        let state = AppState::new(
            ServerConfig {
                bind_addr: "127.0.0.1:8080".parse().unwrap(),
                public_url: "http://127.0.0.1:8080".into(),
                database_url: None,
                master_key: "test-master-key-32-bytes-minimum!!".into(),
                agent_token: "test-agent-token".into(),
                heartbeat_interval_secs: 5,
                secure_cookies: false,
                ..ServerConfig::test_default()
            },
            Repository::in_memory(),
        );
        let ws = Uuid::new_v4();
        let cert_pem = "-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----";
        let key_pem = "-----BEGIN PRIVATE KEY-----\nBAUG\n-----END PRIVATE KEY-----";
        let (ct, nonce) = state.secrets.encrypt(key_pem, &origin_key_aad(ws)).unwrap();

        let mut row = DomainSettingsRow::default_for(ws);
        row.wildcard_domain = Some("nxdus.com".into());
        row.panel_domain = Some("upberth.nxdus.com".into());
        row.origin_cert_pem = Some(cert_pem.into());
        row.origin_key_ciphertext = Some(ct);
        row.origin_key_nonce = Some(nonce);
        row.origin_cert_fingerprint = Some(crate::mtls::fingerprint_from_pem(cert_pem).unwrap());
        state.domains.upsert(row.clone()).await.unwrap();

        let public_json = serde_json::to_string(&row.into_public()).unwrap();
        assert!(!public_json.contains("PRIVATE KEY"));
        assert!(!public_json.contains("BAUG"));

        let certs = build_workspace_tls_certs(&state, ws).await;
        assert_eq!(certs.len(), 1);
        assert_eq!(certs[0].domains, vec!["nxdus.com", "*.nxdus.com"]);
        assert_eq!(certs[0].cert_pem, cert_pem);
        assert_eq!(certs[0].key_pem, key_pem);
    }
}
