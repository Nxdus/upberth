use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Json,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};
use upberth_protocol::PROTOCOL_VERSION;
use uuid::Uuid;

use crate::{
    auth::{AuthMeResponse, AuthUser, SESSION_COOKIE_NAME},
    crypto::{generate_token, hash_password, sha256_hex},
    models::{AuthenticatedSession, WorkspaceSummary},
    state::AppState,
    team_store::{
        is_valid_role, role_rank, ApiKeyPublic, AuditLogRecord, InvitationRecord,
        WorkspaceMemberRecord,
    },
};

type ApiErr = (StatusCode, Json<serde_json::Value>);

fn err_json(status: StatusCode, msg: impl Into<String>) -> ApiErr {
    (status, Json(serde_json::json!({ "error": msg.into() })))
}

pub fn require_min_role(sess: &AuthenticatedSession, min_role: &str) -> Result<(), ApiErr> {
    if role_rank(&sess.workspace.role) < role_rank(min_role) {
        return Err(err_json(
            StatusCode::FORBIDDEN,
            format!(
                "Insufficient workspace permissions (requires at least `{min_role}`)"
            ),
        ));
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct WorkspacesResponse {
    pub workspaces: Vec<WorkspaceSummary>,
    pub active_workspace_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct CreateWorkspaceRequest {
    pub name: String,
}

pub async fn list_workspaces(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<WorkspacesResponse>, ApiErr> {
    state
        .team
        .ensure_memory_membership(&sess.workspace, &sess.user)
        .await;
    let workspaces = state
        .team
        .list_user_workspaces(sess.user.id, &sess.workspace)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(Json(WorkspacesResponse {
        workspaces,
        active_workspace_id: sess.workspace.id,
    }))
}

pub async fn create_workspace(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateWorkspaceRequest>,
) -> Result<(StatusCode, Json<WorkspaceSummary>), ApiErr> {
    if body.name.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "Workspace name is required"));
    }
    state
        .team
        .ensure_memory_membership(&sess.workspace, &sess.user)
        .await;

    let created = state
        .team
        .create_workspace(&sess.user, body.name.trim())
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state.repo.register_memory_workspace(&created).await;

    state
        .record_audit(
            created.id,
            Some(sess.user.id),
            "workspace.created",
            "workspace",
            created.id.to_string(),
            serde_json::json!({ "name": created.name }),
        )
        .await;

    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn switch_workspace(
    jar: CookieJar,
    AuthUser(sess): AuthUser,
    Path(target_workspace_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<AuthMeResponse>, ApiErr> {
    state
        .team
        .ensure_memory_membership(&sess.workspace, &sess.user)
        .await;

    let target_ws = state
        .team
        .get_membership(target_workspace_id, sess.user.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_json(StatusCode::FORBIDDEN, "You are not a member of that workspace"))?;

    let onboarding_completed = state
        .team
        .onboarding_completed(target_workspace_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Some(cookie) = jar.get(SESSION_COOKIE_NAME) {
        let token_hash = sha256_hex(cookie.value());
        state
            .repo
            .update_session_workspace(&token_hash, target_workspace_id)
            .await
            .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    }

    Ok(Json(AuthMeResponse {
        initialized: true,
        user: Some(sess.user),
        workspace: Some(target_ws),
        onboarding_completed,
        requires_2fa: false,
        mfa_token: None,
    }))
}

pub async fn complete_workspace_onboarding(
    AuthUser(sess): AuthUser,
    Path(workspace_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    if workspace_id != sess.workspace.id {
        return Err(err_json(StatusCode::FORBIDDEN, "Switch to that workspace first"));
    }
    require_min_role(&sess, "admin")?;
    state
        .team
        .complete_onboarding(workspace_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
pub struct MembersResponse {
    pub members: Vec<WorkspaceMemberRecord>,
}

pub async fn list_members(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<MembersResponse>, ApiErr> {
    state
        .team
        .ensure_memory_membership(&sess.workspace, &sess.user)
        .await;
    let members = state
        .team
        .list_members(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(MembersResponse { members }))
}

#[derive(Debug, Deserialize)]
pub struct UpdateMemberRoleRequest {
    pub role: String,
}

pub async fn update_member_role(
    AuthUser(sess): AuthUser,
    Path(target_user_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateMemberRoleRequest>,
) -> Result<StatusCode, ApiErr> {
    require_min_role(&sess, "admin")?;
    if !is_valid_role(&body.role) {
        return Err(err_json(StatusCode::BAD_REQUEST, "Invalid role"));
    }
    if body.role == "owner" {
        require_min_role(&sess, "owner")?;
    }

    let updated = state
        .team
        .update_member_role(sess.workspace.id, target_user_id, &body.role)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !updated {
        return Err(err_json(StatusCode::NOT_FOUND, "Member not found"));
    }

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "member.role_updated",
            "user",
            target_user_id.to_string(),
            serde_json::json!({ "role": body.role }),
        )
        .await;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_member(
    AuthUser(sess): AuthUser,
    Path(target_user_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    require_min_role(&sess, "admin")?;
    let removed = state
        .team
        .remove_member(sess.workspace.id, target_user_id)
        .await
        .map_err(|err| {
            if err == "cannot_remove_last_owner" {
                err_json(StatusCode::BAD_REQUEST, "Cannot remove the last workspace owner")
            } else {
                err_json(StatusCode::INTERNAL_SERVER_ERROR, err)
            }
        })?;
    if !removed {
        return Err(err_json(StatusCode::NOT_FOUND, "Member not found"));
    }

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "member.removed",
            "user",
            target_user_id.to_string(),
            serde_json::json!({}),
        )
        .await;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize)]
pub struct InvitationsResponse {
    pub invitations: Vec<InvitationRecord>,
}

#[derive(Debug, Deserialize)]
pub struct CreateInvitationRequest {
    pub email: String,
    pub role: String,
}

#[derive(Debug, Serialize)]
pub struct CreateInvitationResponse {
    pub invitation: InvitationRecord,
    pub token: String,
    pub email_sent: bool,
    pub invite_url: String,
}

pub async fn list_invitations(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<InvitationsResponse>, ApiErr> {
    require_min_role(&sess, "admin")?;
    let invitations = state
        .team
        .list_invitations(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(InvitationsResponse { invitations }))
}

pub async fn create_invitation(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateInvitationRequest>,
) -> Result<(StatusCode, Json<CreateInvitationResponse>), ApiErr> {
    require_min_role(&sess, "admin")?;
    if !body.email.contains('@') || !is_valid_role(&body.role) {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Provide a valid email and role (owner, admin, developer, viewer)",
        ));
    }

    state
        .team
        .ensure_memory_membership(&sess.workspace, &sess.user)
        .await;

    let raw_token = generate_token("ub_inv");
    let invitation = state
        .team
        .create_invitation(
            sess.workspace.id,
            sess.user.id,
            &body.email,
            &body.role,
            &sha256_hex(&raw_token),
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let invite_url = format!(
        "{}/?invite={}",
        state.config.public_url.trim_end_matches('/'),
        raw_token
    );
    let email_body = format!(
        "You have been invited to join the {} workspace on Upberth as {}.\n\nAccept your invitation:\n{}\n\nOr paste this token on the sign-in screen:\n{}\n",
        sess.workspace.name, invitation.role, invite_url, raw_token
    );
    let email_sent = crate::mailer::send_email(
        state.config.smtp.as_ref(),
        &invitation.email,
        &format!("Invitation to {} on Upberth", sess.workspace.name),
        &email_body,
    )
    .await
    .unwrap_or(false);

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "invitation.created",
            "invitation",
            invitation.id.to_string(),
            serde_json::json!({
                "email": invitation.email,
                "role": invitation.role,
                "email_sent": email_sent,
            }),
        )
        .await;

    Ok((
        StatusCode::CREATED,
        Json(CreateInvitationResponse {
            invitation,
            token: raw_token,
            email_sent,
            invite_url,
        }),
    ))
}

#[derive(Debug, Deserialize)]
pub struct AcceptInvitationRequest {
    pub token: String,
    pub display_name: String,
    pub password: String,
}

pub async fn accept_invitation(
    jar: CookieJar,
    State(state): State<AppState>,
    Json(body): Json<AcceptInvitationRequest>,
) -> Result<(CookieJar, Json<AuthMeResponse>), ApiErr> {
    if body.password.len() < 8 {
        return Err(err_json(
            StatusCode::BAD_REQUEST,
            "Password must be at least 8 characters",
        ));
    }
    let password_hash = hash_password(&body.password)
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let display_name = if body.display_name.trim().is_empty() {
        "Member"
    } else {
        body.display_name.trim()
    };

    let sess = state
        .team
        .accept_invitation(&sha256_hex(&body.token), display_name, &password_hash)
        .await
        .map_err(|err| match err.as_str() {
            "invalid_invitation" | "invitation_already_accepted" | "invitation_expired" => {
                err_json(StatusCode::BAD_REQUEST, err)
            }
            _ => err_json(StatusCode::INTERNAL_SERVER_ERROR, err),
        })?;

    state
        .repo
        .register_memory_invited_user(&sess, &password_hash)
        .await;

    let onboarding_completed = state
        .team
        .onboarding_completed(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let raw_session = generate_token("ub_sess");
    state
        .repo
        .create_session(
            sess.user.id,
            sess.workspace.id,
            &sha256_hex(&raw_session),
            14,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "invitation.accepted",
            "user",
            sess.user.id.to_string(),
            serde_json::json!({ "role": sess.workspace.role }),
        )
        .await;

    let mut cookie = Cookie::new(SESSION_COOKIE_NAME, raw_session);
    cookie.set_path("/");
    cookie.set_http_only(true);
    cookie.set_same_site(SameSite::Lax);
    cookie.set_secure(state.config.secure_cookies);

    Ok((
        jar.add(cookie),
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

#[derive(Debug, Serialize)]
pub struct ApiKeysResponse {
    pub api_keys: Vec<ApiKeyPublic>,
}

#[derive(Debug, Deserialize)]
pub struct CreateApiKeyRequest {
    pub name: String,
    pub role: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CreateApiKeyResponse {
    pub api_key: ApiKeyPublic,
    pub secret: String,
}

pub async fn list_api_keys(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
) -> Result<Json<ApiKeysResponse>, ApiErr> {
    let api_keys = state
        .team
        .list_api_keys(sess.workspace.id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(ApiKeysResponse { api_keys }))
}

pub async fn create_api_key(
    AuthUser(sess): AuthUser,
    State(state): State<AppState>,
    Json(body): Json<CreateApiKeyRequest>,
) -> Result<(StatusCode, Json<CreateApiKeyResponse>), ApiErr> {
    require_min_role(&sess, "developer")?;
    if body.name.trim().is_empty() {
        return Err(err_json(StatusCode::BAD_REQUEST, "API key name is required"));
    }

    let requested_role = body.role.as_deref().unwrap_or(&sess.workspace.role);
    if !is_valid_role(requested_role)
        || role_rank(requested_role) > role_rank(&sess.workspace.role)
    {
        return Err(err_json(
            StatusCode::FORBIDDEN,
            "Cannot mint an API key with higher privileges than your own role",
        ));
    }

    let raw_key = generate_token("ub_pat");
    let prefix = raw_key.chars().take(14).collect::<String>();
    let api_key = state
        .team
        .create_api_key(
            &sess,
            body.name.trim(),
            &prefix,
            &sha256_hex(&raw_key),
            requested_role,
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "api_key.created",
            "api_key",
            api_key.id.to_string(),
            serde_json::json!({ "name": api_key.name, "role": api_key.role }),
        )
        .await;

    Ok((
        StatusCode::CREATED,
        Json(CreateApiKeyResponse {
            api_key,
            secret: raw_key,
        }),
    ))
}

pub async fn revoke_api_key(
    AuthUser(sess): AuthUser,
    Path(key_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiErr> {
    require_min_role(&sess, "admin")?;
    let revoked = state
        .team
        .revoke_api_key(sess.workspace.id, key_id)
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if !revoked {
        return Err(err_json(StatusCode::NOT_FOUND, "API key not found"));
    }

    state
        .record_audit(
            sess.workspace.id,
            Some(sess.user.id),
            "api_key.revoked",
            "api_key",
            key_id.to_string(),
            serde_json::json!({}),
        )
        .await;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct AuditQuery {
    pub action: Option<String>,
    pub limit: Option<usize>,
    pub format: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AuditLogsResponse {
    pub audit_logs: Vec<AuditLogRecord>,
}

pub async fn list_audit_logs(
    AuthUser(sess): AuthUser,
    Query(query): Query<AuditQuery>,
    State(state): State<AppState>,
) -> Result<Json<AuditLogsResponse>, ApiErr> {
    let audit_logs = state
        .team
        .list_audit_logs(
            sess.workspace.id,
            query.action.as_deref().filter(|s| !s.is_empty()),
            query.limit.unwrap_or(100),
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(AuditLogsResponse { audit_logs }))
}

pub async fn export_audit_logs(
    AuthUser(sess): AuthUser,
    Query(query): Query<AuditQuery>,
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiErr> {
    let logs = state
        .team
        .list_audit_logs(
            sess.workspace.id,
            query.action.as_deref().filter(|s| !s.is_empty()),
            query.limit.unwrap_or(500),
        )
        .await
        .map_err(|e| err_json(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if query.format.as_deref() == Some("csv") {
        let mut csv = String::from("created_at,action,target_type,target_id,actor_user_id\n");
        for l in logs {
            let actor = l
                .actor_user_id
                .map(|id| id.to_string())
                .unwrap_or_default();
            csv.push_str(&format!(
                "{},{},{},{},{}\n",
                l.created_at.to_rfc3339(),
                l.action,
                l.target_type,
                l.target_id,
                actor
            ));
        }
        return Ok((
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"upberth-audit-logs.csv\"",
                ),
            ],
            csv,
        )
            .into_response());
    }

    let json = serde_json::to_string_pretty(&logs).unwrap_or_else(|_| "[]".into());
    Ok((
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"upberth-audit-logs.json\"",
            ),
        ],
        json,
    )
        .into_response())
}

pub async fn system_version(
    AuthUser(_sess): AuthUser,
    State(state): State<AppState>,
) -> Json<serde_json::Value> {
    let nodes = state.list_nodes().await;
    let settings = state.updates.get_settings().await.ok();
    let latest_version = settings.as_ref().and_then(|s| s.latest_version.clone());
    let current = env!("CARGO_PKG_VERSION");
    let update_available =
        crate::updates::compute_update_available(current, latest_version.as_deref());
    let agent_versions: Vec<serde_json::Value> = nodes
        .into_iter()
        .map(|n| {
            serde_json::json!({
                "node_id": n.node_id,
                "node_name": n.node_name,
                "agent_version": n.agent_version,
                "os": n.os,
                "arch": n.arch,
                "runtime_mode": n.runtime_mode.unwrap_or_else(|| "binary".into()),
                "status": n.status,
            })
        })
        .collect();

    Json(serde_json::json!({
        "server_version": current,
        "latest_version": latest_version,
        "update_available": update_available,
        "protocol_version": PROTOCOL_VERSION,
        "license": "AGPL-3.0-only",
        "agents": agent_versions,
    }))
}

#[cfg(test)]
mod tests {
    use axum::{
        body::Body,
        http::{header, Method, Request, StatusCode},
    };
    use tower::ServiceExt;

    use crate::{build_router, config::ServerConfig, repo::Repository, state::AppState};

    fn test_state() -> AppState {
        AppState::new(
            ServerConfig {
                bind_addr: "127.0.0.1:0".parse().unwrap(),
                public_url: "http://127.0.0.1:8080".into(),
                database_url: None,
                master_key: "phase4-unit-test-master-key-32bytes".into(),
                agent_token: "test-token".into(),
                heartbeat_interval_secs: 5,
                secure_cookies: false,
                ..ServerConfig::test_default()
            },
            Repository::in_memory(),
        )
    }

    #[tokio::test]
    async fn phase4_workspaces_invitations_rbac_api_keys_and_audit_flow() {
        let app = build_router(test_state());

        let setup_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/auth/setup")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"owner@upberth.dev","display_name":"Owner","password":"password123","workspace_name":"Primary"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let owner_cookie = setup_res
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // 1. Create second workspace & switch to it
        let ws_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/workspaces")
                    .header(header::COOKIE, &owner_cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"Client Team"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ws_res.status(), StatusCode::CREATED);
        let ws: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(ws_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let ws_id = ws["id"].as_str().unwrap();

        let sw_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/workspaces/{ws_id}/switch"))
                    .header(header::COOKIE, &owner_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sw_res.status(), StatusCode::OK);

        // 2. Invite a developer & accept invitation -> verify RBAC blocks admin endpoint
        let inv_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/workspace/invitations")
                    .header(header::COOKIE, &owner_cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"email":"dev@upberth.dev","role":"developer"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(inv_res.status(), StatusCode::CREATED);
        let inv: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(inv_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let inv_token = inv["token"].as_str().unwrap();

        let acc_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/invitations/accept")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"token":"{inv_token}","display_name":"Dev","password":"devpassword123"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(acc_res.status(), StatusCode::OK);
        let dev_cookie = acc_res
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // Developer must get 403 Forbidden on admin-only invitation listing
        let forbidden_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/workspace/invitations")
                    .header(header::COOKIE, &dev_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forbidden_res.status(), StatusCode::FORBIDDEN);

        // 3. Create API key & authenticate via Bearer ub_pat_*
        let key_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/api-keys")
                    .header(header::COOKIE, &owner_cookie)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"CI Deploy Key","role":"developer"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(key_res.status(), StatusCode::CREATED);
        let key_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(key_res.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let pat = key_body["secret"].as_str().unwrap();
        assert!(pat.starts_with("ub_pat_"));

        let ver_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/system/version")
                    .header(header::AUTHORIZATION, format!("Bearer {pat}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ver_res.status(), StatusCode::OK);

        // 4. Verify Audit Logs & CSV Export
        let csv_res = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/audit-logs/export?format=csv")
                    .header(header::COOKIE, &owner_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(csv_res.status(), StatusCode::OK);
        let csv_text = String::from_utf8(
            axum::body::to_bytes(csv_res.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(csv_text.contains("api_key.created"));
    }
}
