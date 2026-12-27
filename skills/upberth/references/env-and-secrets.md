# Environment Variables, Secrets, Service Links & Registries

## Secret Masking Policy

- `upberth_app_config(action: "env_list")`, `upberth_projects(action: "shared_env_list")`, and `upberth_services(action: "connection")` **mask secret values by default** (`reveal: false`).
- Masked items include `masked: true` and placeholder value `"••••••••"`.
- Pass `reveal: true` only when the user explicitly requests the plaintext secret or an operation truly requires inspecting it. Every reveal is recorded in `audit_logs`.
- One-time generation actions (`upberth_api_keys.create`, `upberth_nodes.enroll_token`, `upberth_applications.rotate_webhook_secret`) return the generated secret once with `sensitive: true`.

## Env Precedence

1. **Project Shared Env** (`upberth_projects` → `shared_env_set`) — inherited by apps in that project/environment.
2. **Service Links** (`upberth_app_config` → `service_link_create`) — injects connection env vars from a managed service.
3. **Application Env** (`upberth_app_config` → `env_set` / `env_bulk_set`) — overrides shared defaults.

## Helpful Patterns

- Before adding env vars on a newly linked repo, call `upberth_app_config(action: "env_suggestions", application_id: "...")` to discover keys referenced by `.env.example` / Compose / Dockerfile.
- Use `env_bulk_set` when setting multiple variables at once.
- Configure private image pulls (GHCR, Docker Hub, ECR, Harbor) via `upberth_registries(action: "create")`.
- Never log or paste revealed secrets back into git files or unrelated tool calls.
