use std::collections::{BTreeMap, BTreeSet};

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    Json,
};
use serde::Serialize;
use serde_yaml::Value;
use upberth_protocol::{BuildStrategy, RouteExposureMode};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    github::read_repository_file,
    models::{ApplicationRecord, RouteRecord},
    state::AppState,
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

const ENV_TEMPLATE_FILES: &[&str] = &[".env.example", ".env.sample", ".env.template"];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EnvSuggestion {
    pub key: String,
    pub sources: Vec<String>,
    pub suggested_value: Option<String>,
    pub hint: Option<String>,
    pub has_default: bool,
    pub suggested_is_secret: bool,
    pub suggested_is_build_time: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvSuggestionsResponse {
    pub suggestions: Vec<EnvSuggestion>,
}

#[derive(Debug, Default)]
struct SuggestionDraft {
    sources: BTreeSet<String>,
    suggested_value: Option<String>,
    value_priority: u8,
    hint: Option<String>,
    has_default: bool,
    from_dockerfile_arg: bool,
}

impl SuggestionDraft {
    fn add_source(&mut self, source: &str) {
        self.sources.insert(source.to_owned());
    }

    fn set_value(&mut self, value: String, priority: u8) {
        if priority >= self.value_priority {
            self.suggested_value = Some(value);
            self.value_priority = priority;
        }
    }

    fn set_hint(&mut self, hint: String) {
        if self.hint.is_none() && !hint.trim().is_empty() {
            self.hint = Some(hint.trim().to_owned());
        }
    }
}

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
        Json<EnvSuggestionsResponse>,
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

    let mut drafts: BTreeMap<String, SuggestionDraft> = BTreeMap::new();
    let mut scan_dirs: BTreeSet<String> = BTreeSet::new();
    scan_dirs.insert(String::new());

    if app.build_strategy == BuildStrategy::Compose {
        let path = app.compose_path.as_deref().unwrap_or("docker-compose.yml");
        if let Some(dir) = parent_dir(path) {
            scan_dirs.insert(dir);
        }
        let content = read_repository_file(&state, &app, path).await?;
        let doc = serde_yaml::from_str(&content).map_err(|_| {
            error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Could not parse the Compose YAML",
            )
        })?;
        collect_compose_references(&doc, &mut drafts);
    }

    if app.build_strategy == BuildStrategy::Dockerfile {
        let path = app.dockerfile_path.as_deref().unwrap_or("Dockerfile");
        if let Some(dir) = parent_dir(path) {
            scan_dirs.insert(dir);
        }
        match read_repository_file(&state, &app, path).await {
            Ok(content) => collect_dockerfile_vars(&content, &mut drafts),
            Err((StatusCode::NOT_FOUND, _)) => {}
            Err(err) => return Err(err),
        }
    }

    if app.build_strategy != BuildStrategy::PrebuiltImage {
        for dir in &scan_dirs {
            for file in ENV_TEMPLATE_FILES {
                let rel_path = if dir.is_empty() {
                    (*file).to_owned()
                } else {
                    format!("{dir}/{file}")
                };
                match read_repository_file(&state, &app, &rel_path).await {
                    Ok(content) => collect_env_template_vars(&content, file, &mut drafts),
                    Err((StatusCode::NOT_FOUND, _)) => {}
                    Err(err) => return Err(err),
                }
            }
        }
    }

    let routes = state
        .repo
        .list_routes(sess.workspace.id, app_id)
        .await
        .unwrap_or_default();
    apply_platform_suggestions(&app, &routes, &mut drafts);

    let suggestions = drafts
        .into_iter()
        .map(|(key, draft)| {
            let suggested_is_secret = is_secret_key(&key);
            let suggested_is_build_time = is_build_time_key(&key, draft.from_dockerfile_arg);
            EnvSuggestion {
                key,
                sources: draft.sources.into_iter().collect(),
                suggested_value: draft.suggested_value,
                hint: draft.hint,
                has_default: draft.has_default,
                suggested_is_secret,
                suggested_is_build_time,
            }
        })
        .collect();

    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(EnvSuggestionsResponse { suggestions }),
    ))
}

