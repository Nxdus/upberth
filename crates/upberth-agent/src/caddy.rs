use serde_json::{json, Value};
use tracing::{info, warn};
use upberth_protocol::{CaddyRouteSpec, ReconcileRoutesResult};

/// Builds a declarative Caddy HTTP server config (`apps.http.servers.upberth`)
/// with automatic HTTPS enabled whenever any route requests `auto_https`.
pub fn build_caddy_server_config(routes: &[CaddyRouteSpec]) -> Value {
    let any_https = routes.iter().any(|r| r.auto_https);
    let listen = if any_https {
        json!([":80", ":443"])
    } else {
        json!([":80"])
    };

    let caddy_routes: Vec<Value> = routes
        .iter()
        .map(|route| {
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
                "handle": [
                    {
                        "handler": "reverse_proxy",
                        "upstreams": [
                            { "dial": route.upstream }
                        ]
                    }
                ],
                "terminal": true
            })
        })
        .collect();

    let mut server = json!({
        "listen": listen,
        "routes": caddy_routes
    });

    if !any_https {
        server["automatic_https"] = json!({ "disable": true });
    }

    server
}

pub async fn reconcile_routes(
    admin_url: &str,
    routes: &[CaddyRouteSpec],
) -> ReconcileRoutesResult {
    let base = admin_url.trim_end_matches('/');
    let server_cfg = build_caddy_server_config(routes);
    let full_config = json!({
        "apps": {
            "http": {
                "servers": {
                    "upberth": server_cfg
                }
            }
        }
    });

    let client = reqwest::Client::new();
    let endpoint = format!("{base}/load");

    match client
        .post(&endpoint)
        .header("Content-Type", "application/json")
        .json(&full_config)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            info!(routes = routes.len(), "Applied declarative routes to Caddy");
            ReconcileRoutesResult {
                success: true,
                applied_routes: routes.len(),
                error: None,
            }
        }
        Ok(resp) => {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            warn!(%status, %text, "Caddy Admin API returned error");
            ReconcileRoutesResult {
                success: false,
                applied_routes: 0,
                error: Some(format!("Caddy returned HTTP {status}: {text}")),
            }
        }
        Err(err) => {
            warn!(error = %err, "Failed to reach Caddy Admin API");
            ReconcileRoutesResult {
                success: false,
                applied_routes: 0,
                error: Some(format!("Caddy unreachable at {endpoint}: {err}")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    #[test]
    fn generates_caddy_config_with_auto_https_and_path_matchers() {
        let routes = vec![
            CaddyRouteSpec {
                route_id: Uuid::new_v4(),
                host: "app.example.com".into(),
                path_prefix: "/".into(),
                upstream: "127.0.0.1:41000".into(),
                auto_https: true,
            },
            CaddyRouteSpec {
                route_id: Uuid::new_v4(),
                host: "api.example.com".into(),
                path_prefix: "/v1".into(),
                upstream: "127.0.0.1:41001".into(),
                auto_https: true,
            },
        ];

        let cfg = build_caddy_server_config(&routes);
        assert_eq!(cfg["listen"], json!([":80", ":443"]));
        assert!(cfg.get("automatic_https").is_none());
        assert_eq!(cfg["routes"].as_array().unwrap().len(), 2);
        assert_eq!(
            cfg["routes"][0]["handle"][0]["upstreams"][0]["dial"],
            "127.0.0.1:41000"
        );
        assert_eq!(cfg["routes"][1]["match"][0]["path"][0], "/v1*");
    }

    #[test]
    fn disables_auto_https_when_no_route_requests_it() {
        let routes = vec![CaddyRouteSpec {
            route_id: Uuid::new_v4(),
            host: "local.test".into(),
            path_prefix: "/".into(),
            upstream: "127.0.0.1:3000".into(),
            auto_https: false,
        }];

        let cfg = build_caddy_server_config(&routes);
        assert_eq!(cfg["listen"], json!([":80"]));
        assert_eq!(cfg["automatic_https"]["disable"], json!(true));
    }
}
