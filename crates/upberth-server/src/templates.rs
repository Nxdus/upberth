use std::collections::BTreeMap;
use std::sync::OnceLock;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use upberth_protocol::{
    BuildStrategy, InlineComposeFile, RouteExposureMode, TailscaleProtocol, VolumeMountKind,
};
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

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TemplateKind {
    #[default]
    PrebuiltImage,
    InlineCompose,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateVolumeSpec {
    pub kind: VolumeMountKind,
    pub name: String,
    pub host_path: Option<String>,
    pub mount_path: String,
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateEnvSpec {
    pub key: String,
    pub default_value: Option<String>,
    pub description: String,
    pub is_secret: bool,
    pub auto_generate: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateComposeSpec {
    pub yaml: String,
    #[serde(default)]
    pub files: Vec<InlineComposeFile>,
    pub primary_service: String,
    pub primary_port: u16,
    #[serde(default)]
    pub requires_domain: bool,
    #[serde(default)]
    pub services: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppTemplate {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    #[serde(default)]
    pub kind: TemplateKind,
    #[serde(default)]
    pub image: String,
    pub container_port: u16,
    pub healthcheck_path: String,
    pub docs_url: String,
    #[serde(default)]
    pub volumes: Vec<TemplateVolumeSpec>,
    #[serde(default)]
    pub env_vars: Vec<TemplateEnvSpec>,
    #[serde(default, skip_serializing)]
    pub compose: Option<TemplateComposeSpec>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub requires_domain: bool,
    #[serde(default)]
    pub services: Vec<String>,
    #[serde(default)]
    pub compose_yaml: Option<String>,
}

const CATALOG_JSON: &str = include_str!("../templates/catalog.json");

fn load_catalog() -> Vec<AppTemplate> {
    let mut items: Vec<AppTemplate> =
        serde_json::from_str(CATALOG_JSON).expect("templates/catalog.json must be valid JSON");
    for item in &mut items {
        if let Some(compose) = &item.compose {
            item.requires_domain = compose.requires_domain;
            if item.services.is_empty() {
                item.services = compose.services.clone();
            }
            if item.compose_yaml.is_none() {
                item.compose_yaml = Some(compose.yaml.clone());
            }
        }
    }
    items
}

pub fn catalog() -> Vec<AppTemplate> {
    static CATALOG: OnceLock<Vec<AppTemplate>> = OnceLock::new();
    CATALOG.get_or_init(load_catalog).clone()
}

fn normalize_domain_fqdn(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    without_scheme
        .split('/')
        .next()
        .unwrap_or("")
        .trim_end_matches(':')
        .to_string()
}

fn normalize_domain_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{}", normalize_domain_fqdn(trimmed))
    }
}

pub fn render_template_placeholders(
    input: &str,
    domain: Option<&str>,
    env_overrides: &BTreeMap<String, String>,
    generated_secrets: &mut BTreeMap<String, String>,
) -> Result<String, String> {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let after_start = &rest[start + 2..];
        let Some(end) = after_start.find("}}") else {
            output.push_str("{{");
            rest = after_start;
            continue;
        };
        let token = after_start[..end].trim();
        rest = &after_start[end + 2..];
        if let Some(key) = token.strip_prefix("SECRET:") {
            let key = key.trim();
            let value = if let Some(ov) = env_overrides.get(key).filter(|v| !v.is_empty()) {
                ov.clone()
            } else if let Some(existing) = generated_secrets.get(key) {
                existing.clone()
            } else {
                let secret = generate_token("ub_tpl");
                generated_secrets.insert(key.to_string(), secret.clone());
                secret
            };
            output.push_str(&value);
        } else if let Some(key) = token.strip_prefix("LARAVEL_KEY:") {
            let key = key.trim();
            let value = if let Some(ov) = env_overrides.get(key).filter(|v| !v.is_empty()) {
                ov.clone()
            } else if let Some(existing) = generated_secrets.get(key) {
                existing.clone()
            } else {
                let mut bytes = [0u8; 32];
                rand::rngs::OsRng.fill_bytes(&mut bytes);
                let secret = format!("base64:{}", STANDARD.encode(bytes));
                generated_secrets.insert(key.to_string(), secret.clone());
                secret
            };
            output.push_str(&value);
        } else if let Some(key) = token.strip_prefix("HEX64:") {
            let key = key.trim();
            let value = if let Some(ov) = env_overrides.get(key).filter(|v| !v.is_empty()) {
                ov.clone()
            } else if let Some(existing) = generated_secrets.get(key) {
                existing.clone()
            } else {
                let mut bytes = [0u8; 32];
                rand::rngs::OsRng.fill_bytes(&mut bytes);
                let secret = hex::encode(bytes);
                generated_secrets.insert(key.to_string(), secret.clone());
                secret
            };
            output.push_str(&value);
        } else if let Some(key) = token.strip_prefix("HEX32:") {
            let key = key.trim();
            let value = if let Some(ov) = env_overrides.get(key).filter(|v| !v.is_empty()) {
                ov.clone()
            } else if let Some(existing) = generated_secrets.get(key) {
                existing.clone()
            } else {
                let mut bytes = [0u8; 16];
                rand::rngs::OsRng.fill_bytes(&mut bytes);
                let secret = hex::encode(bytes);
                generated_secrets.insert(key.to_string(), secret.clone());
                secret
            };
            output.push_str(&value);
        } else if token.starts_with("FQDN:") {
            let raw = domain
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "A domain is required to deploy this stack template".to_string())?;
            output.push_str(&normalize_domain_fqdn(raw));
        } else if token.starts_with("URL:") {
            let raw = domain
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "A domain is required to deploy this stack template".to_string())?;
            output.push_str(&normalize_domain_url(raw));
        } else {
            output.push_str("{{");
            output.push_str(token);
            output.push_str("}}");
        }
    }
    output.push_str(rest);
    Ok(output)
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
    #[serde(default)]
    pub compose_port_overrides: Vec<upberth_protocol::ComposePortOverride>,
    #[serde(default)]
    pub force_override: bool,
    #[serde(default)]
    pub override_reason: Option<String>,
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

    let clean_domain = body
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let app_name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&template.name)
        .to_string();
    let short = &Uuid::new_v4().simple().to_string()[..6];
    let slug = format!("{}-{short}", slugify(&app_name));

    let mut generated_secrets = BTreeMap::new();
    let (
        build_strategy,
        image,
        inline_compose_yaml,
        inline_compose_files_json,
        container_port,
        route_compose_service,
    ) = match (&template.kind, &template.compose) {
        (TemplateKind::InlineCompose, Some(compose)) => {
            if compose.requires_domain && clean_domain.is_none() {
                return Err(err_json(
                    StatusCode::BAD_REQUEST,
                    "A domain is required to deploy this stack template",
                ));
            }
            let rendered_yaml = render_template_placeholders(
                &compose.yaml,
                clean_domain,
                &body.env_overrides,
                &mut generated_secrets,
            )
            .map_err(|msg| err_json(StatusCode::BAD_REQUEST, msg))?;
            if let Some(node_id) = body.node_id {
                let parsed = crate::ports::parse_compose_published_ports(
                    &rendered_yaml,
                    &body.env_overrides,
                    &body.compose_port_overrides,
                )
                .unwrap_or_default();
                let candidates: Vec<crate::ports::NodePortCandidate> = parsed
                    .into_iter()
                    .filter_map(|p| {
                        p.effective_host_port.map(|hp| crate::ports::NodePortCandidate {
                            port: hp,
                            protocol: p.protocol,
                            host_ip: p.host_ip.unwrap_or_else(|| "0.0.0.0".into()),
                            label: Some(p.service),
                        })
                    })
                    .collect();
                crate::ports::enforce_port_candidates(
                    &state,
                    &sess,
                    node_id,
                    &candidates,
                    &crate::ports::PortExclusion::default(),
                    body.force_override,
                    body.override_reason.as_deref(),
                    "deploy_template",
                )
                .await?;
            }
            let rendered_yaml = crate::ports::apply_compose_port_overrides_to_yaml(
                &rendered_yaml,
                &body.env_overrides,
                &body.compose_port_overrides,
            )
            .map_err(|msg| err_json(StatusCode::BAD_REQUEST, msg))?;
            let mut rendered_files = Vec::with_capacity(compose.files.len());
            for file in &compose.files {
                let content = render_template_placeholders(
                    &file.content,
                    clean_domain,
                    &body.env_overrides,
                    &mut generated_secrets,
                )
                .map_err(|msg| err_json(StatusCode::BAD_REQUEST, msg))?;
                rendered_files.push(InlineComposeFile {
                    path: file.path.clone(),
                    content,
                });
            }
            let files_json = if rendered_files.is_empty() {
                None
            } else {
                Some(
                    serde_json::to_string(&rendered_files)
                        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?,
                )
            };
            (
                BuildStrategy::Compose,
                None,
                Some(rendered_yaml),
                files_json,
                compose.primary_port,
                Some(compose.primary_service.clone()),
            )
        }
        _ => (
            BuildStrategy::PrebuiltImage,
            Some(template.image.clone()),
            None,
            None,
            template.container_port,
            None,
        ),
    };

    let app = state
        .repo
        .create_application(CreateApplicationInput {
            workspace_id: sess.workspace.id,
            project_id: project.id,
            environment_id: project.default_environment_id,
            node_id: body.node_id,
            slug,
            name: app_name,
            build_strategy,
            git_repository: None,
            git_branch: None,
            github_connection_id: None,
            github_repo_full_name: None,
            image,
            dockerfile_path: None,
            compose_path: None,
            inline_compose_yaml,
            inline_compose_files_json,
            compose_port_overrides_json: if body.compose_port_overrides.is_empty() {
                None
            } else {
                serde_json::to_string(&body.compose_port_overrides).ok()
            },
            healthcheck_path: Some(template.healthcheck_path.clone()),
            container_port,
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
                vol.name.clone(),
                vol.host_path.clone(),
                vol.mount_path.clone(),
                None,
                vol.read_only,
            )
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    let mut env_items = Vec::new();
    for ev in &template.env_vars {
        let value = if let Some(ov) = body.env_overrides.get(&ev.key).filter(|v| !v.is_empty()) {
            ov.clone()
        } else if let Some(existing) = generated_secrets.get(&ev.key) {
            existing.clone()
        } else if ev.auto_generate {
            let secret = generate_token("ub_tpl");
            generated_secrets.insert(ev.key.clone(), secret.clone());
            secret
        } else if let Some(def) = &ev.default_value {
            def.clone()
        } else {
            continue;
        };
        let aad = format!("{}:{}:{}", sess.workspace.id, app.id, ev.key);
        let (ciphertext, nonce) = state
            .secrets
            .encrypt(&value, &aad)
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        env_items.push((
            ev.key.clone(),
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

    if let Some(domain) = clean_domain {
        state
            .repo
            .create_route(
                sess.workspace.id,
                app.id,
                domain,
                "/",
                container_port,
                true,
                route_compose_service,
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
                    commit_message: Some(format!(
                        "One-click deploy from template: {}",
                        template.name
                    )),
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
            serde_json::json!({
                "template_id": template.id,
                "kind": template.kind,
                "image": template.image,
            }),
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
        assert!(items.len() >= 49);
        let mut ids = std::collections::HashSet::new();
        for item in &items {
            assert!(ids.insert(item.id.as_str()), "duplicate template id {}", item.id);
            assert!(item.container_port > 0);
            assert!(item.healthcheck_path.starts_with('/'));
            for vol in &item.volumes {
                assert!(
                    vol.mount_path.starts_with('/'),
                    "invalid mount path for {}: {}",
                    item.id,
                    vol.mount_path
                );
            }
            match item.kind {
                TemplateKind::PrebuiltImage => assert!(
                    !item.image.is_empty(),
                    "missing image for prebuilt template {}",
                    item.id
                ),
                TemplateKind::InlineCompose => {
                    let compose = item
                        .compose
                        .as_ref()
                        .expect("inline compose template must specify compose spec");
                    assert!(!compose.yaml.trim().is_empty());
                    assert!(!compose.primary_service.trim().is_empty());
                    assert!(compose.primary_port > 0);
                    assert!(
                        !compose.yaml.contains("SERVICE_PASSWORD_")
                            && !compose.yaml.contains("SERVICE_URL_")
                            && !compose.yaml.contains("SERVICE_FQDN_"),
                        "template {} still contains unmapped Coolify placeholder",
                        item.id
                    );
                    let doc: serde_yaml::Value = serde_yaml::from_str(&compose.yaml)
                        .unwrap_or_else(|e| panic!("invalid compose YAML in {}: {e}", item.id));
                    assert!(
                        doc.get("services")
                            .and_then(|s| s.get(&compose.primary_service))
                            .is_some(),
                        "primary_service {} missing from services in {}",
                        compose.primary_service,
                        item.id
                    );
                    if !compose.services.is_empty() {
                        assert!(
                            compose.services.contains(&compose.primary_service),
                            "primary_service {} not listed in services metadata for {}",
                            compose.primary_service,
                            item.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn template_compose_renders_placeholders_and_rejects_missing_domain() {
        let mut secrets = BTreeMap::new();
        let mut overrides = BTreeMap::new();
        overrides.insert("CUSTOM_KEY".into(), "user-value".into());

        let rendered = render_template_placeholders(
            "HOST={{FQDN:APP}} URL={{URL:APP}} S1={{SECRET:DB_PASS}} S2={{SECRET:DB_PASS}} C={{SECRET:CUSTOM_KEY}} K={{LARAVEL_KEY:APP_KEY}} H64={{HEX64:CK}} H32={{HEX32:CIV}}",
            Some("https://app.example.com/"),
            &overrides,
            &mut secrets,
        )
        .expect("render placeholders");

        assert!(rendered.contains("HOST=app.example.com"));
        assert!(rendered.contains("URL=https://app.example.com"));
        assert!(rendered.contains("C=user-value"));
        let db_pass = secrets.get("DB_PASS").expect("generated DB_PASS");
        assert!(db_pass.starts_with("ub_tpl_"));
        assert!(rendered.contains(&format!("S1={db_pass} S2={db_pass}")));
        let app_key = secrets.get("APP_KEY").expect("generated APP_KEY");
        assert!(app_key.starts_with("base64:"));
        assert_eq!(STANDARD.decode(&app_key["base64:".len()..]).unwrap().len(), 32);
        assert!(rendered.contains(&format!("K={app_key}")));
        let ck = secrets.get("CK").expect("generated CK");
        assert_eq!(ck.len(), 64);
        assert!(rendered.contains(&format!("H64={ck}")));
        let civ = secrets.get("CIV").expect("generated CIV");
        assert_eq!(civ.len(), 32);
        assert!(rendered.contains(&format!("H32={civ}")));

        let err = render_template_placeholders(
            "URL={{URL:APP}}",
            None,
            &BTreeMap::new(),
            &mut BTreeMap::new(),
        );
        assert!(err.is_err());
    }

    #[test]
    fn matches_monorepo_watch_paths_correctly() {
        let patterns = vec![
            "apps/api/**".to_string(),
            "packages/shared/*".to_string(),
            "*.lock".to_string(),
        ];
        assert!(matches_watch_paths(
            &patterns,
            &["apps/api/src/main.rs".into()]
        ));
        assert!(matches_watch_paths(
            &patterns,
            &["packages/shared/index.ts".into()]
        ));
        assert!(!matches_watch_paths(
            &patterns,
            &["packages/shared/sub/deep.ts".into()]
        ));
        assert!(matches_watch_paths(&patterns, &["Cargo.lock".into()]));
        assert!(!matches_watch_paths(
            &patterns,
            &["apps/web/app/page.tsx".into()]
        ));
        // Empty watch_paths or omitted files fail open
        assert!(matches_watch_paths(&[], &["anything.txt".into()]));
        assert!(matches_watch_paths(&patterns, &[]));
    }
}
