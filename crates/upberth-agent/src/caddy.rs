use std::{collections::HashMap, process::Stdio, time::Duration};

use serde_json::{json, Map, Value};
use tokio::{io::AsyncWriteExt, process::Command};
use tracing::{info, warn};
use upberth_protocol::{
    CaddyRouteSpec, CustomTlsCert, ProxyAction, ProxyControlCommand, ProxyControlResponse,
    ReconcileRoutesResult, RouteExposureMode,
};

pub const PROXY_CONTAINER_NAME: &str = "upberth-proxy";
pub const PROXY_IMAGE: &str = "caddy:2-alpine";
pub const PROXY_NETWORK: &str = "upberth-net";
pub const INTERNAL_ROUTE_HEADER: &str = "X-Upberth-Internal-Route";
const ORIGIN_CERTS_DIR: &str = "/data/origin-certs";

fn is_safe_cert_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Matches a lowercase hostname against an exact domain or single-level wildcard (`*.example.com`).
pub fn host_matches_cert_pattern(host: &str, pattern: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let pattern = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || pattern.is_empty() {
        return false;
    }
    if let Some(base) = pattern.strip_prefix("*.") {
        let Some(sub) = host.strip_suffix(&format!(".{base}")) else {
            return false;
        };
        !sub.is_empty() && !sub.contains('.')
    } else {
        host == pattern
    }
}

/// Builds the full Caddy JSON payload, attaching custom TLS certificates (e.g. Cloudflare Origin CA)
/// via `apps.tls.certificates.load_files` and skipping ACME management for matched HTTPS hosts.
pub fn build_caddy_config_with_tls(routes: &[CaddyRouteSpec], tls_certs: &[CustomTlsCert]) -> Value {
    let mut servers_cfg = build_caddy_servers_config(routes);

    let mut https_hosts: Vec<String> = Vec::new();
    for route in routes {
        if route.exposure_mode == RouteExposureMode::Domain
            && route.auto_https
            && !route.host.is_empty()
            && !https_hosts.contains(&route.host)
        {
            https_hosts.push(route.host.clone());
        }
    }

    let mut load_files: Vec<Value> = Vec::new();
    let mut tls_policies: Vec<Value> = Vec::new();
    let mut skip_certificates: Vec<String> = Vec::new();

    if !https_hosts.is_empty() && !tls_certs.is_empty() {
        for cert in tls_certs {
            if !is_safe_cert_id(&cert.id) {
                warn!(cert_id = %cert.id, "Skipping custom TLS cert with unsafe id");
                continue;
            }
            let matched: Vec<String> = https_hosts
                .iter()
                .filter(|host| {
                    !skip_certificates.contains(*host)
                        && cert
                            .domains
                            .iter()
                            .any(|pattern| host_matches_cert_pattern(host, pattern))
                })
                .cloned()
                .collect();
            if matched.is_empty() {
                continue;
            }
            let tag = format!("upberth-origin-{}", cert.id);
            load_files.push(json!({
                "certificate": format!("{ORIGIN_CERTS_DIR}/{}.crt", cert.id),
                "key": format!("{ORIGIN_CERTS_DIR}/{}.key", cert.id),
                "tags": [tag]
            }));
            tls_policies.push(json!({
                "match": { "sni": matched },
                "certificate_selection": { "any_tag": [tag] }
            }));
            skip_certificates.extend(matched);
        }
    }

    let mut apps = Map::new();
    if !load_files.is_empty() {
        if let Some(https_srv) = servers_cfg
            .as_object_mut()
            .and_then(|s| s.get_mut("upberth"))
            .and_then(Value::as_object_mut)
        {
            https_srv.insert(
                "automatic_https".into(),
                json!({
                    "disable_redirects": true,
                    "skip_certificates": skip_certificates
                }),
            );
            if https_hosts.iter().any(|h| !skip_certificates.contains(h)) {
                tls_policies.push(json!({}));
            }
            https_srv.insert("tls_connection_policies".into(), Value::Array(tls_policies));
        }
        apps.insert(
            "tls".into(),
            json!({
                "certificates": {
                    "load_files": load_files
                }
            }),
        );
    }

    apps.insert("http".into(), json!({ "servers": servers_cfg }));
    json!({
        "admin": {
            "listen": "0.0.0.0:2019"
        },
        "apps": Value::Object(apps)
    })
}

