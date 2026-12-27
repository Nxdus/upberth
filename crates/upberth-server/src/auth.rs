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

        if token.starts_with("ub_oauth_") {
            return match crate::oauth::authenticate_oauth_token(state, &token_hash).await {
                Ok(Some((session, _grant_id))) => Ok(AuthUser(session)),
                Ok(None) => Err((
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({ "error": "invalid, expired, or revoked OAuth token" })),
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
    #[serde(default)]
    pub requires_2fa: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mfa_token: Option<String>,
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
            requires_2fa: false,
            mfa_token: None,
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
                requires_2fa: false,
                mfa_token: None,
            }));
        }
    }

    Ok(Json(AuthMeResponse {
        initialized: true,
        user: None,
        workspace: None,
        onboarding_completed: false,
        requires_2fa: false,
        mfa_token: None,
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
            requires_2fa: false,
            mfa_token: None,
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

    let (_, totp_enabled) = state
        .repo
        .get_user_totp(record.user.id)
        .await
        .map_err(internal_err)?;

    if totp_enabled {
        let mfa_token = generate_token("ub_mfa");
        state
            .repo
            .create_mfa_challenge(
                record.user.id,
                record.workspace.id,
                &sha256_hex(&mfa_token),
                5,
            )
            .await
            .map_err(internal_err)?;
        return Ok((
            jar,
            Json(AuthMeResponse {
                initialized: true,
                user: None,
                workspace: None,
                onboarding_completed: false,
                requires_2fa: true,
                mfa_token: Some(mfa_token),
            }),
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
            requires_2fa: false,
            mfa_token: None,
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

fn bad_req(err: impl Into<String>) -> (StatusCode, Json<serde_json::Value>) {
    (StatusCode::BAD_REQUEST, Json(serde_json::json!({ "error": err.into() })))
}

fn unauthorized(err: impl Into<String>) -> (StatusCode, Json<serde_json::Value>) {
    (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": err.into() })))
}

fn totp_aad(user_id: uuid::Uuid) -> String {
    format!("{user_id}:totp_secret")
}

fn now_unix_secs() -> u64 {
    chrono::Utc::now().timestamp().max(0) as u64
}

async fn verify_user_second_factor(
    state: &AppState,
    user_id: uuid::Uuid,
    code: &str,
) -> Result<bool, String> {
    let (Some(secret_enc), true) = state.repo.get_user_totp(user_id).await? else {
        return Ok(false);
    };
    let secret = state
        .secrets
        .decrypt(&secret_enc.ciphertext, &secret_enc.nonce, &totp_aad(user_id))?;
    if crate::totp::verify_totp_code(&secret, code, now_unix_secs()) {
        return Ok(true);
    }
    let normalized = crate::totp::normalize_recovery_code(code);
    if normalized.len() == 10 {
        let code_hash = sha256_hex(&format!("{user_id}:{normalized}"));
        return state.repo.consume_recovery_code(user_id, &code_hash).await;
    }
    Ok(false)
}

#[derive(Debug, Serialize)]
pub struct TwoFactorStatusResponse {
    pub enabled: bool,
    pub recovery_codes_remaining: usize,
}

pub async fn two_factor_status(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<TwoFactorStatusResponse>, (StatusCode, Json<serde_json::Value>)> {
    let (_, enabled) = state
        .repo
        .get_user_totp(sess.user.id)
        .await
        .map_err(internal_err)?;
    let recovery_codes_remaining = if enabled {
        state
            .repo
            .count_unused_recovery_codes(sess.user.id)
            .await
            .map_err(internal_err)?
    } else {
        0
    };
    Ok(Json(TwoFactorStatusResponse {
        enabled,
        recovery_codes_remaining,
    }))
}

#[derive(Debug, Serialize)]
pub struct TwoFactorSetupResponse {
    pub secret: String,
    pub otpauth_uri: String,
}

pub async fn two_factor_setup(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<TwoFactorSetupResponse>, (StatusCode, Json<serde_json::Value>)> {
    let (_, already_enabled) = state
        .repo
        .get_user_totp(sess.user.id)
        .await
        .map_err(internal_err)?;
    if already_enabled {
        return Err(bad_req("Two-factor authentication is already enabled."));
    }
    let secret = crate::totp::generate_secret_base32();
    let (ciphertext, nonce) = state
        .secrets
        .encrypt(&secret, &totp_aad(sess.user.id))
        .map_err(internal_err)?;
    let enc = crate::models::EncryptedSecret { ciphertext, nonce };
    state
        .repo
        .set_user_totp(sess.user.id, Some(&enc), false)
        .await
        .map_err(internal_err)?;
    let otpauth_uri = crate::totp::build_otpauth_uri("Upberth", &sess.user.email, &secret);
    Ok(Json(TwoFactorSetupResponse {
        secret,
        otpauth_uri,
    }))
}

#[derive(Debug, Deserialize)]
pub struct TwoFactorCodeRequest {
    pub code: String,
}

#[derive(Debug, Serialize)]
pub struct TwoFactorEnableResponse {
    pub enabled: bool,
    pub recovery_codes: Vec<String>,
}

pub async fn two_factor_enable(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<TwoFactorCodeRequest>,
) -> Result<Json<TwoFactorEnableResponse>, (StatusCode, Json<serde_json::Value>)> {
    let (Some(secret_enc), _) = state
        .repo
        .get_user_totp(sess.user.id)
        .await
        .map_err(internal_err)?
    else {
        return Err(bad_req("Start 2FA setup before verifying a code."));
    };
    let secret = state
        .secrets
        .decrypt(
            &secret_enc.ciphertext,
            &secret_enc.nonce,
            &totp_aad(sess.user.id),
        )
        .map_err(internal_err)?;
    if !crate::totp::verify_totp_code(&secret, &body.code, now_unix_secs()) {
        return Err(bad_req("Invalid 6-digit verification code."));
    }

    let codes = crate::totp::generate_recovery_codes(8);
    let hashes: Vec<String> = codes
        .iter()
        .map(|c| sha256_hex(&format!("{}:{}", sess.user.id, crate::totp::normalize_recovery_code(c))))
        .collect();
    state
        .repo
        .replace_recovery_codes(sess.user.id, &hashes)
        .await
        .map_err(internal_err)?;
    state
        .repo
        .set_user_totp(sess.user.id, Some(&secret_enc), true)
        .await
        .map_err(internal_err)?;
    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "auth.2fa_enabled",
            "user",
            sess.user.id.to_string(),
            serde_json::json!({}),
        )
        .await;

    Ok(Json(TwoFactorEnableResponse {
        enabled: true,
        recovery_codes: codes,
    }))
}

#[derive(Debug, Deserialize)]
pub struct TwoFactorDisableRequest {
    pub password: String,
    pub code: String,
}

pub async fn two_factor_disable(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<TwoFactorDisableRequest>,
) -> Result<StatusCode, (StatusCode, Json<serde_json::Value>)> {
    let record = state
        .repo
        .find_user_by_email(&sess.user.email)
        .await
        .map_err(internal_err)?
        .ok_or_else(|| unauthorized("User not found."))?;
    if !verify_password(&body.password, &record.password_hash) {
        return Err(unauthorized("Incorrect password."));
    }
    let ok = verify_user_second_factor(&state, sess.user.id, &body.code)
        .await
        .map_err(internal_err)?;
    if !ok {
        return Err(bad_req("Invalid TOTP or recovery code."));
    }
    state
        .repo
        .set_user_totp(sess.user.id, None, false)
        .await
        .map_err(internal_err)?;
    state
        .repo
        .replace_recovery_codes(sess.user.id, &[])
        .await
        .map_err(internal_err)?;
    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "auth.2fa_disabled",
            "user",
            sess.user.id.to_string(),
            serde_json::json!({}),
        )
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct LoginTwoFactorRequest {
    pub mfa_token: String,
    pub code: String,
}

pub async fn login_two_factor(
    jar: CookieJar,
    State(state): State<AppState>,
    Json(body): Json<LoginTwoFactorRequest>,
) -> Result<(CookieJar, Json<AuthMeResponse>), (StatusCode, Json<serde_json::Value>)> {
    let challenge_hash = sha256_hex(body.mfa_token.trim());
    let Some((user_id, workspace_id)) = state
        .repo
        .peek_mfa_challenge(&challenge_hash)
        .await
        .map_err(internal_err)?
    else {
        return Err(unauthorized("Invalid or expired 2FA challenge."));
    };

    let ok = verify_user_second_factor(&state, user_id, &body.code)
        .await
        .map_err(internal_err)?;
    if !ok {
        return Err(unauthorized("Invalid verification or recovery code."));
    }

    let _ = state.repo.delete_mfa_challenge(&challenge_hash).await;
    let sess = state
        .repo
        .get_user_session_by_id(user_id, workspace_id)
        .await
        .map_err(internal_err)?
        .ok_or_else(|| unauthorized("Account not found."))?;
    let onboarding_completed = state
        .team
        .onboarding_completed(sess.workspace.id)
        .await
        .map_err(internal_err)?;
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
            onboarding_completed,
            requires_2fa: false,
            mfa_token: None,
        }),
    ))
}

#[derive(Debug, Deserialize)]
pub struct ForgotPasswordRequest {
    pub email: String,
}

pub async fn forgot_password(
    State(state): State<AppState>,
    Json(body): Json<ForgotPasswordRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    let email = body.email.trim();
    if !email.contains('@') {
        return Err(bad_req("Provide a valid email address."));
    }

    // Always return generic OK to prevent account enumeration.
    if let Ok(Some(record)) = state.repo.find_user_by_email(email).await {
        let raw_token = generate_token("ub_rst");
        if state
            .repo
            .create_password_reset_token(record.user.id, &sha256_hex(&raw_token), 30)
            .await
            .is_ok()
        {
            let reset_url = format!(
                "{}/?reset={}",
                state.config.public_url.trim_end_matches('/'),
                raw_token
            );
            let body_text = format!(
                "We received a request to reset your Upberth password.\n\nReset link (expires in 30 minutes):\n{}\n\nIf you did not request this, you can safely ignore this email.\n",
                reset_url
            );
            let _ = crate::mailer::send_email(
                state.config.smtp.as_ref(),
                &record.user.email,
                "Reset your Upberth password",
                &body_text,
            )
            .await;
        }
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "smtp_configured": state.config.smtp.is_some(),
        "message": "If an account exists for that email, a reset link has been sent."
    })))
}

#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    pub token: String,
    pub new_password: String,
}

