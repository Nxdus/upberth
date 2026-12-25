use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
    Json,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    auth::SESSION_COOKIE_NAME,
    crypto::{generate_token, sha256_hex},
    state::AppState,
};

const OAUTH_STATE_COOKIE: &str = "upberth_oauth_state";
const OAUTH_PKCE_COOKIE: &str = "upberth_oauth_pkce";

#[derive(Debug, Serialize)]
pub struct OidcProviderInfo {
    pub enabled: bool,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct AuthProvidersResponse {
    pub github_sso: bool,
    pub oidc_sso: Option<OidcProviderInfo>,
    pub smtp_configured: bool,
}

pub async fn list_auth_providers(State(state): State<AppState>) -> Json<AuthProvidersResponse> {
    let oidc_sso = state.config.oidc_sso.as_ref().map(|c| OidcProviderInfo {
        enabled: true,
        name: c.display_name.clone(),
    });
    Json(AuthProvidersResponse {
        github_sso: state.config.github_oauth.is_some(),
        oidc_sso,
        smtp_configured: state.config.smtp.is_some(),
    })
}

fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

fn short_cookie(name: &'static str, value: String, secure: bool) -> Cookie<'static> {
    let mut c = Cookie::new(name, value);
    c.set_path("/");
    c.set_http_only(true);
    c.set_same_site(SameSite::Lax);
    c.set_secure(secure);
    c
}

fn clear_cookie(name: &'static str) -> Cookie<'static> {
    let mut c = Cookie::from(name);
    c.set_path("/");
    c
}

fn session_cookie(value: String, secure: bool) -> Cookie<'static> {
    let mut c = Cookie::new(SESSION_COOKIE_NAME, value);
    c.set_path("/");
    c.set_http_only(true);
    c.set_same_site(SameSite::Lax);
    c.set_secure(secure);
    c
}

fn pkce_challenge_s256(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

#[derive(Debug, Deserialize)]
pub struct OAuthCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

pub async fn github_start(
    jar: CookieJar,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let Some(gh) = &state.config.github_oauth else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "GitHub SSO is not configured" })),
        )
            .into_response();
    };
    let oauth_state = generate_token("st");
    let redirect_uri = format!(
        "{}/api/upberth/auth/oauth/github/callback",
        state.config.public_url.trim_end_matches('/')
    );
    let url = format!(
        "https://github.com/login/oauth/authorize?client_id={}&redirect_uri={}&scope=read%3Auser%20user%3Aemail&state={}",
        urlencode(&gh.client_id),
        urlencode(&redirect_uri),
        urlencode(&oauth_state),
    );
    (
        jar.add(short_cookie(
            OAUTH_STATE_COOKIE,
            oauth_state,
            state.config.secure_cookies,
        )),
        Redirect::temporary(&url),
    )
        .into_response()
}