fn parent_dir(path: &str) -> Option<String> {
    let normalized = path.trim().trim_start_matches("./").trim_end_matches('/');
    let (dir, _) = normalized.rsplit_once('/')?;
    (!dir.is_empty() && dir != ".").then(|| dir.to_owned())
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

fn is_valid_key(key: &str) -> bool {
    !key.is_empty() && name_length(key) == key.len()
}

fn is_client_public_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    [
        "NEXT_PUBLIC_",
        "VITE_",
        "NUXT_PUBLIC_",
        "PUBLIC_",
        "REACT_APP_",
        "GATSBY_",
        "EXPO_PUBLIC_",
    ]
    .iter()
    .any(|prefix| upper.starts_with(prefix))
}

fn is_build_time_key(key: &str, from_dockerfile_arg: bool) -> bool {
    from_dockerfile_arg || is_client_public_key(key)
}

fn is_secret_key(key: &str) -> bool {
    if is_client_public_key(key) {
        return false;
    }
    let upper = key.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "DATABASE_URL"
            | "REDIS_URL"
            | "MONGO_URI"
            | "MONGODB_URI"
            | "MONGO_URL"
            | "MONGODB_URL"
            | "POSTGRES_URL"
            | "MYSQL_URL"
            | "SENTRY_DSN"
            | "DSN"
            | "APP_KEY"
            | "JWT_KEY"
            | "NEXTAUTH_SECRET"
            | "AUTH_SECRET"
            | "SMTP_PASS"
            | "SMTP_PASSWORD"
    ) {
        return true;
    }
    [
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "TOKEN",
        "API_KEY",
        "APIKEY",
        "PRIVATE_KEY",
        "ACCESS_KEY",
        "CLIENT_SECRET",
        "AUTH_KEY",
        "SIGNING_KEY",
        "ENCRYPTION_KEY",
        "MASTER_KEY",
        "SESSION_KEY",
        "WEBHOOK_SECRET",
        "COOKIE_SECRET",
        "PRIVATEKEY",
    ]
    .iter()
    .any(|needle| upper.contains(needle))
}

