use std::time::Duration;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use upberth_protocol::{BuildStrategy, ComposeProject, ComposeService, ServerMessage};
use uuid::Uuid;

use crate::{auth::AuthUser, github, models::ApplicationRecord, state::AppState};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn error(code: StatusCode, message: impl Into<String>) -> ApiErr {
    (code, Json(serde_json::json!({ "error": message.into() })))
}

pub fn default_project_name(app: &ApplicationRecord, preview_pr_number: Option<i32>) -> String {
    let base: String = app
        .slug
        .chars()
        .map(|c| {
            let lower = c.to_ascii_lowercase();
            if lower.is_ascii_alphanumeric() || lower == '-' || lower == '_' {
                lower
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches(|c| c == '-' || c == '_')
        .to_string();
    let short_id = &app.id.simple().to_string()[..8];
    let prefix = if base.is_empty() {
        format!("app-{short_id}")
    } else {
        format!("{base}-{short_id}")
    };
    match preview_pr_number {
        Some(pr) => format!("{prefix}-pr{pr}"),
        None => prefix,
    }
}

pub async fn active_project(
    state: &AppState,
    app: &ApplicationRecord,
) -> Result<Option<(Uuid, ComposeProject)>, String> {
    let Some(id) = app.active_deployment_id else {
        return Ok(None);
    };
    let Some(dep) = state.repo.get_deployment(app.workspace_id, id).await? else {
        return Ok(None);
    };
    let Some(node) = dep.node_id.or(app.node_id) else {
        return Ok(None);
    };
    let Some(name) = dep
        .image_tag
        .as_deref()
        .and_then(|tag| tag.strip_prefix("compose:"))
    else {
        return Ok(None);
    };
    let legacy_deployments = if name == default_project_name(app, None)
        || name == format!("upberth-{}", app.id.simple())
    {
        None
    } else {
        let mut ids = vec![id];
        ids.extend(
            state
                .repo
                .list_deployments(app.workspace_id, app.id)
                .await?
                .into_iter()
                .filter(|dep| dep.preview_pr_number.is_none())
                .map(|dep| dep.id),
        );
        Some(ids)
    };
    Ok(Some((
        node,
        ComposeProject {
            name: name.into(),
            legacy_deployments,
        },
    )))
}

pub async fn running_services(
    state: &AppState,
    node: Uuid,
    project: ComposeProject,
) -> Result<Vec<ComposeService>, ApiErr> {
    detect_project_services(state, node, project, false).await
}

pub async fn project_services(
    state: &AppState,
    node: Uuid,
    project: ComposeProject,
    include_stopped: bool,
) -> Result<Vec<ComposeService>, ApiErr> {
    detect_project_services(state, node, project, include_stopped).await
}

async fn detect_project_services(
    state: &AppState,
    node: Uuid,
    project: ComposeProject,
    include_stopped: bool,
) -> Result<Vec<ComposeService>, ApiErr> {
    let request_id = Uuid::new_v4();
    let rx = state.register_pending_action(request_id).await;
    if let Err(err) = state
        .send_to_node(
            node,
            ServerMessage::DetectComposeServices {
                request_id,
                project,
                include_stopped,
            },
        )
        .await
    {
        state.pending_actions.write().await.remove(&request_id);
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, err));
    }
    let response = tokio::time::timeout(Duration::from_secs(12), rx).await;
    state.pending_actions.write().await.remove(&request_id);
    let result = response.ok().and_then(Result::ok).ok_or_else(|| {
        error(
            StatusCode::GATEWAY_TIMEOUT,
            "The node did not respond to service detection",
        )
    })?;
    if !result.success {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            result.error.unwrap_or_default(),
        ));
    }
    serde_json::from_str(&result.output).map_err(|_| {
        error(
            StatusCode::BAD_GATEWAY,
            "Invalid service detection response",
        )
    })
}

#[derive(Default, serde::Deserialize)]
pub struct ComposeServiceOptions {
    #[serde(default)]
    include_stopped: bool,
}

