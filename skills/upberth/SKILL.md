---
name: upberth
description: Operate, deploy, configure, monitor, and administer Upberth PaaS & Server Manager workspaces via the Upberth MCP server. Use when managing Upberth nodes, projects, applications, Docker Compose stacks, templates, env vars, domains, Caddy routes, Tailscale sidecars, managed databases/services, backups, GitHub/Git sources, registries, alerts, uptime checks, workspaces, team RBAC, API keys, audit logs, or system updates.
---

# Upberth MCP Operator Skill

Use this skill whenever you are connected to an Upberth Control Plane over MCP (`https://<host>/mcp`). Upberth exposes **20 domain-action tools**, **MCP resources**, and **workflow prompts** covering every operational feature except human account credential lifecycle (login, password reset, TOTP 2FA).

## Quick Mental Model

- **Workspace-scoped:** Every API call operates inside the active workspace (`upberth_workspaces`).
  - `ub_pat_*` API keys are bound to a single workspace and role.
  - OAuth 2.1 tokens (`ub_oauth_*`) can switch workspaces with `upberth_workspaces(action: "switch", workspace_id: "...")`.
- **RBAC roles:** `viewer` (read/logs) < `developer` (deploy, env, apps, services, nodes ops, ports, cron, uptime, git, registries) < `admin` (members, invitations, domain settings, mTLS/agent/system updates, audit export) < `owner` (promote to owner, last-owner protection).
- **Secrets are masked by default:** `env_list`, `shared_env_list`, and managed service `connection` mask secrets unless you pass `reveal: true`. Only request `reveal: true` when the user explicitly needs the plaintext value or a task cannot proceed without it. Every reveal is audit-logged.
- **No extra confirmation layer on MCP:** Mutations execute immediately according to the token's role. For high-impact actions (`delete`, `prune`, `restore`, `container_action: "remove"`, `fans_control`, `updates_head`, `updates_agents`, `migrate`, `exec`), verify the target ID/name first and confirm intent with the user before calling.
- **Interactive PTY shells:** MCP `upberth_app_runtime(action: "exec")` runs bounded non-interactive one-shot commands (default 30s, max 300s, 64 KiB cap per stream). For interactive terminal sessions, instruct the user to run `upberth exec <app_id> [--service <name>]` via the CLI.

## Tool Map (20 Domain-Action Tools)