async fn write_proxy_file(path: &str, content: &str) -> Result<(), String> {
    let mut child = Command::new("docker")
        .args([
            "exec",
            "-i",
            PROXY_CONTAINER_NAME,
            "sh",
            "-c",
            "mkdir -p /data/origin-certs && chmod 700 /data/origin-certs && umask 077 && cat > \"$1\"",
            "--",
            path,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed spawning docker exec to write Origin CA cert: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(content.as_bytes())
            .await
            .map_err(|e| format!("Failed writing Origin CA cert to proxy stdin: {e}"))?;
    }

    let output = child
        .wait_with_output()
        .await
        .map_err(|e| format!("Failed waiting for docker exec: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "Failed writing Origin CA certificate into upberth-proxy".into()
        } else {
            format!("Failed writing Origin CA certificate into upberth-proxy: {stderr}")
        });
    }
    Ok(())
}

async fn sync_origin_certs_to_proxy(tls_certs: &[CustomTlsCert]) -> Result<(), String> {
    let valid: Vec<&CustomTlsCert> = tls_certs
        .iter()
        .filter(|c| is_safe_cert_id(&c.id))
        .collect();

    if valid.is_empty() {
        let _ = Command::new("docker")
            .args([
                "exec",
                PROXY_CONTAINER_NAME,
                "sh",
                "-c",
                "rm -rf /data/origin-certs",
            ])
            .output()
            .await;
        return Ok(());
    }

    let keep_files: Vec<String> = valid
        .iter()
        .flat_map(|c| [format!("{}.crt", c.id), format!("{}.key", c.id)])
        .collect();

    for cert in valid {
        write_proxy_file(
            &format!("{ORIGIN_CERTS_DIR}/{}.crt", cert.id),
            &cert.cert_pem,
        )
        .await?;
        write_proxy_file(
            &format!("{ORIGIN_CERTS_DIR}/{}.key", cert.id),
            &cert.key_pem,
        )
        .await?;
    }

    // Remove stale certificate/key files no longer present in the active config.
    let mut args = vec![
        "exec".to_string(),
        PROXY_CONTAINER_NAME.to_string(),
        "sh".to_string(),
        "-c".to_string(),
        "for f in /data/origin-certs/*; do [ -e \"$f\" ] || continue; b=$(basename \"$f\"); keep=0; for k in \"$@\"; do [ \"$b\" = \"$k\" ] && keep=1; done; [ \"$keep\" = 1 ] || rm -f \"$f\"; done".to_string(),
        "--".to_string(),
    ];
    args.extend(keep_files);
    let _ = Command::new("docker").args(&args).output().await;
    Ok(())
}

fn needs_caddy_bridge(route: &CaddyRouteSpec) -> bool {
    route.compose_target.is_some()
        && matches!(
            route.exposure_mode,
            RouteExposureMode::LocalPort | RouteExposureMode::Tailscale
        )
        && route.tailscale_protocol != upberth_protocol::TailscaleProtocol::Tcp
}

fn build_host_route_json(route: &CaddyRouteSpec) -> Value {
    let proxy = json!({
        "handler": "reverse_proxy",
        "upstreams": [{ "dial": route.upstream }]
    });
    if let Some(target) = &route.service_bucket {
        return json!({
            "@id": format!("upberth-route-{}", route.route_id),
            "match": [{ "host": [route.host] }],
            "handle": [{
                "handler": "subroute",
                "routes": [
                    {
                        "match": [{
                            "method": ["GET", "HEAD"],
                            "path_regexp": {
                                "pattern": format!(r"^/{}/[^/].*$", target.bucket.replace('.', r"\."))
                            },
                            "not": [{
                                "path_regexp": { "pattern": r"(^|/)\.{1,2}(/|$)|%" }
                            }],
                            "expression": r#"{http.request.uri.query} == """#
                        }],
                        "handle": [proxy],
                        "terminal": true
                    },
                    { "handle": [{ "handler": "static_response", "status_code": 404 }] }
                ]
            }],
            "terminal": true
        });
    }
    let mut matcher = json!({
        "host": [route.host]
    });
    if route.path_prefix != "/" && !route.path_prefix.is_empty() {
        let prefix = format!("{}*", route.path_prefix.trim_end_matches('*'));
        matcher["path"] = json!([prefix]);
    }

    json!({
        "@id": format!("upberth-route-{}", route.route_id),
        "match": [matcher],
        "handle": [proxy],
        "terminal": true
    })
}

fn build_bridge_route_json(route: &CaddyRouteSpec) -> Value {
    json!({
        "@id": format!("upberth-bridge-{}", route.route_id),
        "match": [{
            "header": {
                INTERNAL_ROUTE_HEADER: [route.route_id.to_string()]
            }
        }],
        "handle": [
            {
                "handler": "reverse_proxy",
                "upstreams": [
                    { "dial": route.upstream }
                ],
                "headers": {
                    "request": {
                        "delete": [INTERNAL_ROUTE_HEADER]
                    }
                }
            }
        ],
        "terminal": true
    })
}

