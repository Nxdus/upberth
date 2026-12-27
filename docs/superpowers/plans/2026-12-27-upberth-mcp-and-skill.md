# Upberth MCP Server & Agent Skill — Implementation Plan

Date: 2026-12-27
Spec: [2026-12-27-upberth-mcp-and-skill-design.md](../specs/2026-12-27-upberth-mcp-and-skill-design.md)

## Overview

Implement Upberth's embedded Remote Streamable HTTP MCP Server (`rmcp` inside `upberth-server`), portable Agent Skill (`skills/upberth/`), backend gap closures (`require_min_role` hardening, upgraded one-shot `ExecTask`, server-hosted DNS/Domain Connect), and OAuth 2.1 + PKCE + DCR with dashboard Consent UI & Settings management across **3 independently verifiable phases**.

> [!IMPORTANT]
> Current working tree contains uncommitted WIP (`crates/upberth-server/src/ports.rs`, `migrations/0026_compose_port_overrides.sql`, `/api/v1/events/stream`, `crates/upberth-agent/src/host_ports.rs`, `container_watcher.rs`). Inspect `git status` and preserve all existing edits before touching shared files (`lib.rs`, `state.rs`, `ws.rs`, `main.rs`).

---

## Phase 1 — RBAC Hardening, Embedded `rmcp` Core (`/mcp`), PAT Auth, 20 Tools & Skill

**Goal:** Every authenticated Upberth user with a `ub_pat_*` API key can connect Claude Code, Codex, Cursor, or Antigravity to `http(s)://<host>/mcp`, use all existing Upberth features via 20 domain-action tools, read `upberth://skill`, and download `skills/upberth/`.

### 1.1 Backend RBAC Hardening
- **Files:**
  - `crates/upberth-server/src/phase5_ops.rs`
  - `crates/upberth-server/src/phase5_git.rs`
  - `crates/upberth-server/src/registries.rs`
  - `crates/upberth-server/src/github.rs`
  - `crates/upberth-server/src/domains.rs`
  - `crates/upberth-server/src/routes.rs`
- **Tasks:**
  1. Guard mutating handlers with `crate::phase3::require_infrastructure_editor(&sess.workspace.role)?` (`developer`+):
     - `phase5_ops.rs`: cron create/delete/run, volume backup create/run, uptime check create/delete, fan curve upsert.
     - `phase5_git.rs`: `migrate_application`, deploy key create/delete.
     - `registries.rs`: environment create/delete, shared env upsert/delete, registry create/delete.
     - `github.rs`: PAT connection create/delete, app manifest/exchange, installation update, sync.
     - `routes.rs`: `control_node_fans`.
  2. Guard `domains.rs` domain settings update with `admin`+ (`crate::team_store::role_rank` check, matching `phase4.rs`).
  3. Add unit tests confirming `viewer` receives `403 Forbidden` while `developer`/`admin`/`owner` pass (mirroring `phase3.rs` tests).
  4. Verify `crates/upberth-server/src/routes.rs::list_workspace_nodes` is always used by MCP (never unauthenticated `list_nodes`).

### 1.2 Add `rmcp` + `schemars` Dependencies & Config
- **Files:**
  - `Cargo.toml`
  - `crates/upberth-server/Cargo.toml`
  - `crates/upberth-server/src/config.rs`
  - `.env.production.example`
- **Tasks:**
  1. Add `rmcp` (with `server`, `macros`, `transport-streamable-http-server`), `schemars`, and `zip` (small pure-Rust writer for `/api/v1/mcp/skill?format=zip`, or build minimal stored-zip bytes helper without extra heavy deps) pinned to versions compatible with Axum 0.8 and Rust `1.85+`.
  2. Verify compilation early with `cargo check -p upberth-server`.
  3. Add optional `web_url: Option<String>` (`UPBERTH_WEB_URL`) and `domain_connect_signer_url: String` (`UPBERTH_DOMAIN_CONNECT_SIGNER_URL`, default `https://domainconnect.upberth.nxdus.com`) to `ServerConfig` in `config.rs`.
  4. Document `UPBERTH_WEB_URL` and `UPBERTH_DOMAIN_CONNECT_SIGNER_URL` in `.env.production.example`.

