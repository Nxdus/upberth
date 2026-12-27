# Upberth MCP Server & Agent Skill — Design Spec

Date: 2026-12-27
Status: Approved Design (Ready for Planning & Implementation)

## 1. Intent & Goals

Expose **every** operational, deployment, infrastructure, observability, and workspace management capability of Upberth to AI Agents (Claude Code, Claude Desktop / `claude.ai`, Codex, Cursor, Antigravity, ChatGPT, and custom MCP clients) through:

1. A **Remote Streamable HTTP MCP Server** embedded directly inside `upberth-server` (`POST`/`GET`/`DELETE /mcp`) using the official Rust `rmcp` SDK on Axum 0.8.
2. A portable **Upberth Agent Skill** (`skills/upberth/SKILL.md` + domain `references/` + client setup guides), distributed via the repo, `GET /api/v1/mcp/skill`, and the `upberth://skill` MCP resource.
3. **Full multi-user authentication** supporting both existing Personal Access Tokens (`Authorization: Bearer ub_pat_...`) and **OAuth 2.1 + PKCE + Dynamic Client Registration (RFC 7591) + Discovery (RFC 9728 / 8414)** with a dashboard consent UI (`/oauth/authorize`) and connection manager (**Settings → MCP**).
4. **Backend gap closure** so MCP truly matches Upberth's full feature set safely: RBAC `require_min_role` hardening, upgraded non-interactive one-shot `exec`, and server-hosted DNS status/verify + Domain Connect signer proxy.

### Non-Goals