pub async fn detect_services(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
    Query(options): Query<ComposeServiceOptions>,
) -> Result<Json<Vec<ComposeService>>, ApiErr> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|err| error(StatusCode::INTERNAL_SERVER_ERROR, err))?
        .filter(|app| app.build_strategy == BuildStrategy::Compose)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Compose application not found"))?;
    if let Some((node, project)) = active_project(&state, &app)
        .await
        .map_err(|err| error(StatusCode::INTERNAL_SERVER_ERROR, err))?
    {
        return detect_project_services(&state, node, project, options.include_stopped)
            .await
            .map(Json);
    }
    let (_, Json(file)) =
        github::preview_build_file(AuthUser(sess), Path(app_id), State(state)).await?;
    source_services(&file.content)
        .map(Json)
        .map_err(|err| error(StatusCode::UNPROCESSABLE_ENTITY, err))
}

fn source_services(content: &str) -> Result<Vec<ComposeService>, String> {
    let mut doc: serde_yaml::Value = serde_yaml::from_str(content)
        .map_err(|_| "Could not parse the Compose YAML".to_string())?;
    doc.apply_merge()
        .map_err(|_| "Could not resolve Compose YAML merges".to_string())?;
    let services = doc["services"]
        .as_mapping()
        .ok_or_else(|| "No services are declared in the main Compose file".to_string())?;
    let mut result = Vec::new();
    for (name, service) in services {
        let Some(name) = name.as_str() else { continue };
        let mut ports: Vec<_> = service["ports"]
            .as_sequence()
            .into_iter()
            .flatten()
            .filter_map(source_port)
            .collect();
        ports.sort_unstable();
        ports.dedup();
        result.push(ComposeService {
            name: name.into(),
            container_id: None,
            ports,
        });
    }
    result.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(result)
}

fn source_port(value: &serde_yaml::Value) -> Option<u16> {
    if value.is_mapping() {
        if value["protocol"]
            .as_str()
            .is_some_and(|protocol| protocol != "tcp")
            || value["host_ip"]
                .as_str()
                .is_some_and(|host| host != "0.0.0.0")
        {
            return None;
        }
        return value["target"]
            .as_u64()
            .and_then(|port| u16::try_from(port).ok())
            .or_else(|| value["target"].as_str()?.parse().ok())
            .filter(|port| *port > 0);
    }
    if let Some(port) = value.as_u64() {
        return u16::try_from(port).ok().filter(|port| *port > 0);
    }
    let (port, protocol) = value
        .as_str()?
        .split_once('/')
        .unwrap_or((value.as_str()?, "tcp"));
    if protocol != "tcp" {
        return None;
    }
    let mut fields = port.rsplitn(3, ':');
    let target = fields.next()?;
    if fields.nth(1).is_some_and(|host| host != "0.0.0.0") {
        return None;
    }
    target.parse().ok().filter(|port| *port > 0)
}

#[cfg(test)]
mod tests {
    use super::source_services;

    #[test]
    fn detects_services_and_published_tcp_ports_from_source() {
        let services = source_services(
            r#"
x-defaults: &defaults
  ports: ["8080:80", "5353:53/udp"]
services:
  web:
    <<: *defaults
  api:
    ports:
      - target: 3000
        published: "8800"
      - "8443:443/tcp"
      - "3000"
      - "127.0.0.1:1111:1111"
      - target: 2222
        host_ip: 127.0.0.1
  db:
    expose: [5432]
"#,
        )
        .unwrap();

        assert_eq!(
            services
                .iter()
                .map(|service| service.name.as_str())
                .collect::<Vec<_>>(),
            ["api", "db", "web"]
        );
        assert_eq!(services[0].ports, [443, 3000]);
        assert!(services[1].ports.is_empty());
        assert_eq!(services[2].ports, [80]);
        assert!(services
            .iter()
            .all(|service| service.container_id.is_none()));
    }
}