pub async fn github_callback(
    jar: CookieJar,
    Query(q): Query<OAuthCallbackQuery>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let expected_state = jar.get(OAUTH_STATE_COOKIE).map(|c| c.value().to_string());
    let jar = jar.remove(clear_cookie(OAUTH_STATE_COOKIE));
    let Some(gh) = &state.config.github_oauth else {
        return Redirect::temporary("/?auth_error=github_sso_disabled").into_response();
    };
    if q.error.is_some() {
        return Redirect::temporary("/?auth_error=oauth_denied").into_response();
    }
    let (Some(code), Some(got_state), Some(exp_state)) = (q.code, q.state, expected_state) else {
        return Redirect::temporary("/?auth_error=oauth_invalid_callback").into_response();
    };
    if got_state != exp_state {
        return Redirect::temporary("/?auth_error=oauth_state_mismatch").into_response();
    }
    let client = reqwest::Client::new();
    let token_res = client
        .post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .form(&[
            ("client_id", gh.client_id.as_str()),
            ("client_secret", gh.client_secret.as_str()),
            ("code", code.as_str()),
        ])
        .send()
        .await;
    let Ok(token_resp) = token_res else {
        return Redirect::temporary("/?auth_error=github_token_exchange_failed").into_response();
    };
    let Ok(token_json) = token_resp.json::<serde_json::Value>().await else {
        return Redirect::temporary("/?auth_error=github_token_invalid").into_response();
    };
    let Some(access_token) = token_json.get("access_token").and_then(|v| v.as_str()) else {
        return Redirect::temporary("/?auth_error=github_no_access_token").into_response();
    };

    let Ok(user_resp) = client
        .get("https://api.github.com/user")
        .header("User-Agent", "upberth-server")
        .bearer_auth(access_token)
        .send()
        .await
    else {
        return Redirect::temporary("/?auth_error=github_profile_failed").into_response();
    };
    let Ok(user_json) = user_resp.json::<serde_json::Value>().await else {
        return Redirect::temporary("/?auth_error=github_profile_invalid").into_response();
    };
    let subject = user_json
        .get("id")
        .map(|v| v.to_string())
        .unwrap_or_default();
    let display_name = user_json
        .get("name")
        .or_else(|| user_json.get("login"))
        .and_then(|v| v.as_str())
        .unwrap_or("GitHub User");

    let mut verified_email: Option<String> = None;
    if let Ok(emails_resp) = client
        .get("https://api.github.com/user/emails")
        .header("User-Agent", "upberth-server")
        .bearer_auth(access_token)
        .send()
        .await
    {
        if let Ok(list) = emails_resp.json::<Vec<serde_json::Value>>().await {
            verified_email = list
                .iter()
                .find(|e| {
                    e.get("primary").and_then(|v| v.as_bool()) == Some(true)
                        && e.get("verified").and_then(|v| v.as_bool()) == Some(true)
                })
                .or_else(|| {
                    list.iter()
                        .find(|e| e.get("verified").and_then(|v| v.as_bool()) == Some(true))
                })
                .and_then(|e| e.get("email").and_then(|v| v.as_str()))
                .map(str::to_string);
        }
    }

    let Some(email) = verified_email else {
        return Redirect::temporary("/?auth_error=github_email_not_verified").into_response();
    };

    match finalize_sso_login(&state, "github", &subject, &email, display_name).await {
        Ok(raw_session) => (
            jar.add(session_cookie(raw_session, state.config.secure_cookies)),
            Redirect::temporary("/"),
        )
            .into_response(),
        Err(code) => Redirect::temporary(&format!("/?auth_error={code}")).into_response(),
    }
}

pub async fn oidc_start(
    jar: CookieJar,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let Some(oidc) = &state.config.oidc_sso else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "OIDC SSO is not configured" })),
        )
            .into_response();
    };
    let discovery_url = format!(
        "{}/.well-known/openid-configuration",
        oidc.issuer_url.trim_end_matches('/')
    );
    let Ok(resp) = reqwest::Client::new().get(&discovery_url).send().await else {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "error": "Failed reaching OIDC discovery document" })),
        )
            .into_response();
    };
    let Ok(doc) = resp.json::<serde_json::Value>().await else {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "error": "Invalid OIDC discovery JSON" })),
        )
            .into_response();
    };
    let Some(auth_endpoint) = doc.get("authorization_endpoint").and_then(|v| v.as_str()) else {
        return (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "error": "OIDC discovery missing authorization_endpoint" })),
        )
            .into_response();
    };

    let oauth_state = generate_token("st");
    let pkce_verifier = generate_token("pkce");
    let challenge = pkce_challenge_s256(&pkce_verifier);
    let redirect_uri = format!(
        "{}/api/upberth/auth/oauth/oidc/callback",
        state.config.public_url.trim_end_matches('/')
    );
    let url = format!(
        "{auth_endpoint}?response_type=code&client_id={}&redirect_uri={}&scope=openid%20email%20profile&state={}&code_challenge={}&code_challenge_method=S256",
        urlencode(&oidc.client_id),
        urlencode(&redirect_uri),
        urlencode(&oauth_state),
        urlencode(&challenge),
    );
    let jar = jar
        .add(short_cookie(
            OAUTH_STATE_COOKIE,
            oauth_state,
            state.config.secure_cookies,
        ))
        .add(short_cookie(
            OAUTH_PKCE_COOKIE,
            pkce_verifier,
            state.config.secure_cookies,
        ));
    (jar, Redirect::temporary(&url)).into_response()
}