- Human account credential lifecycle over MCP (login, logout, password forgot/reset, TOTP 2FA setup/enable/disable, GitHub/OIDC SSO login redirects).
- Interactive PTY shell sessions inside MCP tool calls (Skill directs agents/users to `upberth exec` CLI for interactive terminals).
- A separate microservice or sidecar container for MCP.
- Extra confirmation gates/dry-run middleware on MCP tools (permissions follow the authenticated token/user's workspace role; the MCP client handles user confirmation prompts).
- Replacing the existing Next.js reverse proxy (`/api/upberth/[...path]`) or modifying the unauthenticated `GET /api/v1/nodes` endpoint (used by `/api/overview`).

### Constraints

- Keep `PROTOCOL_VERSION = 1` (all `upberth-protocol` changes are additive `#[serde(default)]` fields).
- Do not break existing `ub_pat_*` or `ub_sess_*` authentication paths.
- Never return plaintext secrets by default from read/inspection MCP tools (`env`, managed service connection strings); require explicit `reveal: true`.
- Next SQL migration number after current working tree (`0026_compose_port_overrides.sql`) is `0027`.
- Keep all MCP tool descriptions, `SKILL.md`, and `references/` in **English** for broad open-source and LLM compatibility.
- Reconcile cleanly with active uncommitted WIP in the repo (`ports.rs`, `0026_compose_port_overrides.sql`, `/api/v1/events/stream`, `host_ports.rs`, `container_watcher.rs`).

---

## 2. Architecture Overview

```mermaid
flowchart LR
    subgraph Clients["AI Agent Clients"]
        CLI_Agent["Claude Code / Codex / Cursor / Antigravity"]
        Web_Agent["claude.ai / ChatGPT / Remote Agents"]
    end

    subgraph Web["apps/web (Next.js 16)"]
        Consent["/oauth/authorize"]
        SettingsMCP["/settings/mcp"]
    end

    subgraph Server["crates/upberth-server (Axum 0.8)"]
        WellKnown["/.well-known/oauth-protected-resource\n/.well-known/oauth-authorization-server"]
        OAuth["/oauth/register, /oauth/authorize,\n/oauth/token, /oauth/revoke"]
        MCP["/mcp (rmcp StreamableHttpService)"]
        Auth["Auth Resolver\n(ub_pat_* | ub_oauth_*)"]
        SkillHTTP["GET /api/v1/mcp/skill"]
        Services["Internal Repo / Ops / Phase2-5 / Ports / Domains"]
    end

    subgraph Agent["crates/upberth-agent"]
        Exec["ops::run_exec_task\n(timeout + split stdout/stderr)"]
        Host["Docker / Caddy / Tailscale / Backups / Fans"]
    end

    CLI_Agent -->|"Bearer ub_pat_... or OAuth"| MCP
    Web_Agent -->|"OAuth 2.1 + PKCE"| WellKnown
    Web_Agent --> OAuth
    Web_Agent -->|"Bearer ub_oauth_..."| MCP
    OAuth --> Consent
    Consent -->|"Session cookie approve/deny"| OAuth
    SettingsMCP -->|"Manage clients / revoke / copy config"| Server
    MCP --> Auth --> Services
    MCP --> SkillHTTP
    Services <-->|"WS /agent/ws (mTLS optional)"| Agent
    Exec --- Host
```

### Why Embedded `rmcp` in `upberth-server`

- Single Rust binary — zero extra container in `docker-compose.yml`, every self-hosted Head ships with `/mcp` automatically.
- Direct in-process calls to `AppState`, `repo`, `ops`, `team`, `phase5`, `ports`, and `domains` without double-JSON proxying or leaking cookies through the Next.js proxy.
- Supports Axum 0.8 directly via `Router::route_service("/mcp", StreamableHttpService)`.

### Configuration Additions (`crates/upberth-server/src/config.rs`)

- Reuse existing `UPBERTH_PUBLIC_URL` as the canonical OAuth issuer / Protected Resource identifier (`<public_url>/mcp`).
- Add optional `UPBERTH_WEB_URL` (defaults to `http://localhost:3000` in dev, or derived from `UPBERTH_PUBLIC_URL` when unset in reverse-proxied deployments) for redirecting browser OAuth flows to `<web_url>/oauth/authorize`.
- Add optional `UPBERTH_DOMAIN_CONNECT_SIGNER_URL` (defaults to `https://domainconnect.upberth.nxdus.com`, matching `apps/web/app/api/upberth/domains/connect/route.ts`).

---

## 3. Authentication, Authorization & Multi-Workspace Model

### 3.1 Token Types Accepted on `/mcp`

1. **Personal Access Token (`ub_pat_*`)**
   - Reuses `state.team.authenticate_api_key(&sha256_hex(&token))`.
   - Bound to a single `workspace_id`, `user_id`, and `role` (capped at creator's role).
   - `upberth_workspaces(action: "switch")` returns an explicit error explaining PATs are single-workspace scoped.
2. **OAuth 2.1 Access Token (`ub_oauth_*`)**
   - Issued via Authorization Code + PKCE (`S256` required) or Refresh Token grant.
   - Access token TTL: **1 hour** (`3600s`).
   - Refresh token TTL: **30 days**, **rotated on every refresh** (reuse of a previously rotated refresh token revokes the entire token family).
   - Stored **SHA-256 hashed** in PostgreSQL (`oauth_tokens`); never stored plaintext.
   - Bound to `(user_id, client_id, active_workspace_id)`.
   - Effective role is always resolved live from `workspace_members` for `(active_workspace_id, user_id)` — removing a user from a workspace or downgrading their role takes effect immediately.
   - `upberth_workspaces(action: "switch", workspace_id)` verifies membership and updates `active_workspace_id` on the OAuth grant/token record (and refreshes the caller's session context).
3. **Unauthenticated requests to `/mcp`**
   - Return `401 Unauthorized` with RFC 9728 `WWW-Authenticate: Bearer resource_metadata="<public_url>/.well-known/oauth-protected-resource"`.

> **Important:** `AuthUser` extractor in `crates/upberth-server/src/auth.rs` will recognize `ub_oauth_*` tokens alongside `ub_pat_*` and `upberth_session` cookies so MCP internal calls and direct REST Bearer calls share one unified authentication path. Browser-only endpoints (account password/2FA/logout) remain cookie-only where appropriate.

### 3.2 OAuth 2.1 Endpoints & Discovery

| Endpoint | Purpose |
| --- | --- |
| `GET /.well-known/oauth-protected-resource` | RFC 9728 metadata pointing `authorization_servers` to `[UPBERTH_PUBLIC_URL]` and `resource` to `<UPBERTH_PUBLIC_URL>/mcp`. |
| `GET /.well-known/oauth-authorization-server` | RFC 8414 metadata (`issuer`, `authorization_endpoint`, `token_endpoint`, `registration_endpoint`, `revocation_endpoint`, `code_challenge_methods_supported: ["S256"]`, `grant_types_supported: ["authorization_code", "refresh_token"]`). |
| `POST /oauth/register` | RFC 7591 Dynamic Client Registration (public clients, `token_endpoint_auth_method: "none"`, validates redirect URIs: `https://` or loopback `http://127.0.0.1` / `http://localhost` / `http://[::1]`). |
| `GET /oauth/authorize` | Validates `client_id`, `redirect_uri`, `code_challenge`, `code_challenge_method=S256`, `state`, `resource`; redirects browser to `<UPBERTH_WEB_URL>/oauth/authorize?...`. |
| `POST /api/v1/oauth/authorize/decision` | Cookie-authenticated endpoint called by `apps/web` `/oauth/authorize` when user picks a workspace and clicks **Approve** or **Deny**; issues 5-minute single-use `authorization_code`. |
| `POST /oauth/token` | Exchanges `authorization_code` + `code_verifier` (PKCE S256) or `refresh_token` for `{ access_token, refresh_token, token_type: "Bearer", expires_in: 3600 }`. Supports `application/x-www-form-urlencoded` (RFC 6749). |
| `POST /oauth/revoke` | RFC 7009 token revocation. |
| `GET /api/v1/oauth/clients` | Lists connected OAuth apps/grants for the signed-in user (shown in **Settings → MCP**). |
| `DELETE /api/v1/oauth/clients/{grant_id}` | Revokes an OAuth grant and all its active access/refresh tokens immediately. |

### 3.3 Database Migration (`0027_oauth_mcp.sql`)

Three new PostgreSQL tables (plus in-memory fallback structs for dev mode without `DATABASE_URL`):

- `oauth_clients`: `id` (UUID PK), `client_id` (TEXT UNIQUE), `client_name` (TEXT), `redirect_uris` (JSONB/TEXT[]), `created_at` (TIMESTAMPTZ), `last_used_at` (TIMESTAMPTZ).
- `oauth_grants`: `id` (UUID PK), `client_id` (TEXT FK), `user_id` (UUID FK users), `active_workspace_id` (UUID FK workspaces), `family_id` (UUID), `created_at`, `last_used_at`, `revoked_at`.
- `oauth_authorization_codes`: `code_hash` (TEXT PK), `grant_id` (UUID FK), `redirect_uri` (TEXT), `code_challenge` (TEXT), `resource` (TEXT), `expires_at` (TIMESTAMPTZ), `consumed_at` (TIMESTAMPTZ).
- `oauth_tokens`: `id` (UUID PK), `grant_id` (UUID FK), `kind` (`'access' | 'refresh'`), `token_hash` (TEXT UNIQUE), `parent_id` (UUID NULL), `expires_at` (TIMESTAMPTZ), `revoked_at` (TIMESTAMPTZ), `created_at` (TIMESTAMPTZ).

### 3.4 Secret Masking Policy

- Read operations that normally decrypt secrets default to **`reveal: false`**:
  - `upberth_app_config` (`env_list`) — secret values returned as `"••••••••"` with `is_secret: true, masked: true`.
  - `upberth_projects` (`shared_env_list`) — secret values masked by default.
  - `upberth_services` (`connection`) — password/secret fields and connection URL password component masked by default.
- Passing `reveal: true` returns decrypted plaintext values when the caller's role is permitted (same rules as REST API) and emits an audit log event (`mcp.secret_revealed`).
- Creation/rotation actions that inherently produce a one-time secret (`upberth_api_keys` `create`, `upberth_nodes` `enroll_token`, `upberth_applications` `rotate_webhook_secret`) return the generated secret once with a `sensitive: true` notice in the response payload.

### 3.5 Backend RBAC Hardening

Audit and add missing `require_min_role` / `require_infrastructure_editor` guards across:

- `crates/upberth-server/src/phase5_ops.rs` — cron create/delete/run, volume backup create/run, uptime create/delete, fan curve upsert (`developer`+ required).
- `crates/upberth-server/src/phase5_git.rs` — app migrate, deploy key create/delete (`developer`+ required).
- `crates/upberth-server/src/registries.rs` — environments create/delete, shared env upsert/delete, registry create/delete (`developer`+ required).
- `crates/upberth-server/src/github.rs` — GitHub PAT connect/delete, manifest/exchange/installation/sync (`developer`+ required).
- `crates/upberth-server/src/domains.rs` — domain settings update (`admin`+ required).
- `crates/upberth-server/src/routes.rs` — `control_node_fans` (`developer`+ required).

*(Read endpoints remain accessible to `viewer`+ as before; `list_workspace_nodes` is always used instead of unauthenticated `GET /api/v1/nodes`.)*

---

## 4. MCP Surface Design (20 Domain-Action Tools, Resources & Prompts)

All tools return structured JSON content with consistent error envelopes (`{ error, code, status }`) and follow `action` enum multiplexing to keep tool count compact (~20 tools) while covering 100% of Upberth features.

### 4.1 Domain-Action Tools

| # | Tool Name | Actions / Capabilities |
| --- | --- | --- |
| 1 | `upberth_system` | `health`, `version`, `updates_status`, `updates_check`, `updates_settings_get`, `updates_settings_update`, `updates_head`, `updates_agents`, `updates_history` |
| 2 | `upberth_workspaces` | `list`, `create`, `switch` *(OAuth only)*, `onboarding_update` |
| 3 | `upberth_members` | `list`, `update_role`, `remove`, `invitations_list`, `invitation_create`, `invitation_accept` |
| 4 | `upberth_api_keys` | `list`, `create` *(one-time secret)*, `revoke` |
| 5 | `upberth_audit` | `list`, `export` |
| 6 | `upberth_nodes` | `list` *(workspace-scoped)*, `enroll_token`, `update_agent`, `mtls_cert_bind`, `metrics`, `routes`, `proxy_reconcile`, `proxy_control` (`start\|stop\|restart\|status`), `tailscale_control` (`status\|up\|down`), `cleanup_policy_get`, `cleanup_policy_set`, `prune` |
| 7 | `upberth_node_host` | `containers_list`, `container_action` (`start\|stop\|restart\|logs\|remove` w/ `remove_volumes`), `fans_get`, `fans_control`, `fan_curves_get`, `fan_curves_set`, `ports_list`, `ports_check`, `ports_suggest` |
| 8 | `upberth_projects` | `list`, `get`, `create`, `update`, `delete`, `environments_list`, `environment_create`, `environment_delete`, `shared_env_list` *(masked default)*, `shared_env_set`, `shared_env_delete` |
| 9 | `upberth_applications` | `list`, `get`, `create`, `update`, `delete`, `build_file`, `compose_services`, `diff`, `previews`, `migrate`, `compose_ports_parse`, `compose_ports_set`, `rotate_webhook_secret` |
| 10 | `upberth_app_runtime` | `deploy` *(optional `wait: true`, `timeout_secs` ≤ 600, MCP progress notifications)*, `deployments_list`, `rollback`, `container_action` (`start\|stop\|restart\|inspect\|stats\|logs` snapshot), `exec` *(one-shot, `timeout_secs` default 30 / max 300, 64KB cap per stream + `truncated`)* |
| 11 | `upberth_app_config` | `env_list` *(masked default)*, `env_set`, `env_bulk_set`, `env_delete`, `env_suggestions`, `volumes_list`, `volume_upsert`, `volume_delete`, `service_links_list`, `service_link_create`, `service_link_delete`, `tailscale_sidecar_get`, `tailscale_sidecar_set`, `tailscale_sidecar_delete` |
| 12 | `upberth_app_jobs` | `cron_list`, `cron_create`, `cron_delete`, `cron_run`, `volume_backups_list`, `volume_backup_create`, `volume_backup_run` |
| 13 | `upberth_routes_domains` | `routes_list`, `route_create`, `route_update`, `route_delete`, `domain_settings_get`, `domain_settings_set`, `detect_ip`, `dns_status`, `dns_verify`, `domain_connect_status`, `domain_connect_sign` |
| 14 | `upberth_templates` | `list` *(search/filter across 88 templates)*, `get`, `check_ports`, `deploy` |
| 15 | `upberth_services` | `list`, `get`, `create`, `update`, `delete`, `connection` *(masked default)*, `container_action` (`start\|stop\|restart\|inspect\|logs`) |
| 16 | `upberth_deployments` | `list`, `history`, `get`, `logs` *(bounded `tail` / `since` snapshot)* |
| 17 | `upberth_backups` | `policies_list`, `policy_create`, `policy_delete`, `policy_run`, `runs_list`, `restore` |
| 18 | `upberth_git` | `connections_list`, `connection_create_pat`, `connection_delete`, `app_manifest`, `app_exchange`, `installation_set`, `sync`, `repos_list`, `repo_inspect`, `deploy_keys_list`, `deploy_key_create`, `deploy_key_delete` |
| 19 | `upberth_registries` | `list`, `create`, `delete` |
| 20 | `upberth_observability` | `alert_rules_list`, `alert_rule_create`, `alert_rule_delete`, `alert_events_list`, `alert_event_get`, `incidents_list`, `uptime_checks_list`, `uptime_check_create`, `uptime_check_delete`, `notification_channels_list`, `notification_channel_create`, `notification_channel_delete`, `notification_channel_test` |

### 4.2 Streaming, Snapshot & Exec Bounds

- **`upberth_app_runtime(action: "deploy", wait: true)`**:
  - Starts deployment, subscribes to internal log/status broadcast channel, emits MCP progress notifications as phases advance (`queued → cloning → building → pushing → deploying → healthcheck → live`), and returns final status + last log lines within `timeout_secs` (default `300`, max `600`).
  - If timeout expires while still running, returns `{ status: "still_running", deployment_id, timed_out: true }` so the agent can continue polling `upberth_deployments`.
- **`upberth_app_runtime(action: "exec")`**:
  - Reuses the existing `ServerMessage::ExecTask` / `AgentMessage::ExecTaskResult` protocol path (upgraded in Phase 2).
  - Non-interactive `/bin/sh -c <command>` inside target app container (optional `service` for Compose apps).
  - Timeout: default `30s`, max `300s` (enforced with `tokio::time::timeout` + child kill on `upberth-agent`).
  - Output: separate `stdout` and `stderr`, each capped at **64 KiB** on a valid UTF-8 char boundary, returning `stdout_truncated: bool` and `stderr_truncated: bool`.
  - Records audit log entry (`application.exec`).
- **Logs snapshots** (`upberth_deployments.logs`, `upberth_app_runtime.container_action(logs)`, `upberth_services.container_action(logs)`):
  - Bounded by `tail` (default `200`, max `2000`) and optional `since` / byte cap (`64 KiB`) to protect LLM context windows.

### 4.3 MCP Resources

- `upberth://skill` — Complete `skills/upberth/SKILL.md` embedded via `include_str!`.
- `upberth://skill/{section}` — Reference files (`deploy`, `env-secrets`, `domains-tailscale`, `ops-backups-alerts`, `clients`).
- `upberth://templates` — Compact index of the 88-template catalog (`templates/catalog.json`).
- `upberth://workspace/overview` — Live snapshot of workspace nodes, projects, app/service counts, active alerts, recent deployments.
- `upberth://system/version` — Server version, protocol version, connected node count, MCP endpoint URL.

### 4.4 MCP Prompts

- `deploy-app` — Guides pre-deploy diff, port conflict check, env var review, deploy with wait, and route/health verification.
- `debug-unhealthy-app` — Collects app status, recent deployment logs, container logs/inspect, uptime/alert events, and proposes fixes.
- `onboard-node-and-domain` — Walks through enrolling a node, checking metrics/proxy/ports, setting wildcard/panel domain, verifying DNS, and creating routes.
- `backup-and-restore-check` — Audits S3 backup policies, recent runs, volume backup status, and produces a restore checklist.

---

## 5. Backend Gap Closures

### 5.1 One-Shot Exec (`ExecTask` Upgrade)

`crates/upberth-protocol/src/lib.rs` already defines `ExecTaskCommand` / `ExecTaskResponse`, currently wired solely to `phase5_ops::finish_cron_run`.

- **Additive protocol fields** (`#[serde(default)]` keeps `PROTOCOL_VERSION = 1`):
  - `ExecTaskCommand`: add `timeout_secs: Option<u64>`, `max_output_bytes: Option<usize>`.
  - `ExecTaskResponse`: add `stdout: Option<String>`, `stderr: Option<String>`, `stdout_truncated: bool`, `stderr_truncated: bool`, `timed_out: bool`. (Keep combined `output: String` populated for backward compatibility with `finish_cron_run`.)
- **Agent (`crates/upberth-agent/src/ops.rs::run_exec_task`)**:
  - Replace bare `Command::output()` with `kill_on_drop(true)` + `tokio::time::timeout(Duration::from_secs(timeout_secs.clamp(1, 300)), ...)`.
  - Split `stdout` / `stderr`, truncate safely on UTF-8 char boundary (`truncate_utf8`), set `stdout_truncated` / `stderr_truncated` / `timed_out`.
  - Note: this also fixes a latent UTF-8 boundary panic in the existing `combined.truncate(65_536)`.
- **Server (`crates/upberth-server/src/state.rs`, `ws.rs`, `phase2.rs`)**:
  - Add `pending_exec_tasks: HashMap<Uuid, oneshot::Sender<ExecTaskResponse>>` to `AppState`.
  - In `ws.rs`, resolve `ExecTaskResult` via `pending_exec_tasks` first; fall through to `phase5_ops::finish_cron_run` for scheduled/manual cron runs.
  - Expose REST `POST /api/v1/applications/{id}/exec` (requires `developer`+) and reuse the exact handler from `upberth_app_runtime(action: "exec")`.

### 5.2 Server-Hosted DNS Status, Verify & Domain Connect Proxy

Move logic from `apps/web/app/api/upberth/domains/{status,verify,connect}/route.ts` into `crates/upberth-server/src/domains.rs`:

- `GET /api/v1/domains/status?host=<hostname>` — Public DNS `A`/`AAAA` check via `https://dns.google/resolve` (`AuthUser`).
- `POST /api/v1/domains/verify` — Wildcard + panel DNS verification against `server_public_ip` and Cloudflare IP CIDR ranges (`https://api.cloudflare.com/client/v4/ips`, cached in-memory 1h) (`AuthUser`).
- `GET /api/v1/domains/connect` — Checks signer `/v1/status` (`AuthUser`).
- `POST /api/v1/domains/connect` — Validates service/hostname/IP, calls signer `/v1/sign`, strictly validates returned `https://dash.cloudflare.com/domainconnect/...` approval URL (`admin`+ or `developer`+ matching existing settings permissions).
- Refactor `apps/web/app/api/upberth/domains/*` to proxy transparently to `upberth-server` (or remove redundant logic) so there is a single source of truth.

---

## 6. Upberth Agent Skill & Distribution

### 6.1 Directory Layout (`skills/upberth/`)

```text
skills/upberth/
├── SKILL.md                           # Main entrypoint (English, concise, progressive disclosure)
└── references/
    ├── clients.md                     # Setup guides: Claude Code, Codex, Cursor, Antigravity, claude.ai, ChatGPT
    ├── deploy-and-runtime.md          # Apps, templates, Compose, port checks, diff, deploy/wait, rollback, exec vs CLI
    ├── env-and-secrets.md             # Masked defaults, reveal policy, shared env precedence, service links, registries
    ├── domains-and-networking.md      # Caddy routes, wildcard/panel DNS verify, Domain Connect, Tailscale sidecars
    └── ops-backups-and-alerts.md      # Nodes, host containers, cleanup/prune, fans, S3/volume backups, alerts, uptime, updates
```

### 6.2 Three Distribution Channels

1. **Repository**: `skills/upberth/` (compatible with `npx skills`, direct copy to `.agents/skills/` / `.claude/skills/`, or git reference).
2. **HTTP Endpoint (`crates/upberth-server/src/mcp/skill.rs`)**:
   - `GET /api/v1/mcp/skill` — Returns `SKILL.md` (`text/markdown`) by default, `?format=json` for full file manifest `{ version, files: [...] }`, or `?format=zip` for downloadable archive bundle.
   - `GET /api/v1/mcp/skill/{section}` — Serves individual reference markdown files.
   - Embedded into the server binary via `include_str!` / static table so self-hosted binaries need no runtime asset directory.
3. **MCP Resource**: `upberth://skill` and `upberth://skill/{section}` so remote clients connected only via URL can read the full guide immediately.

---

## 7. Dashboard UI (`apps/web`) — Phase 3

1. **`/oauth/authorize` (`apps/web/app/oauth/authorize/page.tsx`)**
   - Uses existing dashboard styling and `upberth_session` cookie (prompts login if unauthenticated, preserving return URL).
   - Displays requesting client name, redirect domain, user identity, and a **Workspace selector** dropdown (all workspaces the user belongs to, showing their role badge).
   - Clear **Approve** / **Deny** buttons posting to `POST /api/v1/oauth/authorize/decision` and redirecting back to `redirect_uri` with `code` + `state` (or `error=access_denied`).
2. **Settings → MCP (`apps/web/app/(dashboard)/settings/[section]/page.tsx` + `components/mcp-settings-section.tsx`)**
   - Displays instance **MCP Endpoint URL** (`<UPBERTH_PUBLIC_URL>/mcp`) + Skill download button (`/api/v1/mcp/skill?format=zip`).
   - Tabbed copy-paste setup snippets for **Claude Code**, **Codex**, **Cursor**, **Antigravity**, and **claude.ai / Remote OAuth**.
   - **Connected OAuth Clients** table showing client name, active workspace, created/last-used timestamps, and **Revoke** button.

---

## 8. Phased Delivery & Verification Plan

| Phase | Scope | Verification |
| --- | --- | --- |
| **Phase 1** | RBAC `require_min_role` hardening + `rmcp` Streamable HTTP server (`/mcp`) + `ub_pat_*` auth + 20 domain-action tools (using existing backend APIs; `exec`/`dns_*` wired cleanly in Phase 2) + Resources + Prompts + `skills/upberth/` + `GET /api/v1/mcp/skill` | `cargo test -p upberth-server`, RBAC unit tests (viewer rejected on mutations), MCP initialize/tools-list/call integration test over HTTP with PAT, secret masking tests, skill HTTP format tests |
| **Phase 2** | Upgrade `ExecTask` protocol/agent (timeout + safe UTF-8 split stdout/stderr + `pending_exec_tasks`) + `POST /api/v1/applications/{id}/exec` + move DNS status/verify & Domain Connect proxy into `upberth-server` + enable live MCP actions | `cargo test --workspace`, unit tests for UTF-8 truncation/timeout/Cloudflare CIDR matching/URL validation, end-to-end tool call verification against local agent |
| **Phase 3** | Migration `0027_oauth_mcp.sql` + OAuth 2.1/PKCE/DCR/RFC 9728/8414 endpoints + `ub_oauth_*` auth in `AuthUser` & workspace switching + `/oauth/authorize` + **Settings → MCP** in `apps/web` | OAuth PKCE S256 + refresh rotation + replay-revocation unit/integration tests, workspace switch tests, `bun run build` / Playwright E2E check for `/oauth/authorize` and `/settings/mcp` |

## 9. Key Risks & Mitigations

- **`rmcp` crate API / MSRV drift**: Pin exact `rmcp` version compatible with Axum 0.8 and Rust 1.85+ (verify during Phase 1 `cargo check` before building all 20 tools).
- **Large tool schema context overhead**: Group into 20 domain-action tools with concise descriptions and tight JSON schemas; return compact summaries for list actions and bounded log tails.
- **Cross-workspace data leaks**: Strictly use `workspace/nodes` and `sess.workspace.id` scoping in every MCP tool; never call unauthenticated `list_nodes`.
- **OAuth redirect / token abuse**: Enforce strict redirect URI validation (HTTPS or loopback only), mandatory `PKCE S256`, hashed-only token storage, refresh-token family rotation, and immediate live RBAC lookup on every call.
- **Secret leakage into LLM context**: Mask by default on all secret-bearing reads; require explicit `reveal: true` and audit-log reveals.
- **Active WIP conflicts**: Re-read `lib.rs`, `ports.rs`, and `0026_compose_port_overrides.sql` before editing so MCP wraps the live port-conflict routes cleanly without clobbering uncommitted work.