fn is_placeholder_value(key: &str, value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();

    // Angle-bracket templates or ellipsis placeholders
    if (trimmed.starts_with('<') && trimmed.ends_with('>'))
        || lower.contains("<your")
        || lower.contains("...")
        || lower.contains("xxx")
    {
        return true;
    }

    // Explicit template / example markers
    const MARKERS: &[&str] = &[
        "your_",
        "your-",
        "your ",
        "changeme",
        "change-me",
        "change_me",
        "replace_me",
        "replace-me",
        "replace_with",
        "replace-with",
        "placeholder",
        "example.com",
        "example.org",
        "todo",
        "insert_",
        "insert-",
        "put_your",
        "enter_your",
        "generate_me",
        "sk_test_",
        "pk_test_",
        "sk_live_",
        "pk_live_",
        "ghp_",
        "gho_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "user:pass@",
        "username:password@",
        "postgres:postgres@",
        "root:root@",
        "admin:admin@",
    ];
    if MARKERS.iter().any(|marker| lower.contains(marker)) {
        return true;
    }

    // Localhost connection URLs copied from dev templates
    if (lower.starts_with("postgres://")
        || lower.starts_with("postgresql://")
        || lower.starts_with("mysql://")
        || lower.starts_with("redis://")
        || lower.starts_with("mongodb://")
        || lower.starts_with("amqp://")
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1"))
        && (lower.contains("localhost") || lower.contains("127.0.0.1"))
    {
        return true;
    }

    // Weak literal values on secret keys should never be pre-filled
    if is_secret_key(key)
        && (matches!(
            lower.as_str(),
            "secret"
                | "mysecret"
                | "my-secret"
                | "my_secret"
                | "password"
                | "pass"
                | "pwd"
                | "token"
                | "dev"
                | "test"
                | "debug"
                | "1234"
                | "12345"
                | "123456"
                | "12345678"
                | "qwerty"
                | "admin"
                | "root"
                | "postgres"
                | "mysql"
                | "redis"
                | "example"
                | "sample"
                | "dummy"
                | "fake"
                | "none"
                | "null"
                | "unset"
        ) || lower.starts_with("dev-")
            || lower.starts_with("dev_")
            || lower.starts_with("test-")
            || lower.starts_with("test_")
            || lower.starts_with("supersecret")
            || lower.starts_with("super-secret"))
    {
        return true;
    }

    false
}

fn record_candidate_value(
    draft: &mut SuggestionDraft,
    key: &str,
    raw_value: &str,
    priority: u8,
) {
    let trimmed = raw_value.trim();
    if trimmed.is_empty() {
        return;
    }
    if is_placeholder_value(key, trimmed) {
        draft.set_hint(trimmed.to_owned());
    } else {
        draft.set_value(trimmed.to_owned(), priority);
    }
}

fn find_matching_brace(input: &str) -> Option<usize> {
    let mut depth = 1usize;
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'$' {
                i += 2;
                continue;
            }
            if bytes[i + 1] == b'{' {
                depth += 1;
                i += 2;
                continue;
            }
        } else if bytes[i] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn collect_compose_references(value: &Value, drafts: &mut BTreeMap<String, SuggestionDraft>) {
    match value {
        Value::Mapping(map) => map
            .values()
            .for_each(|v| collect_compose_references(v, drafts)),
        Value::Sequence(entries) => entries
            .iter()
            .for_each(|v| collect_compose_references(v, drafts)),
        Value::String(s) => scan_compose_string(s, drafts),
        _ => {}
    }
}

fn scan_compose_string(input: &str, drafts: &mut BTreeMap<String, SuggestionDraft>) {
    let mut remaining = input;
    while let Some((_, after_dollar)) = remaining.split_once('$') {
        if let Some(escaped) = after_dollar.strip_prefix('$') {
            remaining = escaped;
            continue;
        }
        if let Some(braced) = after_dollar.strip_prefix('{') {
            let length = name_length(braced);
            if length == 0 {
                remaining = braced;
                continue;
            }
            let key = &braced[..length];
            if let Some(close_idx) = find_matching_brace(braced) {
                let expr = &braced[length..close_idx];
                let draft = drafts.entry(key.to_owned()).or_default();
                draft.add_source("compose");

                if let Some(default_val) = expr
                    .strip_prefix(":-")
                    .or_else(|| expr.strip_prefix('-'))
                {
                    draft.has_default = true;
                    if default_val.contains('$') {
                        scan_compose_string(default_val, drafts);
                    } else {
                        record_candidate_value(draft, key, default_val, 3);
                    }
                } else if let Some(err_msg) = expr
                    .strip_prefix(":?")
                    .or_else(|| expr.strip_prefix('?'))
                {
                    if err_msg.contains('$') {
                        scan_compose_string(err_msg, drafts);
                    } else if !err_msg.trim().is_empty() {
                        draft.set_hint(err_msg.to_owned());
                    }
                } else if let Some(alt_val) = expr
                    .strip_prefix(":+")
                    .or_else(|| expr.strip_prefix('+'))
                {
                    draft.has_default = true;
                    if alt_val.contains('$') {
                        scan_compose_string(alt_val, drafts);
                    }
                }
                remaining = &braced[close_idx + 1..];
            } else {
                let draft = drafts.entry(key.to_owned()).or_default();
                draft.add_source("compose");
                remaining = &braced[length..];
            }
        } else {
            let length = name_length(after_dollar);
            if length > 0 {
                let key = &after_dollar[..length];
                drafts
                    .entry(key.to_owned())
                    .or_default()
                    .add_source("compose");
            }
            remaining = &after_dollar[length..];
        }
    }
}

fn parse_env_value(raw: &str) -> String {
    let trimmed = raw.trim_start();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(next) = chars.next() {
                    match next {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    }
                }
            } else if ch == '"' {
                break;
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        if let Some((val, _)) = rest.split_once('\'') {
            return val.to_owned();
        }
        return rest.trim_end().to_owned();
    }
    // Unquoted value: strip inline comment preceded by whitespace
    let mut prev_ws = false;
    for (idx, ch) in trimmed.char_indices() {
        if ch == '#' && prev_ws {
            return trimmed[..idx].trim_end().to_owned();
        }
        prev_ws = ch.is_whitespace();
    }
    trimmed.trim_end().to_owned()
}