/// Builds the full `apps.http.servers` map for Caddy:
/// - `upberth_http` (`:80`, `automatic_https.disable = true`): handles Compose internal header
///   bridges (`X-Upberth-Internal-Route`), `LocalDomain` routes, HTTP-only `Domain` routes,
///   and explicit 308 HTTP->HTTPS redirects ONLY for HTTPS `Domain` hosts (so bridge/Tailscale
///   and `.local` traffic on `:80` is never caught in a Caddy 308 redirect loop).
/// - `upberth` (`:443`, `automatic_https.disable_redirects = true`): present only when at least
///   one `Domain` route requests `auto_https: true`.
pub fn build_caddy_servers_config(routes: &[CaddyRouteSpec]) -> Value {
    let bridge_routes: Vec<&CaddyRouteSpec> = routes
        .iter()
        .filter(|r| needs_caddy_bridge(r))
        .collect();

    let http_host_routes: Vec<&CaddyRouteSpec> = routes
        .iter()
        .filter(|r| {
            r.exposure_mode == RouteExposureMode::LocalDomain
                || (r.exposure_mode == RouteExposureMode::Domain && !r.auto_https)
        })
        .collect();

    let https_host_routes: Vec<&CaddyRouteSpec> = routes
        .iter()
        .filter(|r| r.exposure_mode == RouteExposureMode::Domain && r.auto_https)
        .collect();

    let mut http_routes: Vec<Value> = bridge_routes
        .iter()
        .map(|r| build_bridge_route_json(r))
        .collect();
    http_routes.extend(http_host_routes.iter().map(|r| build_host_route_json(r)));

    let mut https_hosts: Vec<String> = Vec::new();
    for route in &https_host_routes {
        if !route.host.is_empty() && !https_hosts.contains(&route.host) {
            https_hosts.push(route.host.clone());
        }
    }
    if !https_hosts.is_empty() {
        http_routes.push(json!({
            "@id": "upberth-https-redirect",
            "match": [{ "host": https_hosts }],
            "handle": [{
                "handler": "static_response",
                "status_code": 308,
                "headers": {
                    "Location": ["https://{http.request.host}{http.request.uri}"]
                }
            }],
            "terminal": true
        }));
    }

    let mut servers = Map::new();
    servers.insert(
        "upberth_http".into(),
        json!({
            "listen": [":80"],
            "automatic_https": { "disable": true },
            "routes": http_routes
        }),
    );

    if !https_host_routes.is_empty() {
        let https_routes: Vec<Value> = https_host_routes
            .iter()
            .map(|r| build_host_route_json(r))
            .collect();
        servers.insert(
            "upberth".into(),
            json!({
                "listen": [":443"],
                "automatic_https": { "disable_redirects": true },
                "routes": https_routes
            }),
        );
    }

    Value::Object(servers)
}

