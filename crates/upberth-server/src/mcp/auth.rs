use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use uuid::Uuid;

use crate::{crypto::sha256_hex, models::AuthenticatedSession, state::AppState};

#[derive(Debug, Clone)]
pub struct McpAuthContext {
    pub raw_token: String,
    pub session: AuthenticatedSession,
    /// Present only when authenticated via OAuth 2.1 (`ub_oauth_*`), enabling workspace switching.
    pub oauth_grant_id: Option<Uuid>,
}

fn unauthorized_response(state: &AppState, message: &str) -> Response {
    let public_url = state.config.public_url.trim_end_matches('/');
    let www_auth = format!(
        "Bearer resource_metadata=\"{public_url}/.well-known/oauth-protected-resource\""
    );
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, www_auth)],
        Json(json!({ "error": message })),
    )
        .into_response()
}

pub async fn require_mcp_auth(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(token) = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(String::from)
    else {
        return unauthorized_response(
            &state,
            "Authentication required. Supply Authorization: Bearer ub_pat_... or complete OAuth 2.1.",
        );
    };

    let token_hash = sha256_hex(&token);
    let resolved = if token.starts_with("ub_pat_") {
        match state.team.authenticate_api_key(&token_hash).await {
            Ok(Some(session)) => Some((session, None)),
            Ok(None) => None,
            Err(err) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": err })),
                )
                    .into_response();
            }
        }
    } else if token.starts_with("ub_oauth_") {
        match crate::oauth::authenticate_oauth_token(&state, &token_hash).await {
            Ok(Some((session, grant_id))) => Some((session, Some(grant_id))),
            Ok(None) => None,
            Err(err) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": err })),
                )
                    .into_response();
            }
        }
    } else {
        None
    };

    let Some((session, oauth_grant_id)) = resolved else {
        return unauthorized_response(&state, "Invalid, expired, or revoked MCP bearer token.");
    };

    req.extensions_mut().insert(McpAuthContext {
        raw_token: token,
        session,
        oauth_grant_id,
    });
    next.run(req).await
}