fn parse_env_line(line: &str) -> Option<(String, String)> {
    let line = line.trim_start_matches('\u{feff}').trim_start();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let line = line.strip_prefix("export ").unwrap_or(line);
    let (key, raw_value) = line.split_once('=')?;
    let key = key.trim();
    if !is_valid_key(key) {
        return None;
    }
    Some((key.to_owned(), parse_env_value(raw_value)))
}

fn collect_env_template_vars(
    content: &str,
    source_label: &str,
    drafts: &mut BTreeMap<String, SuggestionDraft>,
) {
    for line in content.lines() {
        let Some((key, value)) = parse_env_line(line) else {
            continue;
        };
        let draft = drafts.entry(key.clone()).or_default();
        draft.add_source(source_label);
        if !value.is_empty() && !value.contains('$') {
            record_candidate_value(draft, &key, &value, 2);
        }
    }
}

fn join_dockerfile_lines(content: &str) -> Vec<String> {
    let mut logical = Vec::new();
    let mut buf = String::new();
    for line in content.lines() {
        let trimmed = line.trim_start_matches('\u{feff}').trim_end();
        let start = trimmed.trim_start();
        if buf.is_empty() && (start.is_empty() || start.starts_with('#')) {
            continue;
        }
        if !buf.is_empty() && start.starts_with('#') {
            continue;
        }
        if let Some(without_slash) = trimmed.strip_suffix('\\') {
            buf.push_str(without_slash.trim_end());
            buf.push(' ');
        } else {
            buf.push_str(trimmed);
            logical.push(std::mem::take(&mut buf));
        }
    }
    if !buf.trim().is_empty() {
        logical.push(buf);
    }
    logical
}

fn tokenize_dockerfile_assignments(rest: &str) -> Vec<(String, Option<String>)> {
    let mut pairs = Vec::new();
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let key_start = i;
        while i < chars.len() && chars[i] != '=' && !chars[i].is_whitespace() {
            i += 1;
        }
        let key: String = chars[key_start..i].iter().collect();
        if i < chars.len() && chars[i] == '=' {
            i += 1;
            let mut val = String::new();
            if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                let quote = chars[i];
                i += 1;
                while i < chars.len() && chars[i] != quote {
                    if quote == '"' && chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    val.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() {
                    i += 1;
                }
            } else {
                while i < chars.len() && !chars[i].is_whitespace() {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    val.push(chars[i]);
                    i += 1;
                }
            }
            if is_valid_key(&key) {
                pairs.push((key, Some(val)));
            }
        } else if is_valid_key(&key) {
            pairs.push((key, None));
        }
    }
    pairs
}

