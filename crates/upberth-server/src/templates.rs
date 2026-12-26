use std::collections::BTreeMap;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use upberth_protocol::{BuildStrategy, RouteExposureMode, TailscaleProtocol, VolumeMountKind};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    crypto::generate_token,
    models::{ApplicationRecord, DeploymentRecord, EncryptedSecret},
    repo::{slugify, CreateApplicationInput},
    routes::{dispatch_application_deploy, DeployDispatchOptions},
    state::AppState,
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

#[derive(Debug, Clone, Serialize)]
pub struct TemplateVolumeSpec {
    pub kind: VolumeMountKind,
    pub name: &'static str,
    pub host_path: Option<&'static str>,
    pub mount_path: &'static str,
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TemplateEnvSpec {
    pub key: &'static str,
    pub default_value: Option<&'static str>,
    pub description: &'static str,
    pub is_secret: bool,
    pub auto_generate: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub image: &'static str,
    pub container_port: u16,
    pub healthcheck_path: &'static str,
    pub docs_url: &'static str,
    pub volumes: Vec<TemplateVolumeSpec>,
    pub env_vars: Vec<TemplateEnvSpec>,
}

pub fn catalog() -> Vec<AppTemplate> {
    vec![
        AppTemplate {
            id: "uptime-kuma",
            name: "Uptime Kuma",
            category: "Monitoring",
            description: "Self-hosted uptime monitoring tool with status pages and alerts.",
            image: "louislam/uptime-kuma:1",
            container_port: 3001,
            healthcheck_path: "/",
            docs_url: "https://github.com/louislam/uptime-kuma",
            volumes: vec![TemplateVolumeSpec {
                kind: VolumeMountKind::Volume,
                name: "data",
                host_path: None,
                mount_path: "/app/data",
                read_only: false,
            }],
            env_vars: vec![],
        },
        AppTemplate {
            id: "pocketbase",
            name: "PocketBase",
            category: "Backend",
            description: "Open-source backend in 1 binary with SQLite, auth, realtime, and admin UI.",
            image: "ghcr.io/muchobien/pocketbase:latest",
            container_port: 8090,
            healthcheck_path: "/api/health",
            docs_url: "https://pocketbase.io/docs/",
            volumes: vec![TemplateVolumeSpec {
                kind: VolumeMountKind::Volume,
                name: "pb-data",
                host_path: None,
                mount_path: "/pb_data",
                read_only: false,
            }],
            env_vars: vec![],
        },
        AppTemplate {
            id: "n8n",
            name: "n8n",
            category: "Automation",
            description: "Fair-code workflow automation platform with 400+ integrations and AI nodes.",
            image: "docker.n8n.io/n8nio/n8n:latest",
            container_port: 5678,
            healthcheck_path: "/healthz",
            docs_url: "https://docs.n8n.io/",
            volumes: vec![TemplateVolumeSpec {
                kind: VolumeMountKind::Volume,
                name: "n8n-data",
                host_path: None,
                mount_path: "/home/node/.n8n",
                read_only: false,
            }],
            env_vars: vec![
                TemplateEnvSpec {
                    key: "GENERIC_TIMEZONE",
                    default_value: Some("UTC"),
                    description: "Timezone used by cron/schedule nodes.",
                    is_secret: false,
                    auto_generate: false,
                },
                TemplateEnvSpec {
                    key: "N8N_SECURE_COOKIE",
                    default_value: Some("false"),
                    description: "Set to true when served exclusively over HTTPS.",
                    is_secret: false,
                    auto_generate: false,
                },
                TemplateEnvSpec {
                    key: "N8N_ENCRYPTION_KEY",
                    default_value: None,
                    description: "Key used to encrypt stored credentials.",
                    is_secret: true,
                    auto_generate: true,
                },
            ],
        },
        AppTemplate {
            id: "vaultwarden",
            name: "Vaultwarden",
            category: "Security",
            description: "Lightweight Bitwarden-compatible password manager server written in Rust.",
            image: "vaultwarden/server:latest",
            container_port: 80,
            healthcheck_path: "/alive",
            docs_url: "https://github.com/dani-garcia/vaultwarden",
            volumes: vec![TemplateVolumeSpec {
                kind: VolumeMountKind::Volume,
                name: "vw-data",
                host_path: None,
                mount_path: "/data",
                read_only: false,
            }],
            env_vars: vec![
                TemplateEnvSpec {
                    key: "SIGNUPS_ALLOWED",
                    default_value: Some("true"),
                    description: "Disable after creating your initial account.",
                    is_secret: false,
                    auto_generate: false,
                },
                TemplateEnvSpec {
                    key: "ADMIN_TOKEN",
                    default_value: None,
                    description: "Protects the /admin settings panel.",
                    is_secret: true,
                    auto_generate: true,
                },
            ],
        },
        AppTemplate {
            id: "dozzle",
            name: "Dozzle",
            category: "Monitoring",
            description: "Real-time Docker container log viewer with minimal resource usage.",
            image: "amir20/dozzle:latest",
            container_port: 8080,
            healthcheck_path: "/healthcheck",
            docs_url: "https://dozzle.dev/",
            volumes: vec![TemplateVolumeSpec {
                kind: VolumeMountKind::Bind,
                name: "docker-sock",
                host_path: Some("/var/run/docker.sock"),
                mount_path: "/var/run/docker.sock",
                read_only: true,
            }],
            env_vars: vec![],
        },
        AppTemplate {
            id: "gotify",
            name: "Gotify",
            category: "Notifications",
            description: "Simple self-hosted server for sending and receiving push notifications.",
            image: "gotify/server:latest",
            container_port: 80,
            healthcheck_path: "/health",
            docs_url: "https://gotify.net/docs/",
            volumes: vec![TemplateVolumeSpec {
                kind: VolumeMountKind::Volume,
                name: "gotify-data",
                host_path: None,
                mount_path: "/app/data",
                read_only: false,
            }],
            env_vars: vec![TemplateEnvSpec {
                key: "GOTIFY_DEFAULTUSER_PASS",
                default_value: None,
                description: "Initial password for the default admin account.",
                is_secret: true,
                auto_generate: true,
            }],
        },
        AppTemplate {
            id: "ntfy",
            name: "ntfy",
            category: "Notifications",
            description: "HTTP-based pub-sub notification service for phones and scripts.",
            image: "binwiederhier/ntfy:latest",
            container_port: 80,
            healthcheck_path: "/v1/health",
            docs_url: "https://docs.ntfy.sh/",
            volumes: vec![TemplateVolumeSpec {
                kind: VolumeMountKind::Volume,
                name: "ntfy-cache",
                host_path: None,
                mount_path: "/var/cache/ntfy",
                read_only: false,
            }],
            env_vars: vec![TemplateEnvSpec {
                key: "NTFY_BASE_URL",
                default_value: Some("http://localhost"),
                description: "Public URL used for attachment links.",
                is_secret: false,
                auto_generate: false,
            }],
        },
        AppTemplate {
            id: "meilisearch",
            name: "Meilisearch",
            category: "Search",
            description: "Lightning-fast, typo-tolerant full-text search engine API.",
            image: "getmeili/meilisearch:v1.12",
            container_port: 7700,
            healthcheck_path: "/health",
            docs_url: "https://www.meilisearch.com/docs",
            volumes: vec![TemplateVolumeSpec {
                kind: VolumeMountKind::Volume,
                name: "meili-data",
                host_path: None,
                mount_path: "/meili_data",
                read_only: false,
            }],
            env_vars: vec![TemplateEnvSpec {
                key: "MEILI_MASTER_KEY",
                default_value: None,
                description: "Master API key protecting search and indexing endpoints.",
                is_secret: true,
                auto_generate: true,
            }],
        },
    ]
}

#[derive(Debug, Serialize)]
pub struct TemplatesResponse {
    pub templates: Vec<AppTemplate>,
}

pub async fn list_templates(AuthUser(_sess): AuthUser) -> Json<TemplatesResponse> {
    Json(TemplatesResponse {
        templates: catalog(),
    })
}

#[derive(Debug, Deserialize)]
pub struct DeployTemplateRequest {
    pub project_id: Option<Uuid>,
    pub node_id: Option<Uuid>,
    pub name: Option<String>,
    pub domain: Option<String>,
    #[serde(default)]
    pub env_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct DeployTemplateResponse {
    pub application: ApplicationRecord,
    pub deployment: Option<DeploymentRecord>,
    pub generated_secrets: BTreeMap<String, String>,
}

pub async fn deploy_template(
    AuthUser(sess): AuthUser,
    Path(template_id): Path<String>,
    State(state): State<AppState>,
    Json(body): Json<DeployTemplateRequest>,
) -> Result<(StatusCode, Json<DeployTemplateResponse>), ApiErr> {
    crate::phase4::require_min_role(&sess, "developer")?;
    let template = catalog()
        .into_iter()
        .find(|t| t.id == template_id)
        .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Template not found"))?;

    let projects = state
        .repo
        .list_projects(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let project = match body.project_id {
        Some(pid) => projects
            .into_iter()
            .find(|p| p.id == pid)
            .ok_or_else(|| err_json(StatusCode::NOT_FOUND, "Project not found"))?,
        None => projects.into_iter().next().ok_or_else(|| {
            err_json(
                StatusCode::BAD_REQUEST,
                "Create a project first before deploying a template",
            )
        })?,
    };

    let app_name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(template.name)
        .to_string();
    let short = &Uuid::new_v4().simple().to_string()[..6];
    let slug = format!("{}-{short}", slugify(&app_name));

    let app = state
        .repo
        .create_application(CreateApplicationInput {
            workspace_id: sess.workspace.id,
            project_id: project.id,
            environment_id: project.default_environment_id,
            node_id: body.node_id,
            slug,
            name: app_name,
            build_strategy: BuildStrategy::PrebuiltImage,
            git_repository: None,
            git_branch: None,
            github_connection_id: None,
            github_repo_full_name: None,
            image: Some(template.image.to_string()),
            dockerfile_path: None,
            compose_path: None,
            healthcheck_path: Some(template.healthcheck_path.to_string()),
            container_port: template.container_port,
            webhook_secret: None,
        })
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    for vol in &template.volumes {
        state
            .repo
            .upsert_application_volume(
                sess.workspace.id,
                app.id,
                vol.kind,
                vol.name.to_string(),
                vol.host_path.map(ToString::to_string),
                vol.mount_path.to_string(),
                None,
                vol.read_only,
            )
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    let mut generated_secrets = BTreeMap::new();
    let mut env_items = Vec::new();
    for ev in &template.env_vars {
        let value = if let Some(ov) = body.env_overrides.get(ev.key).filter(|v| !v.is_empty()) {
            ov.clone()
        } else if ev.auto_generate {
            let secret = generate_token("ub_tpl");
            generated_secrets.insert(ev.key.to_string(), secret.clone());
            secret
        } else if let Some(def) = ev.default_value {
            def.to_string()
        } else {
            continue;
        };
        let aad = format!("{}:{}:{}", sess.workspace.id, app.id, ev.key);
        let (ciphertext, nonce) = state
            .secrets
            .encrypt(&value, &aad)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        env_items.push((
            ev.key.to_string(),
            EncryptedSecret { ciphertext, nonce },
            false,
            ev.is_secret,
        ));
    }
    if !env_items.is_empty() {
        state
            .repo
            .upsert_env_vars_bulk(sess.workspace.id, app.id, env_items)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    if let Some(domain) = body
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        state
            .repo
            .create_route(
                sess.workspace.id,
                app.id,
                domain,
                "/",
                template.container_port,
                true,
                None,
                RouteExposureMode::Domain,
                None,
                false,
                TailscaleProtocol::Https,
            )
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    let deployment = if body.node_id.is_some() {
        Some(
            dispatch_application_deploy(
                &state,
                &app,
                DeployDispatchOptions {
                    triggered_by: Some(sess.user.id),
                    commit_sha: None,
                    commit_message: Some(format!("One-click deploy from template: {}", template.name)),
                    rollback_from_id: None,
                    preview_pr_number: None,
                    preview_branch: None,
                    preview_domain: None,
                    no_cache: false,
                },
            )
            .await?,
        )
    } else {
        None
    };

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "template.deployed",
            "application",
            app.id.to_string(),
            serde_json::json!({ "template_id": template.id, "image": template.image }),
        )
        .await;

    Ok((
        StatusCode::CREATED,
        Json(DeployTemplateResponse {
            application: app,
            deployment,
            generated_secrets,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::matches_watch_paths;

    #[test]
    fn template_catalog_has_unique_ids_and_valid_ports() {
        let items = catalog();
        assert!(items.len() >= 6);
        let mut ids = std::collections::HashSet::new();
        for item in &items {
            assert!(ids.insert(item.id), "duplicate template id {}", item.id);
            assert!(item.container_port > 0);
            assert!(item.healthcheck_path.starts_with('/'));
            assert!(!item.image.is_empty());
        }
    }

    #[test]
    fn matches_monorepo_watch_paths_correctly() {
        let patterns = vec![
            "apps/api/**".to_string(),
            "packages/shared/*".to_string(),
            "*.lock".to_string(),
        ];
        assert!(matches_watch_paths(&patterns, &["apps/api/src/main.rs".into()]));
        assert!(matches_watch_paths(&patterns, &["packages/shared/index.ts".into()]));
        assert!(!matches_watch_paths(&patterns, &["packages/shared/sub/deep.ts".into()]));
        assert!(matches_watch_paths(&patterns, &["Cargo.lock".into()]));
        assert!(!matches_watch_paths(&patterns, &["apps/web/app/page.tsx".into()]));
        // Empty watch_paths or omitted files fail open
        assert!(matches_watch_paths(&[], &["anything.txt".into()]));
        assert!(matches_watch_paths(&patterns, &[]));
    }
}