pub async fn check_caddy_admin_reachable(admin_url: &str) -> bool {
    let base = admin_url.trim_end_matches('/');
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    client
        .get(format!("{base}/config/"))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

async fn wait_for_caddy_admin(admin_url: &str, max_attempts: usize) -> bool {
    for _ in 0..max_attempts {
        if check_caddy_admin_reachable(admin_url).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    false
}

async fn is_proxy_container_running() -> bool {
    Command::new("docker")
        .args(["inspect", "-f", "{{.State.Running}}", PROXY_CONTAINER_NAME])
        .output()
        .await
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true")
        .unwrap_or(false)
}

async fn proxy_container_exists() -> bool {
    Command::new("docker")
        .args(["inspect", PROXY_CONTAINER_NAME])
        .output()
        .await
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub async fn control_proxy(
    admin_url: &str,
    cmd: ProxyControlCommand,
) -> ProxyControlResponse {
    match cmd.action {
        ProxyAction::Status => {
            let running = is_proxy_container_running().await;
            let admin_reachable = check_caddy_admin_reachable(admin_url).await;
            ProxyControlResponse {
                request_id: cmd.request_id,
                success: true,
                running,
                admin_reachable,
                output: if admin_reachable {
                    "Caddy Admin API is reachable".into()
                } else if running {
                    "Proxy container is running but Admin API is not reachable".into()
                } else {
                    "Proxy container is stopped".into()
                },
                error: None,
            }
        }
        ProxyAction::Stop => {
            if !proxy_container_exists().await {
                return ProxyControlResponse {
                    request_id: cmd.request_id,
                    success: true,
                    running: false,
                    admin_reachable: check_caddy_admin_reachable(admin_url).await,
                    output: "Proxy container is not running".into(),
                    error: None,
                };
            }
            match Command::new("docker")
                .args(["stop", PROXY_CONTAINER_NAME])
                .output()
                .await
            {
                Ok(out) if out.status.success() => ProxyControlResponse {
                    request_id: cmd.request_id,
                    success: true,
                    running: false,
                    admin_reachable: check_caddy_admin_reachable(admin_url).await,
                    output: "Stopped upberth-proxy container".into(),
                    error: None,
                },
                Ok(out) => ProxyControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    running: is_proxy_container_running().await,
                    admin_reachable: check_caddy_admin_reachable(admin_url).await,
                    output: String::new(),
                    error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(err) => ProxyControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    running: false,
                    admin_reachable: false,
                    output: String::new(),
                    error: Some(format!("Failed running docker stop: {err}")),
                },
            }
        }
        ProxyAction::Restart => {
            if !proxy_container_exists().await {
                return Box::pin(control_proxy(
                    admin_url,
                    ProxyControlCommand {
                        request_id: cmd.request_id,
                        action: ProxyAction::Start,
                    },
                ))
                .await;
            }
            match Command::new("docker")
                .args(["restart", PROXY_CONTAINER_NAME])
                .output()
                .await
            {
                Ok(out) if out.status.success() => {
                    let admin_reachable = wait_for_caddy_admin(admin_url, 10).await;
                    let running = is_proxy_container_running().await;
                    ProxyControlResponse {
                        request_id: cmd.request_id,
                        success: running,
                        running,
                        admin_reachable,
                        output: "Restarted upberth-proxy container".into(),
                        error: if !admin_reachable {
                            Some("Container restarted but Caddy Admin API :2019 did not respond".into())
                        } else {
                            None
                        },
                    }
                }
                Ok(out) => ProxyControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    running: is_proxy_container_running().await,
                    admin_reachable: check_caddy_admin_reachable(admin_url).await,
                    output: String::new(),
                    error: Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                },
                Err(err) => ProxyControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    running: false,
                    admin_reachable: false,
                    output: String::new(),
                    error: Some(format!("Failed running docker restart: {err}")),
                },
            }
        }
        ProxyAction::Start => {
            // Ensure shared Docker network exists
            let _ = Command::new("docker")
                .args(["network", "create", PROXY_NETWORK])
                .output()
                .await;

            let output_res = if proxy_container_exists().await {
                Command::new("docker")
                    .args(["start", PROXY_CONTAINER_NAME])
                    .output()
                    .await
            } else {
                Command::new("docker")
                    .args([
                        "run",
                        "-d",
                        "--name",
                        PROXY_CONTAINER_NAME,
                        "--restart",
                        "unless-stopped",
                        "--network",
                        PROXY_NETWORK,
                        "--add-host=host.docker.internal:host-gateway",
                        "-p",
                        "80:80",
                        "-p",
                        "443:443",
                        "-p",
                        "127.0.0.1:2019:2019",
                        "-v",
                        "upberth_caddy_data:/data",
                        "-v",
                        "upberth_caddy_config:/config",
                        PROXY_IMAGE,
                        "sh",
                        "-c",
                        "printf '{\n  admin 0.0.0.0:2019\n}\n' > /etc/caddy/Caddyfile && exec caddy run --config /etc/caddy/Caddyfile --adapter caddyfile",
                    ])
                    .output()
                    .await
            };

            match output_res {
                Ok(out) if out.status.success() => {
                    let admin_reachable = wait_for_caddy_admin(admin_url, 12).await;
                    let running = is_proxy_container_running().await;
                    info!(running, admin_reachable, "Started upberth-proxy container");
                    ProxyControlResponse {
                        request_id: cmd.request_id,
                        success: running && admin_reachable,
                        running,
                        admin_reachable,
                        output: format!("Started {PROXY_CONTAINER_NAME} ({PROXY_IMAGE})"),
                        error: if !admin_reachable {
                            Some("Container started but Caddy Admin API :2019 is not reachable yet".into())
                        } else {
                            None
                        },
                    }
                }
                Ok(out) => {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    warn!(%stderr, "Failed starting upberth-proxy container");
                    ProxyControlResponse {
                        request_id: cmd.request_id,
                        success: false,
                        running: is_proxy_container_running().await,
                        admin_reachable: check_caddy_admin_reachable(admin_url).await,
                        output: String::new(),
                        error: Some(if stderr.is_empty() {
                            "Docker failed to start upberth-proxy".into()
                        } else {
                            stderr
                        }),
                    }
                }
                Err(err) => ProxyControlResponse {
                    request_id: cmd.request_id,
                    success: false,
                    running: false,
                    admin_reachable: false,
                    output: String::new(),
                    error: Some(format!("Failed spawning docker: {err}")),
                },
            }
        }
    }
}