### 1.3 MCP Module Scaffolding & Auth Middleware
- **Files (new under `crates/upberth-server/src/mcp/`):**
  - `mod.rs` — Axum router mounting `POST`/`GET`/`DELETE /mcp` via `rmcp::transport::streamable_http_server::StreamableHttpService`, plus `GET /api/v1/mcp/skill` and `GET /api/v1/mcp/skill/{section}`.
  - `auth.rs` — Request auth helper extracting `Authorization: Bearer <token>`, resolving `ub_pat_*` via `state.team.authenticate_api_key` (and `ub_oauth_*` placeholder hook for Phase 3), storing `AuthenticatedSession` in request extensions/task-local for the `ServerHandler`, and returning `401` with `WWW-Authenticate: Bearer resource_metadata="<public_url>/.well-known/oauth-protected-resource"`.
  - `response.rs` — Shared JSON result envelope, error mapping (`ApiErr` → MCP `CallToolResult::error`), secret masking helper (`mask_secret`), bounded log tail/UTF-8 truncation helper (`truncate_utf8`).
  - `resources.rs` — `upberth://skill`, `upberth://skill/{section}`, `upberth://templates`, `upberth://workspace/overview`, `upberth://system/version`.
  - `prompts.rs` — `deploy-app`, `debug-unhealthy-app`, `onboard-node-and-domain`, `backup-and-restore-check`.
  - `skill.rs` — Embeds `skills/upberth/SKILL.md` and `skills/upberth/references/*.md` via `include_str!`; serves markdown, `?format=json`, and `?format=zip`.
  - `tools/` — Domain tool handlers split cleanly by area (below).
- **Files (modified):**
  - `crates/upberth-server/src/lib.rs` — `pub mod mcp;` and `.merge(mcp::router(state.clone()))`.

### 1.4 Implement the 20 Domain-Action Tools
Split under `crates/upberth-server/src/mcp/tools/`:
- `system.rs`:
  - `upberth_system` (`health`, `version`, `updates_status`, `updates_check`, `updates_settings_get`, `updates_settings_update`, `updates_head`, `updates_agents`, `updates_history`)
  - `upberth_workspaces` (`list`, `create`, `switch` — returns PAT limitation note until OAuth in Phase 3, `onboarding_update`)
  - `upberth_members` (`list`, `update_role`, `remove`, `invitations_list`, `invitation_create`, `invitation_accept`)
  - `upberth_api_keys` (`list`, `create`, `revoke`)
  - `upberth_audit` (`list`, `export`)
- `nodes.rs`:
  - `upberth_nodes` (`list`, `enroll_token`, `update_agent`, `mtls_cert_bind`, `metrics`, `routes`, `proxy_reconcile`, `proxy_control`, `tailscale_control`, `cleanup_policy_get`, `cleanup_policy_set`, `prune`)
  - `upberth_node_host` (`containers_list`, `container_action`, `fans_get`, `fans_control`, `fan_curves_get`, `fan_curves_set`, `ports_list`, `ports_check`, `ports_suggest`)
- `apps.rs`:
  - `upberth_projects` (`list`, `get`, `create`, `update`, `delete`, `environments_list`, `environment_create`, `environment_delete`, `shared_env_list` [masked default], `shared_env_set`, `shared_env_delete`)
  - `upberth_applications` (`list`, `get`, `create`, `update`, `delete`, `build_file`, `compose_services`, `diff`, `previews`, `migrate`, `compose_ports_parse`, `compose_ports_set`, `rotate_webhook_secret`)
  - `upberth_app_runtime` (`deploy` w/ optional `wait` ≤ 600s + MCP progress notifications, `deployments_list`, `rollback`, `container_action` [logs capped 64 KiB / tail default 200], `exec` [returns Phase 2 stub error until wired in Phase 2])
  - `upberth_app_config` (`env_list` [masked default], `env_set`, `env_bulk_set`, `env_delete`, `env_suggestions`, `volumes_list`, `volume_upsert`, `volume_delete`, `service_links_list`, `service_link_create`, `service_link_delete`, `tailscale_sidecar_get`, `tailscale_sidecar_set`, `tailscale_sidecar_delete`)
  - `upberth_app_jobs` (`cron_list`, `cron_create`, `cron_delete`, `cron_run`, `volume_backups_list`, `volume_backup_create`, `volume_backup_run`)