| Domain | Tool | Key Actions |
| --- | --- | --- |
| System & Updates | `upberth_system` | `health`, `version`, `updates_status`, `updates_check`, `updates_settings_get`, `updates_settings_update`, `updates_head`, `updates_agents`, `updates_history` |
| Workspaces | `upberth_workspaces` | `list`, `create`, `switch`, `onboarding_update` |
| Team & RBAC | `upberth_members` | `list`, `update_role`, `remove`, `invitations_list`, `invitation_create`, `invitation_accept` |
| API Keys | `upberth_api_keys` | `list`, `create`, `revoke` |
| Audit Logs | `upberth_audit` | `list`, `export` |
| Nodes | `upberth_nodes` | `list`, `enroll_token`, `update_agent`, `mtls_cert_bind`, `metrics`, `routes`, `proxy_reconcile`, `proxy_control`, `tailscale_control`, `cleanup_policy_get`, `cleanup_policy_set`, `prune` |
| Node Host | `upberth_node_host` | `containers_list`, `container_action`, `fans_get`, `fans_control`, `fan_curves_get`, `fan_curves_set`, `ports_list`, `ports_check`, `ports_suggest` |
| Projects & Shared Env | `upberth_projects` | `list`, `get`, `create`, `update`, `delete`, `environments_list`, `environment_create`, `environment_delete`, `shared_env_list`, `shared_env_set`, `shared_env_delete` |
| Applications | `upberth_applications` | `list`, `get`, `create`, `update`, `delete`, `build_file`, `compose_services`, `diff`, `previews`, `migrate`, `compose_ports_parse`, `compose_ports_set`, `rotate_webhook_secret` |
| Runtime & Exec | `upberth_app_runtime` | `deploy` (supports `wait`, `timeout_secs` ≤ 600), `deployments_list`, `rollback`, `container_action`, `exec` |
| App Config | `upberth_app_config` | `env_list`, `env_set`, `env_bulk_set`, `env_delete`, `env_suggestions`, `volumes_list`, `volume_upsert`, `volume_delete`, `service_links_list`, `service_link_create`, `service_link_delete`, `tailscale_sidecar_get`, `tailscale_sidecar_set`, `tailscale_sidecar_delete` |
| App Jobs | `upberth_app_jobs` | `cron_list`, `cron_create`, `cron_delete`, `cron_run`, `volume_backups_list`, `volume_backup_create`, `volume_backup_run` |
| Routes & Domains | `upberth_routes_domains` | `routes_list`, `route_create`, `route_update`, `route_delete`, `domain_settings_get`, `domain_settings_set`, `detect_ip`, `dns_status`, `dns_verify`, `domain_connect_status`, `domain_connect_sign` |
| Templates | `upberth_templates` | `list`, `get`, `check_ports`, `deploy` |
| Managed Services | `upberth_services` | `list`, `get`, `create`, `update`, `delete`, `connection`, `container_action` |
| Deployments | `upberth_deployments` | `list`, `history`, `get`, `logs` |
| S3 Backups | `upberth_backups` | `policies_list`, `policy_create`, `policy_delete`, `policy_run`, `runs_list`, `restore` |
| Git & GitHub | `upberth_git` | `connections_list`, `connection_create_pat`, `connection_delete`, `app_manifest`, `app_exchange`, `installation_set`, `sync`, `repos_list`, `repo_inspect`, `deploy_keys_list`, `deploy_key_create`, `deploy_key_delete` |
| Registries | `upberth_registries` | `list`, `create`, `delete` |
| Observability | `upberth_observability` | `alert_rules_*`, `alert_events_*`, `incidents_list`, `uptime_checks_*`, `notification_channels_*` |

## MCP Resources & Prompts

- **Resources:** `upberth://skill`, `upberth://skill/{section}`, `upberth://templates`, `upberth://workspace/overview`, `upberth://system/version`
- **Prompts:** `deploy-app`, `debug-unhealthy-app`, `onboard-node-and-domain`, `backup-and-restore-check`

## Reference Guides

Load the relevant reference when working on a multi-step task:
- Client setup (Claude Code, Codex, Cursor, Antigravity, claude.ai, ChatGPT): [references/clients.md](references/clients.md)
- Deployments, Compose, templates, ports, rollback & exec: [references/deploy-and-runtime.md](references/deploy-and-runtime.md)
- Env vars, secrets, shared env, service links & registries: [references/env-and-secrets.md](references/env-and-secrets.md)
- Domains, Caddy routes, DNS verify, Domain Connect & Tailscale: [references/domains-and-networking.md](references/domains-and-networking.md)
- Nodes, host containers, cleanup, fans, backups, alerts & updates: [references/ops-backups-and-alerts.md](references/ops-backups-and-alerts.md)

## Golden Operating Rules

1. **Orient first:** Read `upberth://workspace/overview` or call `upberth_system(action: "health")` + `upberth_nodes(action: "list")` before planning changes.
2. **Always check ports before deploying Compose/templates:** Call `upberth_templates(action: "check_ports")` or `upberth_node_host(action: "ports_check")` to avoid host port collisions.
3. **Preview before deploying:** Use `upberth_applications(action: "diff")` and `upberth_app_config(action: "env_suggestions")` before triggering a production deploy.
4. **Use bounded waits:** Call `upberth_app_runtime(action: "deploy", wait: true, timeout_secs: 300)` to stream progress; if `timed_out: true`, poll `upberth_deployments(action: "get")` and `logs`.
5. **Respect truncation flags:** Check `truncated`, `stdout_truncated`, `stderr_truncated`, and `timed_out` on logs/exec outputs before assuming nothing else happened.
