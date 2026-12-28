use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use upberth_protocol::{
    AppTailscaleSidecarAction, AppTailscaleSidecarCommand, AppTailscaleSidecarConfig,
    AppTailscaleSidecarStatus, BuildStrategy, ServerMessage, TailscaleProtocol,
};
use uuid::Uuid;

use crate::{auth::AuthUser, state::AppState};

type ApiErr = (StatusCode, Json<Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(json!({ "error": msg.into() })))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSidecarRecord {
    pub application_id: Uuid,
    pub workspace_id: Uuid,
    pub hostname: String,
    pub target_port: u16,
    pub listen_port: u16,
    pub compose_service: Option<String>,
    pub funnel: bool,
    pub protocol: TailscaleProtocol,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct TailscaleSidecarStore {
    pg: Option<PgPool>,
    mem: Arc<RwLock<HashMap<Uuid, AppSidecarRecord>>>,
}

impl TailscaleSidecarStore {
    pub fn from_pool(pg: Option<PgPool>) -> Self {
        Self {
            pg,
            mem: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn get(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Option<AppSidecarRecord>, String> {
        if let Some(pool) = &self.pg {
            let row = sqlx::query(
                "SELECT application_id, workspace_id, hostname, target_port, listen_port, compose_service, funnel, protocol, updated_at
                 FROM app_tailscale_sidecars
                 WHERE workspace_id = $1 AND application_id = $2",
            )
            .bind(workspace_id)
            .bind(application_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| e.to_string())?;
            return Ok(row.map(|r| {
                let proto: String = r.get("protocol");
                AppSidecarRecord {
                    application_id: r.get("application_id"),
                    workspace_id: r.get("workspace_id"),
                    hostname: r.get("hostname"),
                    target_port: r.get::<i32, _>("target_port").clamp(1, 65535) as u16,
                    listen_port: r.get::<i32, _>("listen_port").clamp(1, 65535) as u16,
                    compose_service: r.get("compose_service"),
                    funnel: r.get("funnel"),
                    protocol: TailscaleProtocol::parse(&proto).unwrap_or_default(),
                    updated_at: r.get("updated_at"),
                }
            }));
        }
        let guard = self.mem.read().await;
        Ok(guard
            .get(&application_id)
            .filter(|r| r.workspace_id == workspace_id)
            .cloned())
    }

    pub async fn list_for_workspace(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<AppSidecarRecord>, String> {
        if let Some(pool) = &self.pg {
            let rows = sqlx::query(
                "SELECT application_id, workspace_id, hostname, target_port, listen_port, compose_service, funnel, protocol, updated_at
                 FROM app_tailscale_sidecars
                 WHERE workspace_id = $1",
            )
            .bind(workspace_id)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
            return Ok(rows
                .into_iter()
                .map(|r| {
                    let proto: String = r.get("protocol");
                    AppSidecarRecord {
                        application_id: r.get("application_id"),
                        workspace_id: r.get("workspace_id"),
                        hostname: r.get("hostname"),
                        target_port: r.get::<i32, _>("target_port").clamp(1, 65535) as u16,
                        listen_port: r.get::<i32, _>("listen_port").clamp(1, 65535) as u16,
                        compose_service: r.get("compose_service"),
                        funnel: r.get("funnel"),
                        protocol: TailscaleProtocol::parse(&proto).unwrap_or_default(),
                        updated_at: r.get("updated_at"),
                    }
                })
                .collect());
        }
        let guard = self.mem.read().await;
        Ok(guard
            .values()
            .filter(|r| r.workspace_id == workspace_id)
            .cloned()
            .collect())
    }

    pub async fn upsert(&self, rec: AppSidecarRecord) -> Result<AppSidecarRecord, String> {
        if let Some(pool) = &self.pg {
            let row = sqlx::query(
                "INSERT INTO app_tailscale_sidecars
                    (application_id, workspace_id, hostname, target_port, listen_port, compose_service, funnel, protocol, updated_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NOW())
                 ON CONFLICT (application_id) DO UPDATE SET
                    hostname = EXCLUDED.hostname,
                    target_port = EXCLUDED.target_port,
                    listen_port = EXCLUDED.listen_port,
                    compose_service = EXCLUDED.compose_service,
                    funnel = EXCLUDED.funnel,
                    protocol = EXCLUDED.protocol,
                    updated_at = NOW()
                 RETURNING updated_at",
            )
            .bind(rec.application_id)
            .bind(rec.workspace_id)
            .bind(&rec.hostname)
            .bind(i32::from(rec.target_port))
            .bind(i32::from(rec.listen_port))
            .bind(&rec.compose_service)
            .bind(rec.funnel)
            .bind(rec.protocol.as_str())
            .fetch_one(pool)
            .await
            .map_err(|e| e.to_string())?;
            let mut out = rec;
            out.updated_at = row.get("updated_at");
            return Ok(out);
        }
        let mut guard = self.mem.write().await;
        let mut out = rec;
        out.updated_at = Utc::now();
        guard.insert(out.application_id, out.clone());
        Ok(out)
    }

    pub async fn delete(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<bool, String> {
        if let Some(pool) = &self.pg {
            let res = sqlx::query(
                "DELETE FROM app_tailscale_sidecars WHERE workspace_id = $1 AND application_id = $2",
            )
            .bind(workspace_id)
            .bind(application_id)
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
            return Ok(res.rows_affected() > 0);
        }
        let mut guard = self.mem.write().await;
        let matches = guard
            .get(&application_id)
            .map(|r| r.workspace_id == workspace_id)
            .unwrap_or(false);
        if matches {
            guard.remove(&application_id);
            return Ok(true);
        }
        Ok(false)
    }
}

pub fn validate_hostname(raw: &str) -> Result<String, String> {
    let host = raw.trim().to_ascii_lowercase();
    if host.is_empty() || host.len() > 63 {
        return Err("Hostname must be between 1 and 63 characters".into());
    }
    if host.starts_with('-') || host.ends_with('-') {
        return Err("Hostname cannot start or end with a hyphen".into());
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("Hostname may only contain lowercase letters, digits, and hyphens".into());
    }
    Ok(host)
}

#[derive(Debug, Serialize)]
pub struct AppSidecarView {
    pub config: Option<AppSidecarRecord>,
    pub status: Option<AppTailscaleSidecarStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpsertSidecarRequest {
    pub hostname: String,
    pub target_port: Option<u16>,
    pub listen_port: Option<u16>,
    pub compose_service: Option<String>,
    #[serde(default)]
    pub funnel: bool,
    #[serde(default)]
    pub protocol: TailscaleProtocol,
    /// Optional Tailscale auth key passed directly to the sidecar container (never stored or logged).
    pub auth_key: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub struct RemoveSidecarQuery {
    #[serde(default)]
    pub purge_state: bool,
}

async fn send_sidecar_command(
    state: &AppState,
    node_id: Uuid,
    action: AppTailscaleSidecarAction,
    timeout_secs: u64,
) -> Result<upberth_protocol::AppTailscaleSidecarResponse, String> {
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_sidecar(request_id).await;
    state
        .send_to_node(
            node_id,
            ServerMessage::AppTailscaleSidecar(AppTailscaleSidecarCommand {
                request_id,
                action,
            }),
        )
        .await?;
    match tokio::time::timeout(Duration::from_secs(timeout_secs), rx).await {
        Ok(Ok(resp)) => Ok(resp),
        Ok(Err(_)) => Err("Agent channel closed".into()),
        Err(_) => Err("Timed out waiting for Tailscale sidecar response".into()),
    }
}

pub async fn get_sidecar(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<AppSidecarView>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let config = state
        .sidecars
        .get(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (status, error) = if let (Some(_), Some(node_id)) = (&config, app.node_id) {
        match send_sidecar_command(
            &state,
            node_id,
            AppTailscaleSidecarAction::Status {
                application_id: app_id,
            },
            10,
        )
        .await
        {
            Ok(resp) => (resp.status, resp.error),
            Err(err) => (None, Some(err)),
        }
    } else {
        (None, None)
    };

    Ok(Json(AppSidecarView {
        config,
        status,
        error,
    }))
}

pub async fn upsert_sidecar(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpsertSidecarRequest>,
) -> Result<Json<AppSidecarView>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let hostname =
        validate_hostname(&body.hostname).map_err(|e| err_json(StatusCode::BAD_REQUEST, e))?;
    let listen_port = body.listen_port.unwrap_or(443);
    if listen_port == 0 {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "listen_port must be between 1 and 65535",
        ));
    }
    if body.funnel && !matches!(listen_port, 443 | 8443 | 10000) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Tailscale Funnel only supports ports 443, 8443, or 10000",
        ));
    }
    let target_port = body.target_port.unwrap_or(app.container_port).max(1);

    let compose_service = body
        .compose_service
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let compose_target = if app.build_strategy == BuildStrategy::Compose {
        let Some(ref svc) = compose_service else {
            return Err(err_json(
                StatusCode::BAD_REQUEST,
                "Select a Compose service for this sidecar",
            ));
        };
        if let Some(node_id) = app.node_id {
            crate::compose::active_project(&state, &app)
                .await
                .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
                .filter(|(n, _)| *n == node_id)
                .map(|(_, project)| upberth_protocol::ComposeRouteTarget {
                    application_id: app.id,
                    project,
                    service: svc.clone(),
                    port: target_port,
                })
        } else {
            None
        }
    } else {
        None
    };

    let record = state
        .sidecars
        .upsert(AppSidecarRecord {
            application_id: app_id,
            workspace_id: sess.workspace.id,
            hostname: hostname.clone(),
            target_port,
            listen_port,
            compose_service,
            funnel: body.funnel,
            protocol: body.protocol,
            updated_at: Utc::now(),
        })
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (status, error) = if let Some(node_id) = app.node_id {
        let cfg = AppTailscaleSidecarConfig {
            application_id: app_id,
            hostname: hostname.clone(),
            upstream: format!("host.docker.internal:{target_port}"),
            listen_port,
            funnel: body.funnel,
            protocol: body.protocol,
            compose_target,
        };
        match send_sidecar_command(
            &state,
            node_id,
            AppTailscaleSidecarAction::Upsert {
                config: Box::new(cfg),
                auth_key: body.auth_key,
            },
            60,
        )
        .await
        {
            Ok(resp) => (resp.status, resp.error),
            Err(err) => (None, Some(err)),
        }
    } else {
        (None, Some("Assign a node to start the sidecar container".into()))
    };

    // Never log auth_key.
    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "app.tailscale_sidecar.upsert",
            "application",
            app_id.to_string(),
            json!({
                "hostname": hostname,
                "listen_port": listen_port,
                "funnel": body.funnel,
                "protocol": body.protocol.as_str(),
            }),
        )
        .await;

    Ok(Json(AppSidecarView {
        config: Some(record),
        status,
        error,
    }))
}

pub async fn delete_sidecar(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    Query(query): Query<RemoveSidecarQuery>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Application not found"))?;

    let _ = state
        .sidecars
        .delete(sess.workspace.id, app_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Some(node_id) = app.node_id {
        let _ = send_sidecar_command(
            &state,
            node_id,
            AppTailscaleSidecarAction::Remove {
                application_id: app_id,
                purge_state: query.purge_state,
            },
            20,
        )
        .await;
    }

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "app.tailscale_sidecar.delete",
            "application",
            app_id.to_string(),
            json!({ "purge_state": query.purge_state }),
        )
        .await;

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use axum::{
        body::Body,
        http::{header, Method, Request, StatusCode},
    };
    use tower::ServiceExt;

    use super::*;
    use crate::{build_router, config::ServerConfig, repo::Repository};

    #[test]
    fn validates_hostname_labels() {
        assert_eq!(validate_hostname("Grafana-Prod").unwrap(), "grafana-prod");
        assert!(validate_hostname("").is_err());
        assert!(validate_hostname("-lead").is_err());
        assert!(validate_hostname("trail-").is_err());
        assert!(validate_hostname("has.dot").is_err());
        assert!(validate_hostname(&"a".repeat(64)).is_err());
    }

    #[tokio::test]
    async fn sidecar_api_crud_validation_and_app_delete_cleanup() {
        let state = AppState::new(
            ServerConfig {
                bind_addr: "127.0.0.1:0".parse().unwrap(),
                public_url: "http://127.0.0.1:8080".into(),
                database_url: None,
                master_key: "test-master-key-for-unit-tests-only".into(),
                agent_token: "test-token".into(),
                heartbeat_interval_secs: 5,
                secure_cookies: false,
                ..ServerConfig::test_default()
            },
            Repository::in_memory(),
        );
        let app = build_router(state.clone());

        let setup = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"admin@upberth.dev","display_name":"Admin","password":"password123","workspace_name":"Core"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let cookie = setup
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        let node_id = Uuid::new_v4();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        state
            .register_node(
                upberth_protocol::AgentHello {
                    protocol_version: upberth_protocol::PROTOCOL_VERSION,
                    node_id,
                    node_name: "ts-node".into(),
                    hostname: "ts-node".into(),
                    agent_version: "0.1.0".into(),
                    os: "linux".into(),
                    arch: "x86_64".into(),
                    runtime_mode: None,
                    capabilities: upberth_protocol::NodeCapabilities {
                        docker: true,
                        compose: true,
                        caddy: true,
                        tailscale: true,
                        service_domains: false,
                    },
                },
                tx,
            )
            .await;

        let proj_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/projects")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"Lab","slug":"lab"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let proj: Value = serde_json::from_slice(
            &axum::body::to_bytes(proj_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let project_id = proj["id"].as_str().unwrap();

        let app_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/applications")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"project_id":"{project_id}","node_id":"{node_id}","name":"Grafana","build_strategy":"prebuilt_image","image":"grafana/grafana:latest","container_port":3000}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(app_res.status(), StatusCode::CREATED);
        let app_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(app_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let app_id = app_body["id"].as_str().unwrap().to_string();
        let app_uuid: Uuid = app_id.parse().unwrap();

        // 1. Invalid hostname -> 400
        let bad_host = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/applications/{app_id}/tailscale-sidecar"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"hostname":"bad.name","listen_port":443}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_host.status(), StatusCode::BAD_REQUEST);

        // 2. Invalid Funnel port -> 400
        let bad_port = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/applications/{app_id}/tailscale-sidecar"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"hostname":"grafana","listen_port":3000,"funnel":true}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_port.status(), StatusCode::BAD_REQUEST);

        // 3. Valid PUT with auth_key: secret must never appear in response or audit log.
        let st_agent = state.clone();
        let agent_task = tokio::spawn(async move {
            match rx.recv().await {
                Some(ServerMessage::AppTailscaleSidecar(cmd)) => {
                    assert!(matches!(cmd.action, AppTailscaleSidecarAction::Upsert { .. }));
                    st_agent
                        .resolve_pending_sidecar(upberth_protocol::AppTailscaleSidecarResponse {
                            request_id: cmd.request_id,
                            success: true,
                            status: Some(AppTailscaleSidecarStatus {
                                application_id: app_uuid,
                                container_name: "upberth-ts-test".into(),
                                running: true,
                                connected: true,
                                backend_state: Some("Running".into()),
                                dns_name: Some("grafana.tail123.ts.net".into()),
                                serving: true,
                                ..Default::default()
                            }),
                            output: "ok".into(),
                            error: None,
                        })
                        .await;
                }
                other => panic!("unexpected agent message: {other:?}"),
            }
            // Expect cleanup Remove command on DELETE /applications/{id}
            match rx.recv().await {
                Some(ServerMessage::AppTailscaleSidecar(cmd)) => {
                    assert!(matches!(
                        cmd.action,
                        AppTailscaleSidecarAction::Remove {
                            application_id,
                            purge_state: true
                        } if application_id == app_uuid
                    ));
                }
                other => panic!("expected cleanup Remove on app delete, got: {other:?}"),
            }
        });

        let secret_key = "tskey-auth-super-secret-do-not-leak";
        let put_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!("/api/v1/applications/{app_id}/tailscale-sidecar"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"hostname":"grafana","target_port":3000,"listen_port":443,"funnel":false,"protocol":"https","auth_key":"{secret_key}"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(put_res.status(), StatusCode::OK);
        let put_raw = String::from_utf8(
            axum::body::to_bytes(put_res.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(!put_raw.contains(secret_key), "auth_key leaked in PUT response!");
        let put_json: Value = serde_json::from_str(&put_raw).unwrap();
        assert_eq!(put_json["config"]["hostname"], "grafana");
        assert_eq!(put_json["status"]["serving"], true);

        // 4. Node tailscale invalid action -> 400
        let bad_ts = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/nodes/{node_id}/tailscale/invalid"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_ts.status(), StatusCode::BAD_REQUEST);

        // 5. Deleting app cleans up sidecar container & volume
        let del_app = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!("/api/v1/applications/{app_id}"))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_app.status(), StatusCode::NO_CONTENT);
        agent_task.await.unwrap();
    }
}
