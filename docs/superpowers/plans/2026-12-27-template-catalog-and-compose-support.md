# Template Catalog & Inline Compose Support Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Enable Upberth to host a large, curated one-click catalog (including multi-container Docker Compose templates from Coolify/Dokploy patterns) without hardcoding everything in Rust or requiring a Git repository for inline Compose stacks.

**Architecture:** Split template metadata out of `crates/upberth-server/src/templates.rs` into a validated external JSON catalog, extend `AppTemplate` and `DeployCommand` to carry optional inline Compose YAML (plus sidecar config files) with placeholder substitution (`secret`, `domain`, `url`), and route multi-container stacks through `upberth-agent`'s existing `BuildStrategy::Compose` executor without cloning a Git repo.

**Tech Stack:** Rust (`axum`, `serde`, `serde_json`, `upberth-protocol`, `upberth-server`, `upberth-agent`), SQLite/Postgres migrations (`sqlx`), Next.js 16 / React 19 / TypeScript (`apps/web`).

## Global Constraints

- Preserve existing `PrebuiltImage` single-container templates and API responses backward-compatibly (`GET /api/upberth/templates`, `POST /api/upberth/templates/:id/deploy`).
- Reject unsafe host capabilities in imported/catalog Compose templates by default (`privileged: true`, `network_mode: host`, `cap_add: [SYS_ADMIN|NET_ADMIN]`, arbitrary host binds outside explicit allowlist like `/var/run/docker.sock`).
- Keep `DeployCommand` wire compatibility across rolling agent upgrades using `#[serde(default, skip_serializing_if = ...)]`.
- Keep generated secrets encrypted at rest via `state.secrets.encrypt(...)` and returned once in `DeployTemplateResponse.generated_secrets`.
- Curate and deduplicate entries across Coolify (407 YAML files) and Dokploy (853 entries) instead of blindly importing unverified forks, legacy variants, or non-HTTP game/VPN stacks.

## Review Focus

- **Inline Compose path traversal:** A sidecar config file entry with `../` or an absolute path must be rejected before writing to disk on the agent.
- **Rolling upgrade / older agent:** Deploying an inline Compose template to an agent that does not advertise inline Compose support must return an explicit error instead of falling back to `clone_git_repo`.
- **Missing or invalid domain for `SERVICE_URL`/`SERVICE_FQDN`:** Deploying a Compose template without specifying a domain when required by a placeholder must either return `400 Bad Request` or clearly mark the domain field required in the UI.
- **Duplicate/variant ID collisions:** Importing templates that share names under different IDs (e.g., `stirling-pdf` vs `stirling`) must flag duplicates for human review rather than silently creating two entries.
- **Redeploy & rollback parity:** An application created from an inline Compose template must persist its rendered Compose file / template reference so subsequent redeploys work without requiring a Git URL.

---

### Task 1: Externalize Single-Container Catalog Schema & Validation

**Files:**
- Create: `crates/upberth-server/templates/catalog.json`
- Modify: `crates/upberth-server/src/templates.rs`
- Test: `crates/upberth-server/src/templates.rs` (unit tests)

**Interfaces:**
- Produces: `pub fn catalog() -> Vec<AppTemplate>` backed by `include_str!("../templates/catalog.json")` parsed once via `std::sync::OnceLock`, with owned `String` fields instead of `&'static str`.
- Produces: `TemplateKind` enum (`PrebuiltImage`, `InlineCompose`) with `#[serde(default)]` defaulting to `PrebuiltImage`.

- [ ] **Step 1: Add failing unit tests for JSON catalog loading and schema invariants**

Assert that `catalog()` loads non-empty entries, has unique `id` values, valid `container_port > 0`, `healthcheck_path` starting with `/`, non-empty `image` for `PrebuiltImage`, and valid `volume.mount_path` starting with `/`.

- [ ] **Step 2: Run test to verify failure**

Run: `cargo test -p upberth-server template_catalog`
Expected: FAIL until `catalog.json` and loader are wired up.

- [ ] **Step 3: Move existing catalog entries into `crates/upberth-server/templates/catalog.json` and load them via `OnceLock`**

Preserve exact JSON output shape of `GET /api/upberth/templates`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p upberth-server template_catalog`
Expected: PASS.

---

### Task 2: Extend Protocol & Agent for Inline Compose Deployment

**Files:**
- Modify: `crates/upberth-protocol/src/lib.rs`
- Modify: `crates/upberth-agent/src/deployer.rs`
- Test: `crates/upberth-agent/src/deployer.rs`

**Interfaces:**
- Consumes: `DeployCommand` in `crates/upberth-protocol/src/lib.rs`
- Produces:
  - `pub struct InlineComposeFile { pub path: String, pub content: String }`
  - `DeployCommand.inline_compose: Option<String>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`)
  - `DeployCommand.inline_compose_files: Vec<InlineComposeFile>` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`)
  - Helper `materialize_inline_compose(root: &Path, compose_yaml: &str, files: &[InlineComposeFile]) -> Result<PathBuf, String>`

- [ ] **Step 1: Write failing unit tests for `materialize_inline_compose`**

Test happy path (writes `docker-compose.yml` + nested sidecar file like `config/settings.yml`) and path-traversal rejection (`../escape.yml`, `/etc/passwd`, empty path).

- [ ] **Step 2: Run agent tests to verify failure**

Run: `cargo test -p upberth-agent materialize_inline_compose`
Expected: FAIL (function not defined).

