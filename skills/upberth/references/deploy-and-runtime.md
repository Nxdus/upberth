# Deployments, Templates, Compose, Ports & Runtime Exec

## Standard Deployment Workflow

1. Check workspace state: `upberth_nodes(action: "list")` and `upberth_projects(action: "list")`.
2. Inspect target app: `upberth_applications(action: "get", application_id: "...")`.
3. Review pending changes: `upberth_applications(action: "diff", application_id: "...")`.
4. For Docker Compose apps, check services & port overrides:
   - `upberth_applications(action: "compose_services", application_id: "...")`
   - `upberth_applications(action: "compose_ports_parse", application_id: "...")`
   - `upberth_node_host(action: "ports_check", node_id: "...", ports: [...])`
5. Deploy with bounded wait:
   - `upberth_app_runtime(action: "deploy", application_id: "...", wait: true, timeout_secs: 300)`
   - Progress notifications stream as deployment phases transition.
   - If `timed_out: true`, poll `upberth_deployments(action: "get", deployment_id: "...")` and `logs`.
6. Verify health & routes:
   - `upberth_app_runtime(action: "container_action", application_id: "...", container_action: "inspect")`
   - `upberth_routes_domains(action: "routes_list", application_id: "...")`

## One-Click Templates (88 Catalog Entries)

1. Search catalog: `upberth_templates(action: "list", query: "postgres")` (or read `upberth://templates`).
2. Check host port conflicts before deploying: `upberth_templates(action: "check_ports", template_id: "...", node_id: "...")`.
3. If conflicts exist, suggest free ports via `upberth_node_host(action: "ports_suggest", node_id: "...", port: 8080, count: 1)` and pass `port_overrides`.
4. Deploy: `upberth_templates(action: "deploy", template_id: "...", ...)`.

## Debugging Unhealthy Apps & Rollbacks

1. `upberth_deployments(action: "list", application_id: "...")` — inspect latest deployment status.
2. `upberth_deployments(action: "logs", deployment_id: "...", tail: 200)` — inspect build/startup logs.
3. `upberth_app_runtime(action: "container_action", application_id: "...", container_action: "logs", tail: 200)`.
4. `upberth_app_runtime(action: "container_action", application_id: "...", container_action: "stats")`.
5. If a bad deploy broke production, roll back to the last healthy deployment:
   - `upberth_app_runtime(action: "rollback", application_id: "...", deployment_id: "<last_good_id>")`

## One-Shot Exec vs Interactive CLI

- **Non-interactive one-shot command:**
  `upberth_app_runtime(action: "exec", application_id: "...", command: "env | sort", service: "web", timeout_secs: 30)`
  - Limits: `timeout_secs` default `30`, max `300`.
  - Output: separate `stdout` and `stderr`, each capped at `64 KiB` (`stdout_truncated`, `stderr_truncated`).
- **Interactive shell (PTY):** Not supported inside MCP. Tell the user to run:
  `upberth exec <app_id> [--service <name>] [--shell /bin/sh]`