pub async fn reset_password(
    State(state): State<AppState>,
    Json(body): Json<ResetPasswordRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    if body.new_password.len() < 8 {
        return Err(bad_req("Password must be at least 8 characters."));
    }
    let Some(user_id) = state
        .repo
        .consume_password_reset_token(&sha256_hex(body.token.trim()))
        .await
        .map_err(internal_err)?
    else {
        return Err(bad_req("Invalid or expired password reset token."));
    };
    let password_hash = hash_password(&body.new_password).map_err(internal_err)?;
    state
        .repo
        .update_user_password(user_id, &password_hash)
        .await
        .map_err(internal_err)?;
    let _ = state.repo.delete_user_sessions(user_id).await;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_router, config::ServerConfig, repo::Repository};
    use axum::{
        body::Body,
        http::{header, Method, Request},
    };
    use tower::ServiceExt;

    #[tokio::test]
    async fn totp_2fa_and_password_reset_flows_work() {
        let state = AppState::new(ServerConfig::test_default(), Repository::in_memory());
        let app = build_router(state.clone());

        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"sec@upberth.dev","display_name":"Sec","password":"password123","workspace_name":"Sec"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(setup_res.status(), StatusCode::OK);
        let cookie = setup_res
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // Start 2FA setup
        let two_setup = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/2fa/setup")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(two_setup.status(), StatusCode::OK);
        let ts: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(two_setup.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let secret = ts["secret"].as_str().unwrap();
        let code = crate::totp::totp_at(secret, now_unix_secs()).unwrap();

        // Enable 2FA
        let enable_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/2fa/enable")
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(r#"{{"code":"{code}"}}"#)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(enable_res.status(), StatusCode::OK);
        let en: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(enable_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let recovery_code = en["recovery_codes"][0].as_str().unwrap().to_string();

        // Password login now requires 2FA
        let login_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/login")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"sec@upberth.dev","password":"password123"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login_res.status(), StatusCode::OK);
        let lr: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(login_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(lr["requires_2fa"], true);
        let mfa_token = lr["mfa_token"].as_str().unwrap();

        // Verify with one-time recovery code
        let verify_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/login/2fa")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"mfa_token":"{mfa_token}","code":"{recovery_code}"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(verify_res.status(), StatusCode::OK);
        assert!(verify_res.headers().get(header::SET_COOKIE).is_some());

        // Password reset revokes existing sessions and updates password
        let user = state.repo.find_user_by_email("sec@upberth.dev").await.unwrap().unwrap();
        let rst_token = generate_token("ub_rst");
        state
            .repo
            .create_password_reset_token(user.user.id, &sha256_hex(&rst_token), 15)
            .await
            .unwrap();
        let rst_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/password/reset")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"token":"{rst_token}","new_password":"new-password-456"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rst_res.status(), StatusCode::OK);

        // Old session cookie is revoked
        let me_res = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/auth/me")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let me: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(me_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(me["user"].is_null());
    }
}