pub async fn oidc_callback(
    jar: CookieJar,
    Query(q): Query<OAuthCallbackQuery>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let expected_state = jar.get(OAUTH_STATE_COOKIE).map(|c| c.value().to_string());
    let pkce_verifier = jar.get(OAUTH_PKCE_COOKIE).map(|c| c.value().to_string());
    let jar = jar
        .remove(clear_cookie(OAUTH_STATE_COOKIE))
        .remove(clear_cookie(OAUTH_PKCE_COOKIE));

    let Some(oidc) = &state.config.oidc_sso else {
        return Redirect::temporary("/?auth_error=oidc_disabled").into_response();
    };
    if q.error.is_some() {
        return Redirect::temporary("/?auth_error=oauth_denied").into_response();
    }
    let (Some(code), Some(got_state), Some(exp_state), Some(verifier)) =
        (q.code, q.state, expected_state, pkce_verifier)
    else {
        return Redirect::temporary("/?auth_error=oauth_invalid_callback").into_response();
    };
    if got_state != exp_state {
        return Redirect::temporary("/?auth_error=oauth_state_mismatch").into_response();
    }

    let client = reqwest::Client::new();
    let discovery_url = format!(
        "{}/.well-known/openid-configuration",
        oidc.issuer_url.trim_end_matches('/')
    );
    let Ok(disc_resp) = client.get(&discovery_url).send().await else {
        return Redirect::temporary("/?auth_error=oidc_discovery_failed").into_response();
    };
    let Ok(doc) = disc_resp.json::<serde_json::Value>().await else {
        return Redirect::temporary("/?auth_error=oidc_discovery_invalid").into_response();
    };
    let (Some(token_ep), Some(userinfo_ep)) = (
        doc.get("token_endpoint").and_then(|v| v.as_str()),
        doc.get("userinfo_endpoint").and_then(|v| v.as_str()),
    ) else {
        return Redirect::temporary("/?auth_error=oidc_endpoints_missing").into_response();
    };
    let redirect_uri = format!(
        "{}/api/upberth/auth/oauth/oidc/callback",
        state.config.public_url.trim_end_matches('/')
    );

    let Ok(token_resp) = client
        .post(token_ep)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("client_id", oidc.client_id.as_str()),
            ("client_secret", oidc.client_secret.as_str()),
            ("code_verifier", verifier.as_str()),
        ])
        .send()
        .await
    else {
        return Redirect::temporary("/?auth_error=oidc_token_failed").into_response();
    };
    let Ok(token_json) = token_resp.json::<serde_json::Value>().await else {
        return Redirect::temporary("/?auth_error=oidc_token_invalid").into_response();
    };
    let Some(access_token) = token_json.get("access_token").and_then(|v| v.as_str()) else {
        return Redirect::temporary("/?auth_error=oidc_no_access_token").into_response();
    };

    let Ok(ui_resp) = client
        .get(userinfo_ep)
        .bearer_auth(access_token)
        .send()
        .await
    else {
        return Redirect::temporary("/?auth_error=oidc_userinfo_failed").into_response();
    };
    let Ok(ui) = ui_resp.json::<serde_json::Value>().await else {
        return Redirect::temporary("/?auth_error=oidc_userinfo_invalid").into_response();
    };
    let verified = ui
        .get("email_verified")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let Some(email) = ui.get("email").and_then(|v| v.as_str()).filter(|_| verified) else {
        return Redirect::temporary("/?auth_error=oidc_email_not_verified").into_response();
    };
    let subject = ui.get("sub").and_then(|v| v.as_str()).unwrap_or("");
    let display_name = ui
        .get("name")
        .or_else(|| ui.get("preferred_username"))
        .and_then(|v| v.as_str())
        .unwrap_or(email);

    match finalize_sso_login(&state, "oidc", subject, email, display_name).await {
        Ok(raw_session) => (
            jar.add(session_cookie(raw_session, state.config.secure_cookies)),
            Redirect::temporary("/"),
        )
            .into_response(),
        Err(code) => Redirect::temporary(&format!("/?auth_error={code}")).into_response(),
    }
}

async fn finalize_sso_login(
    state: &AppState,
    provider: &str,
    subject: &str,
    email: &str,
    display_name: &str,
) -> Result<String, &'static str> {
    let existing = state
        .repo
        .find_user_by_email(email)
        .await
        .map_err(|_| "sso_lookup_failed")?;

    let (user_id, workspace_id) = match existing {
        Some(record) => {
            let _ = state
                .repo
                .bind_user_oauth(record.user.id, provider, subject)
                .await;
            (record.user.id, record.workspace.id)
        }
        None => {
            if !state.config.allow_sso_signup {
                return Err("sso_user_not_found");
            }
            let created = state
                .repo
                .create_sso_user(email, display_name, provider, subject)
                .await
                .map_err(|_| "sso_signup_failed")?;
            (created.user.id, created.workspace.id)
        }
    };

    let raw_token = generate_token("ub_sess");
    state
        .repo
        .create_session(user_id, workspace_id, &sha256_hex(&raw_token), 14)
        .await
        .map_err(|_| "sso_session_failed")?;
    Ok(raw_token)
}