- `networking.rs`:
  - `upberth_routes_domains` (`routes_list`, `route_create`, `route_update`, `route_delete`, `domain_settings_get`, `domain_settings_set`, `detect_ip`, `dns_status`/`dns_verify`/`domain_connect_*` wired in Phase 2)
  - `upberth_templates` (`list`, `get`, `check_ports`, `deploy`)
- `ops.rs`:
  - `upberth_services` (`list`, `get`, `create`, `update`, `delete`, `connection` [masked default], `container_action`)
  - `upberth_deployments` (`list`, `history`, `get`, `logs`)
  - `upberth_backups` (`policies_list`, `policy_create`, `policy_delete`, `policy_run`, `runs_list`, `restore`)
  - `upberth_git` (`connections_list`, `connection_create_pat`, `connection_delete`, `app_manifest`, `app_exchange`, `installation_set`, `sync`, `repos_list`, `repo_inspect`, `deploy_keys_list`, `deploy_key_create`, `deploy_key_delete`)
  - `upberth_registries` (`list`, `create`, `delete`)
  - `upberth_observability` (`alert_rules_list`, `alert_rule_create`, `alert_rule_delete`, `alert_events_list`, `alert_event_get`, `incidents_list`, `uptime_checks_list`, `uptime_check_create`, `uptime_check_delete`, `notification_channels_list`, `notification_channel_create`, `notification_channel_delete`, `notification_channel_test`)

> **Implementation note:** Prefer calling existing Axum handler helpers/store methods directly (extract thin reusable service functions only where an existing handler couples business logic tightly to `Path`/`Query` extractors). Keep edits to existing handlers minimal.

### 1.5 Author Upberth Agent Skill (`skills/upberth/`)
- **Files (new):**
  - `skills/upberth/SKILL.md`
  - `skills/upberth/references/clients.md`
  - `skills/upberth/references/deploy-and-runtime.md`
  - `skills/upberth/references/env-and-secrets.md`
  - `skills/upberth/references/domains-and-networking.md`
  - `skills/upberth/references/ops-backups-and-alerts.md`
- **Tasks:**
  1. Write concise English entrypoint `SKILL.md` with YAML frontmatter (`name: upberth`, `description`), tool selection map, secret-reveal conventions, role notes, and pointer to `upberth exec` CLI for interactive shells.
  2. Write each reference file with concrete tool-call sequences and multi-step troubleshooting recipes.
  3. Document setup snippets for Claude Code, Codex, Cursor, Antigravity, `claude.ai`, and ChatGPT in `references/clients.md`.

### 1.6 Phase 1 Verification
- Run `cargo test -p upberth-server` covering:
  - RBAC guard unit tests (`viewer` denied, `developer`/`admin`/`owner` allowed).
  - Secret masking default vs `reveal: true` + audit event emission.
  - `POST /mcp` initialize + `tools/list` (verifies exactly 20 tools) + `tools/call` (`upberth_system.health`, `upberth_nodes.list`, `upberth_templates.list`) with valid & invalid `ub_pat_*` tokens.
  - `GET /api/v1/mcp/skill` (`text/markdown`, `?format=json`, `?format=zip`) and `upberth://skill` resource read.
- Smoke-test against running local `upberth-server` (in-memory or Postgres dev mode) with an MCP client / curl Streamable HTTP sequence.

---

## Phase 2 — Upgraded One-Shot `ExecTask` & Server-Hosted DNS / Domain Connect

**Goal:** Eliminate the remaining backend gaps so `upberth_app_runtime(action: "exec")` and `upberth_routes_domains(action: "dns_*" | "domain_connect_*")` work natively on `upberth-server`.

### 2.1 Upgrade `ExecTask` Protocol & Agent
- **Files:**
  - `crates/upberth-protocol/src/lib.rs`
  - `crates/upberth-agent/src/ops.rs`