fn collect_dockerfile_vars(content: &str, drafts: &mut BTreeMap<String, SuggestionDraft>) {
    for line in join_dockerfile_lines(content) {
        let trimmed = line.trim();
        let Some((instr, rest)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim();
        if rest.is_empty() {
            continue;
        }
        if instr.eq_ignore_ascii_case("ARG") {
            let (key, default_val) = match rest.split_once('=') {
                Some((k, v)) => (k.trim(), Some(parse_env_value(v))),
                None => (rest, None),
            };
            if !is_valid_key(key) {
                continue;
            }
            let draft = drafts.entry(key.to_owned()).or_default();
            draft.add_source("dockerfile");
            draft.from_dockerfile_arg = true;
            if let Some(val) = default_val {
                draft.has_default = true;
                if !val.is_empty() && !val.contains('$') {
                    record_candidate_value(draft, key, &val, 1);
                }
            }
        } else if instr.eq_ignore_ascii_case("ENV") {
            if rest.contains('=') {
                for (key, val) in tokenize_dockerfile_assignments(rest) {
                    let draft = drafts.entry(key.clone()).or_default();
                    draft.add_source("dockerfile");
                    if let Some(v) = val {
                        draft.has_default = true;
                        if !v.is_empty() && !v.contains('$') {
                            record_candidate_value(draft, &key, &v, 1);
                        }
                    }
                }
            } else if let Some((key, val)) = rest.split_once(char::is_whitespace) {
                let key = key.trim();
                let val = parse_env_value(val);
                if !is_valid_key(key) {
                    continue;
                }
                let draft = drafts.entry(key.to_owned()).or_default();
                draft.add_source("dockerfile");
                draft.has_default = true;
                if !val.is_empty() && !val.contains('$') {
                    record_candidate_value(draft, key, &val, 1);
                }
            }
        }
    }
}

fn primary_app_url(routes: &[RouteRecord]) -> Option<String> {
    let route = routes
        .iter()
        .find(|r| {
            matches!(r.exposure_mode, RouteExposureMode::Domain) && !r.host.trim().is_empty()
        })
        .or_else(|| routes.iter().find(|r| !r.host.trim().is_empty()))?;
    let host = route.host.trim();
    let scheme = if route.auto_https || matches!(route.exposure_mode, RouteExposureMode::Domain) {
        "https"
    } else {
        "http"
    };
    let path = route.path_prefix.trim();
    if path.is_empty() || path == "/" {
        Some(format!("{scheme}://{host}"))
    } else {
        let normalized = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Some(format!("{scheme}://{host}{}", normalized.trim_end_matches('/')))
    }
}

fn apply_platform_suggestions(
    app: &ApplicationRecord,
    routes: &[RouteRecord],
    drafts: &mut BTreeMap<String, SuggestionDraft>,
) {
    let app_url = primary_app_url(routes);

    for (key, draft) in drafts.iter_mut() {
        match key.as_str() {
            "NODE_ENV" => {
                draft.add_source("platform");
                draft.set_value("production".to_owned(), 4);
            }
            "PORT" if app.container_port > 0 => {
                draft.add_source("platform");
                draft.set_value(app.container_port.to_string(), 4);
            }
            "APP_URL" | "NEXT_PUBLIC_APP_URL" | "PUBLIC_URL" | "SITE_URL" => {
                if let Some(url) = &app_url {
                    draft.add_source("platform");
                    draft.set_value(url.clone(), 4);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_compose_references_defaults_and_required_hints() {
        let doc = serde_yaml::from_str(
            r#"
            services:
              web:
                environment:
                  "${IGNORED}": '$${ESCAPED} $SIMPLE ${PORT:-${FALLBACK}} ${LOG_LEVEL:-info} ${API_KEY:?must provide key} ${EMPTY_OPT:-} ${DB_URL:-postgres://user:pass@localhost:5432/app}'
            "#,
        )
        .unwrap();
        let mut drafts = BTreeMap::new();
        collect_compose_references(&doc, &mut drafts);

        assert!(drafts.contains_key("SIMPLE"));
        assert!(!drafts["SIMPLE"].has_default);

        assert!(drafts.contains_key("PORT"));
        assert!(drafts["PORT"].has_default);
        assert_eq!(drafts["PORT"].suggested_value, None);
        assert!(drafts.contains_key("FALLBACK"));

        assert_eq!(drafts["LOG_LEVEL"].suggested_value.as_deref(), Some("info"));
        assert!(drafts["LOG_LEVEL"].has_default);

        assert!(!drafts["API_KEY"].has_default);
        assert_eq!(drafts["API_KEY"].hint.as_deref(), Some("must provide key"));

        assert!(drafts["EMPTY_OPT"].has_default);
        assert_eq!(drafts["EMPTY_OPT"].suggested_value, None);

        // Localhost placeholder DB URL becomes a hint, not a suggested value
        assert_eq!(drafts["DB_URL"].suggested_value, None);
        assert_eq!(
            drafts["DB_URL"].hint.as_deref(),
            Some("postgres://user:pass@localhost:5432/app")
        );
    }

    #[test]
    fn parses_env_template_values_and_filters_placeholders() {
        let content = "\
export NODE_ENV = \"production\" # inline comment
API_KEY=your-api-key-here
JWT_SECRET=changeme
LOG_FORMAT=json
# COMMENT=example
INVALID-NAME=example
EMPTY=
";
        let mut drafts = BTreeMap::new();
        collect_env_template_vars(content, ".env.example", &mut drafts);

        assert_eq!(
            drafts["NODE_ENV"].suggested_value.as_deref(),
            Some("production")
        );
        assert_eq!(drafts["API_KEY"].suggested_value, None);
        assert_eq!(drafts["API_KEY"].hint.as_deref(), Some("your-api-key-here"));
        assert_eq!(drafts["JWT_SECRET"].suggested_value, None);
        assert_eq!(drafts["JWT_SECRET"].hint.as_deref(), Some("changeme"));
        assert_eq!(drafts["LOG_FORMAT"].suggested_value.as_deref(), Some("json"));
        assert!(!drafts.contains_key("COMMENT"));
        assert!(!drafts.contains_key("INVALID-NAME"));
        assert!(drafts.contains_key("EMPTY"));
    }

    #[test]
    fn parses_dockerfile_env_and_arg_instructions() {
        let content = r#"
FROM node:22-alpine
ARG NEXT_PUBLIC_API_URL
ARG APP_VERSION=1.0.0
ENV NODE_ENV=production \
    HOST="0.0.0.0" \
    DERIVED=$HOST
ENV LEGACY_FLAG enabled
"#;
        let mut drafts = BTreeMap::new();
        collect_dockerfile_vars(content, &mut drafts);

        assert!(drafts["NEXT_PUBLIC_API_URL"].from_dockerfile_arg);
        assert!(!drafts["NEXT_PUBLIC_API_URL"].has_default);

        assert!(drafts["APP_VERSION"].from_dockerfile_arg);
        assert!(drafts["APP_VERSION"].has_default);
        assert_eq!(drafts["APP_VERSION"].suggested_value.as_deref(), Some("1.0.0"));

        assert_eq!(drafts["HOST"].suggested_value.as_deref(), Some("0.0.0.0"));
        assert!(drafts["HOST"].has_default);
        assert_eq!(drafts["DERIVED"].suggested_value, None);
        assert_eq!(
            drafts["LEGACY_FLAG"].suggested_value.as_deref(),
            Some("enabled")
        );
    }

    #[test]
    fn classifies_secret_and_build_time_keys() {
        assert!(is_secret_key("JWT_SECRET"));
        assert!(is_secret_key("POSTGRES_PASSWORD"));
        assert!(is_secret_key("DATABASE_URL"));
        assert!(is_secret_key("STRIPE_API_KEY"));
        assert!(!is_secret_key("PORT"));
        assert!(!is_secret_key("NEXT_PUBLIC_API_KEY"));
        assert!(is_build_time_key("NEXT_PUBLIC_API_KEY", false));
        assert!(is_build_time_key("VITE_API_URL", false));
        assert!(is_build_time_key("CUSTOM_ARG", true));
        assert!(!is_build_time_key("PORT", false));
    }

    #[test]
    fn computes_parent_dir_safely() {
        assert_eq!(parent_dir("docker-compose.yml"), None);
        assert_eq!(parent_dir("./docker-compose.yml"), None);
        assert_eq!(
            parent_dir("deploy/prod/docker-compose.yml").as_deref(),
            Some("deploy/prod")
        );
    }
}