#[allow(dead_code)]
pub async fn reconcile_routes(
    admin_url: &str,
    routes: &[CaddyRouteSpec],
) -> ReconcileRoutesResult {
    reconcile_routes_with_tls(admin_url, routes, &[]).await
}

pub async fn reconcile_routes_with_tls(
    admin_url: &str,
    routes: &[CaddyRouteSpec],
    tls_certs: &[CustomTlsCert],
) -> ReconcileRoutesResult {
    let base = admin_url.trim_end_matches('/');
    let service_errors = std::sync::Mutex::new(std::collections::HashMap::new());
    let service_errors = &service_errors;
    let resolved: Vec<_> = futures_util::future::join_all(routes.iter().cloned().map(|mut route| async move {
        if let Some(target) = &route.service_bucket {
            match crate::compose::service_bucket_upstream(route.route_id, &target.container_name, PROXY_CONTAINER_NAME).await {
                Ok(upstream) => route.upstream = upstream,
                Err(error) => {
                    service_errors.lock().unwrap().insert(route.route_id, error);
                    return None;
                }
            }
        }
        if let Some(target) = &route.compose_target {
            match crate::compose::route_upstream(target, PROXY_CONTAINER_NAME).await {
                Ok(Some(upstream)) => route.upstream = upstream,
                Ok(None) => {
                    warn!(host = %route.host, service = %target.service, "Compose service port is unavailable");
                    return None;
                }
                Err(err) => {
                    warn!(host = %route.host, %err, "Could not resolve Compose route");
                    return None;
                }
            }
        } else if let Some(target) = &route.container_target {
            match crate::compose::container_route_upstream(target, PROXY_CONTAINER_NAME).await {
                Ok(Some(upstream)) => route.upstream = upstream,
                Ok(None) => {
                    warn!(host = %route.host, container = %target.container_name, "Application container is stopped");
                    return None;
                }
                Err(err) => {
                    warn!(host = %route.host, %err, "Could not resolve application route");
                    return None;
                }
            }
        }
        Some(route)
    }))
    .await
    .into_iter()
    .flatten()
    .collect();
    let routes = resolved.as_slice();
    let caddy_host_route_count = routes
        .iter()
        .filter(|r| {
            matches!(
                r.exposure_mode,
                RouteExposureMode::Domain | RouteExposureMode::LocalDomain
            )
        })
        .count();
    let caddy_bridge_route_count = routes.iter().filter(|r| needs_caddy_bridge(r)).count();
    let caddy_route_count = caddy_host_route_count + caddy_bridge_route_count;

    let mut caddy_applied = 0usize;
    let mut errors: Vec<String> = Vec::new();

    let should_reconcile_caddy =
        caddy_route_count > 0 || check_caddy_admin_reachable(admin_url).await;

    if should_reconcile_caddy {
        let cert_sync_err = sync_origin_certs_to_proxy(tls_certs).await.err();
        if let Some(err) = cert_sync_err {
            warn!(%err, "Failed syncing Origin CA certificates to upberth-proxy");
            errors.push(err);
        }
        let full_config = if errors.is_empty() {
            build_caddy_config_with_tls(routes, tls_certs)
        } else {
            build_caddy_config_with_tls(routes, &[])
        };

        match reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
        {
            Ok(client) => {
                let endpoint = format!("{base}/load");
                match client
                    .post(&endpoint)
                    .header("Content-Type", "application/json")
                    .json(&full_config)
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        info!(
                            routes = caddy_route_count,
                            bridge_routes = caddy_bridge_route_count,
                            "Applied declarative routes to Caddy"
                        );
                        caddy_applied = caddy_host_route_count;
                    }
                    Ok(resp) => {
                        let status = resp.status();
                        let text = resp.text().await.unwrap_or_default();
                        warn!(%status, %text, "Caddy Admin API returned error");
                        errors.push(format!("Caddy returned HTTP {status}: {text}"));
                    }
                    Err(err) => {
                        warn!(error = %err, "Failed to reach Caddy Admin API");
                        errors.push(format!("Caddy unreachable at {endpoint}: {err}"));
                    }
                }
            }
            Err(err) => {
                errors.push(format!("HTTP client error: {err}"));
            }
        }
    }

    let _mdns_hosts = crate::mdns::reconcile_mdns_hosts(routes).await;

    let lan_applied = match crate::lan_proxy::reconcile_local_port_routes(routes).await {
        Ok(count) => count,
        Err(err) => {
            errors.push(err);
            0
        }
    };

    let ts_bridges = match crate::lan_proxy::reconcile_tailscale_bridges(routes).await {
        Ok(bridges) => bridges,
        Err(err) => {
            errors.push(err);
            HashMap::new()
        }
    };

    let ts_routes: Vec<CaddyRouteSpec> = routes
        .iter()
        .cloned()
        .map(|mut route| {
            if route.exposure_mode == RouteExposureMode::Tailscale {
                if let Some(&bridge_port) = ts_bridges.get(&route.route_id) {
                    route.upstream = format!("127.0.0.1:{bridge_port}");
                }
            }
            route
        })
        .collect();

    let ts_outcome = crate::tailscale::reconcile_tailscale_routes(&ts_routes).await;
    let ts_applied = ts_outcome.applied;
    errors.extend(ts_outcome.errors);
    let mut route_errors = ts_outcome.route_errors;
    route_errors.extend(service_errors.lock().unwrap().drain());

    ReconcileRoutesResult {
        request_id: None,
        success: errors.is_empty(),
        applied_routes: caddy_applied + lan_applied + ts_applied,
        error: if errors.is_empty() {
            None
        } else {
            Some(errors.join("; "))
        },
        route_errors,
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn sample_route(
        host: &str,
        path_prefix: &str,
        upstream: &str,
        auto_https: bool,
        exposure_mode: RouteExposureMode,
        listen_port: Option<u16>,
        tailscale_funnel: bool,
    ) -> CaddyRouteSpec {
        CaddyRouteSpec {
            route_id: Uuid::new_v4(),
            host: host.into(),
            path_prefix: path_prefix.into(),
            compose_target: None,
            container_target: None,
            service_bucket: None,
            upstream: upstream.into(),
            auto_https,
            exposure_mode,
            listen_port,
            tailscale_funnel,
            tailscale_protocol: upberth_protocol::TailscaleProtocol::Https,
        }
    }

    #[test]
    fn public_service_domain_matches_only_reads_in_one_bucket() {
        let mut route = sample_route(
            "storage.example.com",
            "/",
            "172.30.0.2:8333",
            true,
            RouteExposureMode::Domain,
            None,
            false,
        );
        route.service_bucket = Some(upberth_protocol::ServiceBucketTarget {
            container_name: "storage".into(),
            bucket: "public.files".into(),
        });
        let config = build_host_route_json(&route);
        assert_eq!(config["match"][0]["host"], json!(["storage.example.com"]));
        let routes = &config["handle"][0]["routes"];
        let reads = &routes[0]["match"][0];
        assert_eq!(reads["method"], json!(["GET", "HEAD"]));
        assert_eq!(reads["path_regexp"]["pattern"], r"^/public\.files/[^/].*$");
        assert_eq!(reads["expression"], r#"{http.request.uri.query} == """#);
        assert_eq!(routes[1]["handle"][0]["status_code"], 404);
    }

    #[test]
    fn generates_caddy_config_with_auto_https_and_path_matchers() {
        let routes = vec![
            sample_route(
                "app.example.com",
                "/",
                "127.0.0.1:41000",
                true,
                RouteExposureMode::Domain,
                None,
                false,
            ),
            sample_route(
                "api.example.com",
                "/v1",
                "127.0.0.1:41001",
                true,
                RouteExposureMode::Domain,
                None,
                false,
            ),
        ];

        let servers = build_caddy_servers_config(&routes);
        let https_srv = &servers["upberth"];
        assert_eq!(https_srv["listen"], json!([":443"]));
        assert_eq!(https_srv["automatic_https"]["disable_redirects"], json!(true));
        assert_eq!(https_srv["routes"].as_array().unwrap().len(), 2);
        assert_eq!(
            https_srv["routes"][0]["handle"][0]["upstreams"][0]["dial"],
            "127.0.0.1:41000"
        );
        assert_eq!(https_srv["routes"][1]["match"][0]["path"][0], "/v1*");

        let http_srv = &servers["upberth_http"];
        assert_eq!(http_srv["listen"], json!([":80"]));
        assert_eq!(http_srv["automatic_https"]["disable"], json!(true));
        assert_eq!(
            http_srv["routes"][0]["match"][0]["host"],
            json!(["app.example.com", "api.example.com"])
        );
        assert_eq!(http_srv["routes"][0]["handle"][0]["status_code"], json!(308));
    }

    #[test]
    fn disables_auto_https_when_no_route_requests_it() {
        let routes = vec![sample_route(
            "local.test",
            "/",
            "127.0.0.1:3000",
            false,
            RouteExposureMode::Domain,
            None,
            false,
        )];

        let servers = build_caddy_servers_config(&routes);
        assert!(servers.get("upberth").is_none());
        let http_srv = &servers["upberth_http"];
        assert_eq!(http_srv["listen"], json!([":80"]));
        assert_eq!(http_srv["automatic_https"]["disable"], json!(true));
        assert_eq!(http_srv["routes"][0]["match"][0]["host"], json!(["local.test"]));
    }

    #[test]
    fn local_domain_is_http_only_and_never_redirected() {
        let only_local = vec![sample_route(
            "home.lan",
            "/",
            "127.0.0.1:3000",
            true,
            RouteExposureMode::LocalDomain,
            None,
            false,
        )];
        let servers = build_caddy_servers_config(&only_local);
        assert!(servers.get("upberth").is_none());
        let http_srv = &servers["upberth_http"];
        assert_eq!(http_srv["listen"], json!([":80"]));
        assert_eq!(http_srv["automatic_https"]["disable"], json!(true));
        assert_eq!(http_srv["routes"][0]["match"][0]["host"], json!(["home.lan"]));

        let mixed = vec![
            sample_route(
                "app.example.com",
                "/",
                "127.0.0.1:41000",
                true,
                RouteExposureMode::Domain,
                None,
                false,
            ),
            sample_route(
                "home.lan",
                "/",
                "127.0.0.1:3000",
                true,
                RouteExposureMode::LocalDomain,
                None,
                false,
            ),
        ];
        let mixed_servers = build_caddy_servers_config(&mixed);
        assert_eq!(mixed_servers["upberth"]["listen"], json!([":443"]));
        assert_eq!(
            mixed_servers["upberth"]["routes"].as_array().unwrap().len(),
            1
        );
        let mixed_http = mixed_servers["upberth_http"]["routes"].as_array().unwrap();
        assert_eq!(mixed_http.len(), 2);
        assert_eq!(mixed_http[0]["match"][0]["host"], json!(["home.lan"]));
        assert_eq!(mixed_http[1]["@id"], "upberth-https-redirect");
        assert_eq!(mixed_http[1]["match"][0]["host"], json!(["app.example.com"]));
    }

    #[test]
    fn local_port_routes_are_excluded_from_caddy_servers() {
        let routes = vec![sample_route(
            "local:9000",
            "/",
            "127.0.0.1:8080",
            false,
            RouteExposureMode::LocalPort,
            Some(9000),
            false,
        )];

        let servers = build_caddy_servers_config(&routes);
        assert_eq!(servers.as_object().unwrap().len(), 1);
        assert!(servers.get("upberth-port-9000").is_none());
        assert_eq!(
            servers["upberth_http"]["routes"].as_array().unwrap().len(),
            0
        );
    }

    #[test]
    fn tailscale_routes_are_excluded_from_caddy_servers() {
        let routes = vec![sample_route(
            "homelab.tail12345.ts.net",
            "/",
            "127.0.0.1:3000",
            true,
            RouteExposureMode::Tailscale,
            Some(443),
            true,
        )];

        let servers = build_caddy_servers_config(&routes);
        assert_eq!(servers.as_object().unwrap().len(), 1);
        assert_eq!(
            servers["upberth_http"]["routes"].as_array().unwrap().len(),
            0
        );
    }

    #[test]
    fn compose_local_port_and_tailscale_routes_add_caddy_header_bridges_first() {
        let compose_target = upberth_protocol::ComposeRouteTarget {
            application_id: Uuid::new_v4(),
            project: upberth_protocol::ComposeProject {
                name: "tiwder-app".into(),
                legacy_deployments: None,
            },
            service: "front".into(),
            port: 3000,
        };

        let mut domain = sample_route(
            "app.example.com",
            "/",
            "172.18.0.5:8080",
            true,
            RouteExposureMode::Domain,
            None,
            false,
        );
        domain.compose_target = Some(compose_target.clone());

        let mut local_port = sample_route(
            "local:9000",
            "/",
            "172.18.0.2:3000",
            false,
            RouteExposureMode::LocalPort,
            Some(9000),
            false,
        );
        local_port.compose_target = Some(compose_target.clone());
        let lp_id = local_port.route_id;

        let mut ts = sample_route(
            "homelab.tail123.ts.net",
            "/",
            "172.18.0.2:3000",
            true,
            RouteExposureMode::Tailscale,
            Some(443),
            false,
        );
        ts.compose_target = Some(compose_target);
        let ts_id = ts.route_id;

        // Bridge-only config stays HTTP-only on :80 with automatic_https disabled
        let bridge_only = build_caddy_servers_config(&[local_port.clone(), ts.clone()]);
        assert!(bridge_only.get("upberth").is_none());
        let http_srv = &bridge_only["upberth_http"];
        assert_eq!(http_srv["listen"], json!([":80"]));
        assert_eq!(http_srv["automatic_https"]["disable"], json!(true));
        let br = http_srv["routes"].as_array().unwrap();
        assert_eq!(br.len(), 2);
        assert_eq!(br[0]["@id"], format!("upberth-bridge-{lp_id}"));
        assert_eq!(
            br[0]["match"][0]["header"][INTERNAL_ROUTE_HEADER],
            json!([lp_id.to_string()])
        );
        assert_eq!(
            br[0]["handle"][0]["headers"]["request"]["delete"],
            json!([INTERNAL_ROUTE_HEADER])
        );
        assert_eq!(br[0]["handle"][0]["upstreams"][0]["dial"], "172.18.0.2:3000");

        // Mixed config puts bridge routes on upberth_http (:80) BEFORE the explicit HTTPS redirect,
        // so Tailscale/LAN bridge requests with arbitrary Host headers never hit a 308 redirect!
        let mixed = build_caddy_servers_config(&[domain, local_port, ts]);
        assert_eq!(mixed["upberth"]["listen"], json!([":443"]));
        assert_eq!(
            mixed["upberth"]["routes"][0]["match"][0]["host"],
            json!(["app.example.com"])
        );
        let mixed_http = mixed["upberth_http"]["routes"].as_array().unwrap();
        assert_eq!(mixed_http.len(), 3);
        assert_eq!(mixed_http[0]["@id"], format!("upberth-bridge-{lp_id}"));
        assert_eq!(mixed_http[1]["@id"], format!("upberth-bridge-{ts_id}"));
        assert_eq!(mixed_http[2]["@id"], "upberth-https-redirect");
    }

    #[test]
    fn matches_exact_and_single_level_wildcard_cert_patterns() {
        assert!(host_matches_cert_pattern("upberth.nxdus.com", "*.nxdus.com"));
        assert!(host_matches_cert_pattern("nxdus.com", "nxdus.com"));
        assert!(!host_matches_cert_pattern("nxdus.com", "*.nxdus.com"));
        assert!(!host_matches_cert_pattern("a.b.nxdus.com", "*.nxdus.com"));
        assert!(!host_matches_cert_pattern("other.com", "*.nxdus.com"));
    }

    #[test]
    fn attaches_origin_ca_cert_and_skips_acme_only_for_matched_hosts() {
        let routes = vec![
            sample_route(
                "upberth.nxdus.com",
                "/",
                "host.docker.internal:3000",
                true,
                RouteExposureMode::Domain,
                None,
                false,
            ),
            sample_route(
                "other.example.org",
                "/",
                "host.docker.internal:4000",
                true,
                RouteExposureMode::Domain,
                None,
                false,
            ),
        ];
        let certs = vec![CustomTlsCert {
            id: "ws-abc123".into(),
            domains: vec!["nxdus.com".into(), "*.nxdus.com".into()],
            cert_pem: "CERT".into(),
            key_pem: "KEY".into(),
        }];

        let cfg = build_caddy_config_with_tls(&routes, &certs);
        assert_eq!(
            cfg["apps"]["tls"]["certificates"]["load_files"][0]["certificate"],
            "/data/origin-certs/ws-abc123.crt"
        );
        assert_eq!(
            cfg["apps"]["tls"]["certificates"]["load_files"][0]["key"],
            "/data/origin-certs/ws-abc123.key"
        );
        let https = &cfg["apps"]["http"]["servers"]["upberth"];
        assert_eq!(
            https["automatic_https"]["skip_certificates"],
            json!(["upberth.nxdus.com"])
        );
        assert_eq!(https["automatic_https"]["disable_redirects"], json!(true));
        let policies = https["tls_connection_policies"].as_array().unwrap();
        assert_eq!(policies.len(), 2);
        assert_eq!(policies[0]["match"]["sni"], json!(["upberth.nxdus.com"]));
        assert_eq!(
            policies[0]["certificate_selection"]["any_tag"],
            json!(["upberth-origin-ws-abc123"])
        );
        assert_eq!(policies[1], json!({}));

        // Empty cert list keeps apps.tls omitted
        let plain = build_caddy_config_with_tls(&routes, &[]);
        assert!(plain["apps"].get("tls").is_none());
        assert!(plain["apps"]["http"]["servers"]["upberth"]["automatic_https"]
            .get("skip_certificates")
            .is_none());
    }
}
