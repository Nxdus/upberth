use std::collections::BTreeSet;

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    Json,
};
use serde_yaml::Value;
use upberth_protocol::BuildStrategy;
use uuid::Uuid;

use crate::{auth::AuthUser, github::read_repository_file, state::AppState};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn error(status: StatusCode, message: &str) -> ApiErr {
    (status, Json(serde_json::json!({ "error": message })))
}

pub async fn suggestions(
    AuthUser(sess): AuthUser,
    Path(app_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<
    (
        [(header::HeaderName, &'static str); 1],
        Json<BTreeSet<String>>,
    ),
    ApiErr,
> {
    let app = state
        .repo
        .get_application(sess.workspace.id, app_id)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not load application",
            )
        })?
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Application not found"))?;

    let mut keys = BTreeSet::new();
    if app.build_strategy == BuildStrategy::Compose {
        let path = app.compose_path.as_deref().unwrap_or("docker-compose.yml");
        let content = read_repository_file(&state, &app, path).await?;
        let doc = serde_yaml::from_str(&content).map_err(|_| {
            error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Could not parse the Compose YAML",
            )
        })?;
        collect_references(&doc, &mut keys);
    }
    if app.build_strategy != BuildStrategy::PrebuiltImage {
        match read_repository_file(&state, &app, ".env.example").await {
            Ok(content) => keys.extend(content.lines().filter_map(example_key).map(str::to_owned)),
            Err((StatusCode::NOT_FOUND, _)) => {}
            Err(err) => return Err(err),
        }
    }
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(keys)))
}

fn name_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn name_length(name: &str) -> usize {
    if !name.bytes().next().is_some_and(name_start) {
        return 0;
    }
    name.bytes()
        .take_while(|byte| name_start(*byte) || byte.is_ascii_digit())
        .count()
}

fn example_key(line: &str) -> Option<&str> {
    let line = line.trim_start_matches('\u{feff}').trim_start();
    let line = line.strip_prefix("export ").unwrap_or(line);
    let key = line.split_once('=')?.0.trim();
    (!key.is_empty() && name_length(key) == key.len()).then_some(key)
}

fn collect_references(value: &Value, keys: &mut BTreeSet<String>) {
    match value {
        Value::Mapping(map) => map
            .values()
            .for_each(|value| collect_references(value, keys)),
        Value::Sequence(entries) => entries
            .iter()
            .for_each(|value| collect_references(value, keys)),
        Value::String(value) => {
            let mut remaining = value.as_str();
            while let Some((_, after_dollar)) = remaining.split_once('$') {
                if let Some(escaped) = after_dollar.strip_prefix('$') {
                    remaining = escaped;
                    continue;
                }
                let name = after_dollar.strip_prefix('{').unwrap_or(after_dollar);
                let length = name_length(name);
                if length > 0 {
                    keys.insert(name[..length].into());
                }
                remaining = &name[length..];
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_compose_references_and_ignores_escaped_dollars_and_mapping_keys() {
        let doc = serde_yaml::from_str(
            r#"services: {web: {environment: {"${IGNORED}": '$${ESCAPED} $SIMPLE ${PORT:-${FALLBACK}}'}}}"#,
        )
        .unwrap();
        let mut keys = BTreeSet::new();
        collect_references(&doc, &mut keys);
        assert_eq!(
            keys,
            ["FALLBACK", "PORT", "SIMPLE"].map(String::from).into()
        );
    }

    #[test]
    fn extracts_only_valid_example_keys() {
        assert_eq!(
            example_key("export DATABASE_URL = placeholder"),
            Some("DATABASE_URL")
        );
        assert_eq!(example_key("# COMMENT=example"), None);
        assert_eq!(example_key("INVALID-NAME=example"), None);
    }
}
