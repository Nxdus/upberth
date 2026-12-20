use axum::{
    extract::{FromRequestParts, State},
    http::{header::AUTHORIZATION, request::Parts, StatusCode},
    Json,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};

use crate::{
    crypto::{generate_token, hash_password, sha256_hex, verify_password},
    models::{AuthenticatedSession, UserSummary, WorkspaceSummary},
    state::AppState,
};

pub const SESSION_COOKIE_NAME: &str = "upberth_session";

pub struct AuthUser(pub AuthenticatedSession);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = (StatusCode, Json<serde_json::Value>);

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        let raw_token = jar
            .get(SESSION_COOKIE_NAME)
            .map(|c| c.value().to_string())
            .or_else(|| {
                parts
                    .headers
                    .get(AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("Bearer "))
                    .map(String::from)
            });

        let Some(token) = raw_token else {
            return Err((
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "error": "authentication required" })),
            ));
        };

        let token_hash = sha256_hex(&token);
        if token.starts_with("ub_pat_") {
            return match state.team.authenticate_api_key(&token_hash).await {
                Ok(Some(session)) => Ok(AuthUser(session)),
                Ok(None) => Err((
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({ "error": "invalid or revoked API key" })),
                )),
                Err(err) => Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": err })),
                )),
            };
        }

        match state.repo.get_session(&token_hash).await {
            Ok(Some(mut session)) => {
                if let Ok(Some(member_ws)) = state
                    .team
                    .get_membership(session.workspace.id, session.user.id)
                    .await
                {
                    session.workspace = member_ws;
                }
                Ok(AuthUser(session))
            }
            Ok(None) => Err((
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "error": "invalid or expired session" })),
            )),
            Err(err) => Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": err })),
            )),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SetupRequest {
    pub email: String,
    pub display_name: String,
    pub password: String,
    pub workspace_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct AuthMeResponse {
    pub initialized: bool,
    pub user: Option<UserSummary>,
    pub workspace: Option<WorkspaceSummary>,
    pub onboarding_completed: bool,
}

pub async fn auth_me(
    jar: CookieJar,
    State(state): State<AppState>,
) -> Result<Json<AuthMeResponse>, (StatusCode, Json<serde_json::Value>)> {
    let count = state
        .repo
        .count_users()
        .await
        .map_err(internal_err)?;
    if count == 0 {
        return Ok(Json(AuthMeResponse {
            initialized: false,
            user: None,
            workspace: None,
            onboarding_completed: false,
        }));
    }

    if let Some(cookie) = jar.get(SESSION_COOKIE_NAME) {
        let hash = sha256_hex(cookie.value());
        if let Ok(Some(sess)) = state.repo.get_session(&hash).await {
            let onboarding_completed = state
                .team
                .onboarding_completed(sess.workspace.id)
                .await
                .map_err(internal_err)?;
            return Ok(Json(AuthMeResponse {
                initialized: true,
                user: Some(sess.user),
                workspace: Some(sess.workspace),
                onboarding_completed,
            }));
        }
    }

    Ok(Json(AuthMeResponse {
        initialized: true,
        user: None,
        workspace: None,
        onboarding_completed: false,
    }))
}

pub async fn setup(
    jar: CookieJar,
    State(state): State<AppState>,
    Json(body): Json<SetupRequest>,
) -> Result<(CookieJar, Json<AuthMeResponse>), (StatusCode, Json<serde_json::Value>)> {
    if !body.email.contains('@') || body.password.len() < 8 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "Provide a valid email and a password of at least 8 characters."
            })),
        ));
    }

    let password_hash = hash_password(&body.password).map_err(internal_err)?;
    let ws_name = body
        .workspace_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Personal");
    let display_name = if body.display_name.trim().is_empty() {
        body.email.split('@').next().unwrap_or("Admin")
    } else {
        body.display_name.trim()
    };

    let sess = state
        .repo
        .bootstrap_admin_and_workspace(&body.email, display_name, &password_hash, ws_name)
        .await
        .map_err(|err| {
            if err == "already_initialized" {
                (
                    StatusCode::CONFLICT,
                    Json(serde_json::json!({ "error": "Instance is already initialized." })),
                )
            } else {
                internal_err(err)
            }
        })?;

    let raw_token = generate_token("ub_sess");
    state
        .repo
        .create_session(sess.user.id, sess.workspace.id, &sha256_hex(&raw_token), 14)
        .await
        .map_err(internal_err)?;

    let jar = jar.add(build_session_cookie(raw_token, state.config.secure_cookies));
    Ok((
        jar,
        Json(AuthMeResponse {
            initialized: true,
            user: Some(sess.user),
            workspace: Some(sess.workspace),
            onboarding_completed: false,
        }),
    ))
}

pub async fn login(
    jar: CookieJar,
    State(state): State<AppState>,
    Json(body): Json<LoginRequest>,
) -> Result<(CookieJar, Json<AuthMeResponse>), (StatusCode, Json<serde_json::Value>)> {
    let record = state
        .repo
        .find_user_by_email(&body.email)
        .await
        .map_err(internal_err)?;

    let Some(record) = record else {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Invalid email or password." })),
        ));
    };

    if !verify_password(&body.password, &record.password_hash) {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Invalid email or password." })),
        ));
    }

    let onboarding_completed = state
        .team
        .onboarding_completed(record.workspace.id)
        .await
        .map_err(internal_err)?;

    let raw_token = generate_token("ub_sess");
    state
        .repo
        .create_session(
            record.user.id,
            record.workspace.id,
            &sha256_hex(&raw_token),
            14,
        )
        .await
        .map_err(internal_err)?;

    let jar = jar.add(build_session_cookie(raw_token, state.config.secure_cookies));
    Ok((
        jar,
        Json(AuthMeResponse {
            initialized: true,
            user: Some(record.user),
            workspace: Some(record.workspace),
            onboarding_completed,
        }),
    ))
}

pub async fn logout(
    jar: CookieJar,
    State(state): State<AppState>,
) -> Result<(CookieJar, StatusCode), (StatusCode, Json<serde_json::Value>)> {
    if let Some(cookie) = jar.get(SESSION_COOKIE_NAME) {
        let _ = state.repo.delete_session(&sha256_hex(cookie.value())).await;
    }
    let mut removal = Cookie::from(SESSION_COOKIE_NAME);
    removal.set_path("/");
    Ok((jar.remove(removal), StatusCode::NO_CONTENT))
}

fn build_session_cookie(value: String, secure: bool) -> Cookie<'static> {
    let mut cookie = Cookie::new(SESSION_COOKIE_NAME, value);
    cookie.set_path("/");
    cookie.set_http_only(true);
    cookie.set_same_site(SameSite::Lax);
    cookie.set_secure(secure);
    cookie
}

fn internal_err(err: String) -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": err })),
    )
}