- [ ] **Step 3: Add protocol structs and agent inline Compose branch**

In `BuildStrategy::Compose` inside `crates/upberth-agent/src/deployer.rs`, when `cmd.inline_compose.is_some()`, call `materialize_inline_compose` instead of `clone_git_repo`, force `compose_file = "docker-compose.yml"`, and run the existing `docker compose -p <project> -f docker-compose.yml --env-file ... up -d --remove-orphans` and Caddy route reconciliation.

- [ ] **Step 4: Run protocol and agent tests**

Run: `cargo test -p upberth-protocol; cargo test -p upberth-agent`
Expected: PASS.

---

### Task 3: Persist Inline Compose Templates in Control Plane & Deploy Flow

**Files:**
- Create: `crates/upberth-server/migrations/XXXX_inline_compose_templates.sql`
- Modify: `crates/upberth-server/src/models.rs`
- Modify: `crates/upberth-server/src/repo.rs`
- Modify: `crates/upberth-server/src/routes.rs`
- Modify: `crates/upberth-server/src/templates.rs`

**Interfaces:**
- Consumes: `DeployCommand.inline_compose`, `DeployCommand.inline_compose_files` from Task 2
- Produces:
  - Nullable `inline_compose_yaml TEXT` and `inline_compose_files_json TEXT` columns on `applications`
  - `TemplateComposeSpec { yaml: String, files: Vec<InlineComposeFile>, primary_service: String, primary_port: u16, requires_domain: bool }`
  - Placeholder resolver rendering `{{SECRET:KEY}}`, `{{URL:KEY}}`, `{{FQDN:KEY}}` cleanly into env vars + generated secrets (rejecting missing required domain with `400 Bad Request`).

- [ ] **Step 1: Write failing tests for placeholder rendering and missing-domain rejection**

Assert generated secrets are encrypted/stored, `{{FQDN:APP}}` strips scheme and port, and missing domain on `requires_domain: true` returns `400`.

- [ ] **Step 2: Run server tests to verify failure**

Run: `cargo test -p upberth-server template_compose`
Expected: FAIL.

- [ ] **Step 3: Add DB migration, model/repo fields, dispatch wiring in `routes.rs`, and `deploy_template` Compose branch**

Ensure redeploys read `app.inline_compose_yaml` and `app.inline_compose_files` directly from the DB so redeploys never need a Git URL.

- [ ] **Step 4: Run server test suite**

Run: `cargo test -p upberth-server`
Expected: PASS.

---

### Task 4: Frontend Support for Stack Templates & Required Domain

**Files:**
- Modify: `apps/web/lib/api-types.ts`
- Modify: `apps/web/components/app-templates-page.tsx`
- Modify: `apps/web/components/app-template-setup.tsx`
- Test: `apps/web/e2e/deployment.spec.ts`

**Interfaces:**
- Consumes: `AppTemplate.kind?: "prebuilt_image" | "inline_compose"`, `AppTemplate.requires_domain?: boolean`, `AppTemplate.services?: string[]`

- [ ] **Step 1: Add e2e test asserting a Compose stack template displays included services and enforces required domain before deploy**

- [ ] **Step 2: Update `api-types.ts`, `app-templates-page.tsx`, and `app-template-setup.tsx`**

Show a subtle `Stack` indicator for multi-container templates, list service names on the setup screen, and mark Domain required when `requires_domain` is `true`.

- [ ] **Step 3: Verify typecheck, lint, and e2e**

Run: `Set-Location apps/web; bun run typecheck; bun run lint; bun run test:e2e e2e/deployment.spec.ts`
Expected: PASS.

---

### Task 5: Curated Importer & Safety Gate (Coolify / Dokploy -> `catalog.json`)

**Files:**
- Create: `scripts/import-templates.ts` (or `.py` CLI helper)

**Interfaces:**
- Input: local snapshot of Coolify `templates/compose/*.yaml` and/or Dokploy `blueprints/<id>/docker-compose.yml` + `template.toml`
- Output: candidate JSON entries + Markdown audit report (`accepted`, `skipped-privileged`, `skipped-host-network`, `skipped-non-http`, `duplicate-of`)

- [ ] **Step 1: Implement parser with strict safety denylist**

Automatically skip or quarantine templates using `privileged: true`, `network_mode: host`, `SYS_ADMIN`/`NET_ADMIN`, UDP/non-HTTP game/DNS/VPN ports, and unverified external bind mounts.

- [ ] **Step 2: Add duplicate detector (normalized ID + canonical Docker image repo)**

Flag overlap such as `stirling-pdf` vs `stirling` and group DB variants (e.g., `n8n` SQLite vs Postgres+Worker) explicitly instead of importing every permutation blindly.

- [ ] **Step 3: Run importer on curated Wave 1 Compose stacks**

Target top high-demand stacks first (e.g., `immich`, `paperless`, `nextcloud`, `authentik`, `keycloak`, `chatwoot`, `plausible`/`umami`, `supabase`, `ghost`, `wordpress`, `plane`, `outline`, `docmost`, `bookstack`).

- [ ] **Step 4: Smoke-test each accepted template against Docker + Upberth route healthcheck before promoting to `catalog.json`**

Add logo assets under `apps/web/public/template-logos/` with license/attribution entries in `SOURCES.md` (keeping `<LayoutTemplateIcon />` fallback when absent).