- **Tasks:**
  1. Extend `ExecTaskCommand` with `#[serde(default)] timeout_secs: Option<u64>` and `#[serde(default)] max_output_bytes: Option<usize>`.
  2. Extend `ExecTaskResponse` with `#[serde(default, skip_serializing_if = "Option::is_none")] stdout: Option<String>`, `stderr: Option<String>`, `#[serde(default)] stdout_truncated: bool`, `#[serde(default)] stderr_truncated: bool`, `#[serde(default)] timed_out: bool` (keep combined `output` populated for `phase5_ops::finish_cron_run`).
  3. Update `ops::run_exec_task`:
     - Clamp `timeout_secs` to `1..=300` (default `30`), `max_output_bytes` to `1024..=65_536` (default `65_536`).
     - Use `.kill_on_drop(true)` wrapped in `tokio::time::timeout`.
     - Truncate `stdout` and `stderr` separately on valid UTF-8 char boundaries (`truncate_utf8`, fixing existing panic risk in `combined.truncate(65_536)`).
  4. Add unit tests for UTF-8 multibyte truncation, output cap flags, and timeout handling.

### 2.2 Server Exec Wiring & REST Endpoint
- **Files:**
  - `crates/upberth-server/src/state.rs`
  - `crates/upberth-server/src/ws.rs`
  - `crates/upberth-server/src/phase2.rs`
  - `crates/upberth-server/src/lib.rs`
  - `crates/upberth-server/src/mcp/tools/apps.rs`
- **Tasks:**
  1. Add `pending_exec_tasks: HashMap<Uuid, oneshot::Sender<ExecTaskResponse>>` + register/resolve helpers in `AppState` (matching `pending_proxy_controls`).
  2. In `ws.rs`, check `state.resolve_exec_task(res.run_id, res)` first; if no waiter exists, call `crate::phase5_ops::finish_cron_run(&st, res).await`.
  3. Add `POST /api/v1/applications/{id}/exec` in `phase2.rs` + `lib.rs` (requires `developer`+, resolves target container for optional `service`, sends `ServerMessage::ExecTask`, awaits response with `timeout_secs + 5s` grace, writes `application.exec` audit log).
  4. Wire `upberth_app_runtime(action: "exec")` directly to the same execution helper.

### 2.3 Move DNS Status, DNS Verify & Domain Connect Proxy into `upberth-server`
- **Files:**
  - `crates/upberth-server/src/domains.rs`
  - `crates/upberth-server/src/lib.rs`
  - `crates/upberth-server/src/mcp/tools/networking.rs`
  - `apps/web/app/api/upberth/domains/{status,verify,connect}/route.ts`
- **Tasks:**
  1. Port hostname validation, Google DoH lookup (`https://dns.google/resolve`), Cloudflare IP CIDR cache (`https://api.cloudflare.com/client/v4/ips`, 1h TTL), and wildcard probe check into `domains.rs`.
  2. Port Domain Connect signer `/v1/status` and `/v1/sign` calls with strict `https://dash.cloudflare.com/domainconnect/v2/domainTemplates/providers/upberth.nxdus.com/services/{service}/apply` URL validation into `domains.rs`.
  3. Register routes in `lib.rs`:
     - `GET /api/v1/domains/status`
     - `POST /api/v1/domains/verify`
     - `GET /api/v1/domains/connect`
     - `POST /api/v1/domains/connect`
  4. Wire `upberth_routes_domains` (`dns_status`, `dns_verify`, `domain_connect_status`, `domain_connect_sign`).
  5. Simplify Next.js routes under `apps/web/app/api/upberth/domains/*` to proxy through to `upberth-server` (preserving cookie forwarding & response shapes).
  6. Add unit tests for hostname validation, CIDR matching, and Cloudflare approval URL validation.

### 2.4 Phase 2 Verification
- `cargo test --workspace`
- `cargo check -p upberth-server -p upberth-agent -p upberth-protocol`
- Verify `upberth_app_runtime(action: "exec")` (normal exit, non-zero exit, timeout, >64 KiB output truncation) and `upberth_routes_domains(action: "dns_status" | "dns_verify" | "domain_connect_status")` live.

---

## Phase 3 — OAuth 2.1 + PKCE + DCR, Consent UI & Settings → MCP

**Goal:** Remote web/cloud agents (`claude.ai`, ChatGPT, MCP clients supporting OAuth 2.1) can connect via browser consent with zero manual API key copying, switch workspaces, and be managed/revoked from **Settings → MCP**.

### 3.1 Database Migration & OAuth Store
- **Files:**
  - `crates/upberth-server/migrations/0027_oauth_mcp.sql` (new)
  - `crates/upberth-server/src/oauth.rs` (new)
  - `crates/upberth-server/src/state.rs`
  - `crates/upberth-server/src/auth.rs`
  - `crates/upberth-server/src/lib.rs`
- **Tasks:**
  1. Create migration `0027_oauth_mcp.sql` defining `oauth_clients`, `oauth_grants`, `oauth_authorization_codes`, `oauth_tokens` with indexes on `token_hash`, `grant_id`, and `user_id`.
  2. Implement `OAuthStore` (PostgreSQL + in-memory dev fallback) covering:
     - Dynamic Client Registration (`POST /oauth/register`) with redirect URI validation (HTTPS or loopback HTTP only).
     - Authorization request validation (`GET /oauth/authorize`) redirecting to `<UPBERTH_WEB_URL>/oauth/authorize`.
     - Decision endpoint (`POST /api/v1/oauth/authorize/decision`, cookie-auth) issuing 5-minute single-use `authorization_code`.
     - Token exchange (`POST /oauth/token`, `application/x-www-form-urlencoded`) verifying PKCE `S256`, minting `ub_oauth_*` access token (1h) + refresh token (30d), rotating refresh tokens and revoking the full family on reuse detection.
     - Token revocation (`POST /oauth/revoke`) and client management (`GET /api/v1/oauth/clients`, `DELETE /api/v1/oauth/clients/{grant_id}`).
     - Discovery metadata: `GET /.well-known/oauth-protected-resource` (RFC 9728) and `GET /.well-known/oauth-authorization-server` (RFC 8414).
     - Active workspace switch for OAuth grants (`switch_grant_workspace`), verifying live membership.
  3. Update `auth.rs::AuthUser` and `mcp/auth.rs` to authenticate `ub_oauth_*` tokens and resolve live workspace membership/role from `workspace_members`.
  4. Enable `upberth_workspaces(action: "switch")` for OAuth sessions.

### 3.2 Dashboard Consent UI & Settings → MCP
- **Files:**
  - `apps/web/app/oauth/authorize/page.tsx` (new)
  - `apps/web/components/mcp-settings-section.tsx` (new)
  - `apps/web/components/settings-panel.tsx` (add `"mcp"` section)
  - `apps/web/lib/control-plane.ts` (typed helpers for OAuth clients/decision/MCP metadata)
- **Tasks:**
  1. Build `/oauth/authorize` page displaying client name, redirect URI origin, signed-in user, workspace selector dropdown with role badges, and **Approve** / **Deny** buttons (redirecting unauthenticated visitors to login and returning).
  2. Build **Settings → MCP** section displaying:
     - Instance MCP Endpoint URL (`<public_url>/mcp`) with copy button.
     - Download Skill zip button (`/api/v1/mcp/skill?format=zip`).
     - Tabbed setup snippets for Claude Code, Codex, Cursor, Antigravity, and `claude.ai` / Remote OAuth.
     - Connected OAuth clients table with workspace name, created/last-used timestamps, and **Revoke** button.

### 3.3 Phase 3 Verification
- `cargo test -p upberth-server` covering:
  - DCR redirect URI validation (reject non-HTTPS non-loopback, accept HTTPS & `http://127.0.0.1:*`).
  - Full Authorization Code + PKCE S256 round-trip (valid verifier succeeds, wrong verifier fails, code replay fails).
  - Refresh token rotation + reuse detection revokes entire grant family.
  - Revoked grant immediately yields `401` on `/mcp`.
  - OAuth `upberth_workspaces(action: "switch")` switches workspace for OAuth token and enforces new workspace's role immediately.
- `cd apps/web && bun run build` (and Playwright check for `/oauth/authorize` and `/settings/mcp` if dev stack is running).
- Update `README.md` with a brief **MCP & Agent Skill** section linking to `skills/upberth/SKILL.md`.
