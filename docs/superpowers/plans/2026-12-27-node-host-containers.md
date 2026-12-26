# Node Host Containers Management Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a `Containers` tab on each Node detail page so operators can inspect every Docker container on a node, detect host bind-mount/port conflicts, read logs, and safely start/stop/restart/remove unmanaged or orphaned containers and Compose stacks (with opt-in named volume removal).

**Architecture:** Extend `upberth-protocol` with typed `ListHostContainers`/`HostContainersResult` and `HostContainerControl`/`HostContainerControlResult` messages (keeping `PROTOCOL_VERSION = 1`). Implement Docker inspection, triple-layer core protection, and exclusive named-volume removal in `crates/upberth-agent/src/host_containers.rs`. Add workspace-scoped classification (including `other_workspace` protection and `upberth-ts-<12-hex>` sidecar lookup), conflict detection, RBAC, and audit logging in `crates/upberth-server/src/host_containers.rs`. Render the grouped `Containers` tab with filter pills, conflict alert banner, logs dialog, and remove confirmation dialog in `apps/web/components/node-containers-panel.tsx`.

**Tech Stack:** Rust (`axum`, `tokio`, `serde`, `uuid`, `sqlx`), Next.js App Router, React, TypeScript, Tailwind CSS, Shadcn UI (`base-vega`).

**Spec:** `docs/superpowers/specs/2026-12-27-node-host-containers-design.md`

## Global Constraints

- Keep `PROTOCOL_VERSION = 1` (additive `ServerMessage` / `AgentMessage` variants only).
- Never return `Config.Env` (container secrets/env vars) from `list_host_containers`.
- Protect `upberth-proxy`, `upberth-server*`, `upberth-web*`, `upberth-postgres*`, `upberth-updater*`, any container whose image starts with `ghcr.io/nxdus/upberth-` or contains `/upberth-server`, `/upberth-web`, `/upberth-updater`, `/upberth-agent`, and any container sharing a `compose_project` with a protected Head container — enforce at UI, server (`403`), and agent layers.
- Do **not** hard-protect `upberth-ts-<12-hex>` or treat `upberth-ingress-*` as a container; classify active `upberth-ts-<12-hex>` sidecars as `managed` via `app_tailscale_sidecars` and deleted-app ones as `orphaned`.
- Cross-check `list_node_workspace_ids(node_id)` on the server; classify active containers belonging to *other* workspaces as `other_workspace` (opaque, no owner metadata, `403` on logs and all mutations).
- Return `409 Conflict` for **all** mutating actions (`start | stop | restart | remove`) targeting a `managed` container or a `ComposeProject` containing any `managed` container.
- Require `crate::phase3::require_infrastructure_editor(&sess.role)` (`developer`, `admin`, `owner`; `403` for `viewer`) for `start | stop | restart | remove` on `orphaned` / `external` targets.
- Opt-in `remove_volumes` defaults to `false`; remove **only** `Mount.Type == "volume"` named volumes not mounted by any remaining container via explicit `docker volume rm -- <vol>` (never `docker rm -v`, never touch host `bind` mounts).
- Validate container names and Compose project names against `^[a-zA-Z0-9][a-zA-Z0-9_.-]*$` and pass `--` before positional names where supported.
- Ignore `/var/run/docker.sock`, `/etc/localtime`, `/etc/timezone`, `/proc`, `/sys` in bind-mount conflict detection.
- Do not add new Next.js API route files — use the existing catch-all proxy `apps/web/app/api/upberth/[...path]/route.ts`.
- Leave unrelated workspace files untouched (`apps/web/components/create-application-dialog.tsx`, `.agents/`, `skills-lock.json`).

## Review Focus

1. **Custom Head Compose project name** (e.g. `my-head-stack` instead of `upberth`): dynamic `protected_projects` must still protect `my-head-stack`'s `postgres` container even though its image is `postgres:17-alpine`. (Tested in Task 2.)
2. **Mixed Compose project during stack action**: a `ComposeProject` target containing even one `upberth_core`, `other_workspace`, or `managed` container alongside an `orphaned` one must reject the whole stack mutation (`403` / `409` / agent refusal). (Tested in Tasks 2 and 3.)
3. **Shared named volume on `remove_volumes: true`**: if container A (being removed) and container B (staying) both mount named volume `shared-data`, `shared-data` must appear in `skipped_volumes` and must NOT be passed to `docker volume rm`. (Tested in Task 2.)
4. **System bind mount false positives & trailing slashes**: two containers mounting `/var/run/docker.sock` must produce zero conflicts, while `/data/seaweedfs` and `/data/seaweedfs/` must be normalized and flagged as a single `bind_mount` conflict. (Tested in Task 3.)
5. **Cross-workspace data leak & deletion guard**: an active container or `upberth-ts-<12-hex>` sidecar owned by Workspace B on a node visible to Workspace A must be classified as `other_workspace`, omit owner name/ID/image details, and return `403` on both `logs` and mutating actions. (Tested in Task 3.)

---

## File Structure

- Modify: `crates/upberth-protocol/src/lib.rs` — additive typed host container wire messages and serde roundtrip test.
- Create: `crates/upberth-agent/src/host_containers.rs` — Docker listing (no env vars), core/dynamic-project protection, identifier validation, logs, start/stop/restart, and explicit named-volume removal.
- Modify: `crates/upberth-agent/src/main.rs` — register `mod host_containers;` and handle `ListHostContainers` / `HostContainerControl`.
- Modify: `crates/upberth-server/src/state.rs` — add `pending_host_containers` and `pending_host_container_controls` oneshot maps + register/resolve helpers.
- Modify: `crates/upberth-server/src/ws.rs` — resolve `HostContainersResult` and `HostContainerControlResult`.
- Modify: `crates/upberth-server/src/tailscale_sidecar.rs` — add `list_for_workspace(workspace_id)` on `TailscaleSidecarStore`.
- Create: `crates/upberth-server/src/host_containers.rs` — `GET /api/v1/nodes/{id}/containers`, `POST /api/v1/nodes/{id}/containers/action`, classification (`upberth_core` / `managed` / `other_workspace` / `orphaned` / `external`), conflict detection, RBAC, guards, and audit logging.
- Modify: `crates/upberth-server/src/lib.rs` — register `pub mod host_containers;` and both node container routes.
- Modify: `apps/web/lib/control-plane.ts` — TypeScript interfaces and `fetchNodeContainers` / `runNodeContainerAction` helpers.
- Create: `apps/web/components/node-containers-panel.tsx` — `Containers` tab UI with filters, conflict banner, grouped Compose/standalone rows, Logs dialog, and Remove confirmation dialog with opt-in `remove_volumes` checkbox.
- Modify: `apps/web/components/node-detail-panel.tsx` — add `"containers"` to `NodeDetailSection`, `NODE_SECTION_LABELS`, `NODE_SECTIONS`, and render `<NodeContainersPanel />`.
- Modify: `apps/web/components/dashboard-shell.tsx` — add `"containers"` to `VALID_NODE_SECTIONS`.

---

### Task 1: Typed Protocol Messages (`upberth-protocol`)

**Files:**
- Modify: `crates/upberth-protocol/src/lib.rs`

**Interfaces:**
- Produces:
  - `ServerMessage::ListHostContainers { request_id: Uuid }`
  - `AgentMessage::HostContainersResult(HostContainersResponse)`
  - `ServerMessage::HostContainerControl(HostContainerControlCommand)`
  - `AgentMessage::HostContainerControlResult(HostContainerControlResponse)`
  - `HostContainerMount`, `HostContainerPort`, `HostContainerInfo`, `HostContainersResponse`
  - `HostContainerControlAction` (`Start | Stop | Restart | Logs | Remove`, `parse(&str) -> Option<Self>`, `as_str(&self) -> &'static str`)
  - `HostContainerControlTarget` (`Container { container_name: String } | ComposeProject { project_name: String }`)
  - `HostContainerControlCommand` (`request_id`, `target`, `action`, `#[serde(default)] remove_volumes: bool`)
  - `HostContainerControlResponse` (`request_id`, `success`, `output`, `removed_containers`, `removed_volumes`, `skipped_volumes`, `error`)

- [ ] **Step 1: Write failing roundtrip test in `crates/upberth-protocol/src/lib.rs`**
  Add `host_container_messages_roundtrip_serde` asserting JSON roundtrip for `ListHostContainers`, `HostContainersResult`, `HostContainerControl` (both `Container` and `ComposeProject` targets, including default `remove_volumes: false`), and `HostContainerControlResult`, while `PROTOCOL_VERSION == 1`.

- [ ] **Step 2: Run test to verify it fails**
  Run: `cargo test -p upberth-protocol host_container_messages_roundtrip_serde`
  Expected: FAIL (missing types/variants).

- [ ] **Step 3: Add the protocol types and enum variants in `crates/upberth-protocol/src/lib.rs`**
  Match the exact `#[serde(rename_all = "snake_case")]` and `#[serde(default, skip_serializing_if = "Option::is_none")]` conventions already used in the file. Keep `PROTOCOL_VERSION = 1`.

- [ ] **Step 4: Run `cargo test -p upberth-protocol`**
  Expected: PASS (all protocol tests green).

- [ ] **Step 5: Commit**
  `git add crates/upberth-protocol/src/lib.rs && git commit -m "feat(protocol): add typed host container management messages"`

---

### Task 2: Agent Host Containers Module (`upberth-agent`)

**Files:**
- Create: `crates/upberth-agent/src/host_containers.rs`
- Modify: `crates/upberth-agent/src/main.rs`

**Interfaces:**
- Consumes: Task 1 protocol types.
- Produces:
  - `pub async fn list_host_containers(request_id: Uuid) -> HostContainersResponse`
  - `pub async fn control_host_containers(cmd: HostContainerControlCommand) -> HostContainerControlResponse`
  - Pure testable helpers:
    - `pub fn is_valid_docker_name(value: &str) -> bool`
    - `pub fn is_protected_core_container(name: &str, image: &str) -> bool`
    - `pub fn apply_dynamic_core_protection(containers: &mut [HostContainerInfo])`
    - `pub fn partition_named_volumes(all_containers: &[HostContainerInfo], target_names: &HashSet<String>) -> (Vec<String>, Vec<String>)` (returns `(to_delete, skipped_shared)`)

- [ ] **Step 1: Write failing unit tests in `crates/upberth-agent/src/host_containers.rs`**
  Pin these exact cases:
  - `validates_docker_identifiers`: accepts `"upberth-server-1"`, `"app.prod_01"`; rejects `""`, `"-flag"`, `"a/b"`, `"foo;rm -rf /"`, `"foo bar"`.
  - `protects_core_containers_and_not_tailscale_sidecars`: `true` for `upberth-proxy`, `/upberth-server-1`, `upberth-web-1`, `upberth-postgres-1`, `upberth-updater-1`, and image `ghcr.io/nxdus/upberth-server:0.4.1`; `false` for `upberth-ts-0123456789ab` (per-app sidecar), `langkruabiz-app-cb6b2626-seaweedfs-1`, and plain `postgres:17-alpine` named `app-postgres-1`.
  - `dynamic_core_protection_covers_custom_head_compose_project`: a container named `custom-db-1` with image `postgres:17-alpine` and `compose_project: Some("my-head-stack")` gets `is_core_protected = true` when another container in `my-head-stack` matches `upberth-server` image/name; an unrelated `other-stack` `postgres:17-alpine` stays `false`.
  - `partitions_exclusive_vs_shared_named_volumes_and_ignores_bind_mounts`: target A mounts named `vol-only` + named `vol-shared` + bind `/data/seaweedfs`; non-target B mounts named `vol-shared` + bind `/data/seaweedfs` -> `to_delete == ["vol-only"]`, `skipped_shared == ["vol-shared"]`, bind path never included in either list.
  - `parse_inspect_line_omits_env_and_extracts_mounts_ports_health`: parses representative `docker inspect` JSON output (without reading `.Config.Env`) into `HostContainerInfo` with `mount_type`, `source`, `destination`, `name`, `host_ip`, `host_port`, `container_port`, `protocol`, `health`, `compose_project`, `compose_service`.

- [ ] **Step 2: Run test to verify it fails**
  Run: `cargo test -p upberth-agent host_containers`
  Expected: FAIL (module not defined).

- [ ] **Step 3: Implement `crates/upberth-agent/src/host_containers.rs` and wire `main.rs`**
  - `list_host_containers`: `docker ps -a --quiet --no-trunc` (10s timeout) -> `docker inspect --type container --format <json-without-Env> -- <ids...>`, parse, then `apply_dynamic_core_protection`.
  - `control_host_containers`:
    - Validate identifier(s) with `is_valid_docker_name`.
    - Re-inspect all containers on the host to resolve exact targets and dynamic `is_core_protected`.
    - For `ComposeProject`, select all containers with `compose_project == Some(project_name)`; if empty return failure; if any target is `is_core_protected` and action is `Start | Stop | Restart | Remove`, refuse the whole stack action.
    - For `Container`, refuse `Stop | Restart | Remove` when `is_core_protected`.
    - For `Logs` (single container only): `docker logs --timestamps --tail 200 -- <name>` sorted chronologically.
    - For `Start | Stop | Restart`: `docker <action> -- <names...>`.
    - For `Remove`: if `remove_volumes`, call `partition_named_volumes`; run `docker rm -f -- <names...>` (never `-v`); then for each volume in `to_delete`, run `docker volume rm -- <vol>` and record in `removed_volumes` or push to `skipped_volumes` on error.
  - Wire `mod host_containers;` and both `ServerMessage` match arms in `crates/upberth-agent/src/main.rs` (spawning async tasks like `DockerPrune` / `ProxyControl`).

- [ ] **Step 4: Run `cargo test -p upberth-agent`**
  Expected: PASS (all agent tests green).

- [ ] **Step 5: Commit**
  `git add crates/upberth-agent/src/host_containers.rs crates/upberth-agent/src/main.rs && git commit -m "feat(agent): add host container listing, protection, and safe volume removal"`

---

### Task 3: Server API, Classification, Conflict Detection & Guards (`upberth-server`)

**Files:**
- Modify: `crates/upberth-server/src/state.rs`
- Modify: `crates/upberth-server/src/ws.rs`
- Modify: `crates/upberth-server/src/tailscale_sidecar.rs`
- Create: `crates/upberth-server/src/host_containers.rs`
- Modify: `crates/upberth-server/src/lib.rs`

**Interfaces:**
- Consumes: Task 1 protocol types, `AppState`, `AuthUser`, `crate::phase3::require_infrastructure_editor`, `state.repo.list_node_workspace_ids`, `state.repo.list_applications`, `state.repo.list_deployments`, `state.ops.list_services`, `state.sidecars.list_for_workspace`.
- Produces:
  - `GET /api/v1/nodes/{id}/containers` -> `NodeContainersResponse { node_id, containers: Vec<NodeContainerItem>, conflicts: Vec<ContainerConflictSummary> }`
  - `POST /api/v1/nodes/{id}/containers/action` -> `HostContainerControlResponse`
  - `NodeContainerCategory`: `upberth_core | managed | other_workspace | orphaned | external`
  - `NodeContainerItem` (flattens/carries `HostContainerInfo` fields with `image` scrubbed to `""` and `mounts`/`ports` emptied for `other_workspace` items, plus `category`, `owner_type`, `owner_id`, `owner_name`, `conflicts`)
  - `AppState` helpers: `register_pending_host_containers`, `resolve_pending_host_containers`, `register_pending_host_container_control`, `resolve_pending_host_container_control`
  - `TailscaleSidecarStore::list_for_workspace(&self, workspace_id: Uuid) -> Result<Vec<AppSidecarRecord>, String>`

- [ ] **Step 1: Write failing unit tests in `crates/upberth-server/src/host_containers.rs`**
  Pin these exact cases:
  - `classifies_core_managed_other_workspace_orphaned_and_external`:
    - `upberth-proxy` (`is_core_protected: true`) -> `upberth_core`
    - Active compose stack container -> `managed` with `owner_type: Some("application")`, `owner_id`, `owner_name`
    - Active `upberth-ts-<12-hex>` sidecar in current workspace -> `managed` linked to app
    - Deleted app `upberth-ts-<12-hex>` sidecar -> `orphaned`
    - Old `langkruabiz-app-cb6b2626-seaweedfs-1` (compose project `<slug>-<8 hex>`, not active) -> `orphaned`
    - Active container/sidecar in another workspace on same node -> `other_workspace` with `owner_name: None`, `owner_id: None`, `image: ""`, `mounts: []`, `ports: []`
    - Random `nginx:alpine` container `my-nginx` -> `external`
  - `detects_bind_mount_and_port_conflicts_and_ignores_system_paths`:
    - `/data/seaweedfs` and `/data/seaweedfs/` across 2 containers -> 1 normalized `bind_mount` conflict
    - `/var/run/docker.sock`, `/etc/localtime`, `/etc/timezone` across 2 containers -> 0 conflicts
    - Running containers publishing `0.0.0.0:8080/tcp` and `127.0.0.1:8080/tcp` -> 1 `port` conflict; stopped container on same port -> 0 port conflicts
  - `action_guards_enforce_rbac_core_managed_and_cross_workspace`:
    - `viewer` calling `start`/`stop`/`restart`/`remove` on `orphaned` -> `403`
    - `viewer` calling `logs` on `orphaned` / `upberth_core` -> allowed (dispatched)
    - Any role calling `logs` or `remove` on `other_workspace` (or stack containing one) -> `403`
    - Any role calling `stop`/`restart`/`remove` on `upberth_core` (or stack containing one) -> `403`
    - Any role calling `start`/`stop`/`restart`/`remove` on `managed` (or stack containing one) -> `409 Conflict`
    - `developer`/`admin`/`owner` calling `remove` with `remove_volumes: true` on `orphaned` stack -> allowed and records audit log `node.host_container.remove`

- [ ] **Step 2: Run test to verify it fails**
  Run: `cargo test -p upberth-server host_containers`
  Expected: FAIL (module not defined).

- [ ] **Step 3: Implement `state.rs`, `ws.rs`, `tailscale_sidecar.rs`, `host_containers.rs`, and wire `lib.rs`**
  - Add pending maps and resolve helpers in `state.rs` and `ws.rs`.
  - Add `list_for_workspace` to `TailscaleSidecarStore` (both Postgres and in-memory backends).
  - Verify `node_id` belongs to `sess.workspace.id` (`404` if not enrolled/bootstrap in workspace; in in-memory mode also check `state.nodes`).
  - Re-fetch host containers from the agent inside `POST .../containers/action` before dispatching mutations so server-side guards never trust stale or forged client payloads.
  - Register `GET /api/v1/nodes/{id}/containers` and `POST /api/v1/nodes/{id}/containers/action` in `crates/upberth-server/src/lib.rs`.
  - Write audit log `node.host_container.<action>` on every mutating call with target, `remove_volumes`, `removed_containers`, `removed_volumes`, and `skipped_volumes`.

- [ ] **Step 4: Run `cargo test -p upberth-server`**
  Expected: PASS (all server tests green, including Task 3 tests and existing WebSocket race test).

- [ ] **Step 5: Commit**
  `git add crates/upberth-server/src/state.rs crates/upberth-server/src/ws.rs crates/upberth-server/src/tailscale_sidecar.rs crates/upberth-server/src/host_containers.rs crates/upberth-server/src/lib.rs && git commit -m "feat(server): add node host container classification, conflict detection, and guarded actions"`

---

### Task 4: Web UI `Containers` Tab (`apps/web`)

**Files:**
- Modify: `apps/web/lib/control-plane.ts`
- Create: `apps/web/components/node-containers-panel.tsx`
- Modify: `apps/web/components/node-detail-panel.tsx`
- Modify: `apps/web/components/dashboard-shell.tsx`

**Interfaces:**
- Consumes: `GET /api/upberth/nodes/{id}/containers` and `POST /api/upberth/nodes/{id}/containers/action` via the existing catch-all proxy.
- Produces:
  - `NodeContainersResponse`, `NodeContainerItem`, `NodeContainerCategory`, `ContainerConflictSummary`, `HostContainerControlResponse` in `apps/web/lib/control-plane.ts`
  - `<NodeContainersPanel nodeId={...} nodeOnline={...} canManage={...} />`
  - `"containers"` section in `NodeDetailSection`, `NODE_SECTION_LABELS`, `NODE_SECTIONS`, and `VALID_NODE_SECTIONS`.

- [ ] **Step 1: Add TypeScript types and API helpers to `apps/web/lib/control-plane.ts`**
  Match the exact JSON shape returned by Task 3.

- [ ] **Step 2: Create `apps/web/components/node-containers-panel.tsx`**
  - Toolbar: filter pills (`All`, `Unmanaged`, `Managed`, `Core`) + `Refresh` button.
  - Conflict alert banner when `conflicts.length > 0`, showing each path/port and the colliding container names.
  - Grouped sections:
    1. **Unmanaged / Orphaned** (expanded by default): group Compose containers by `compose_project` with `[Stop all]` and `[Remove stack]`; render standalone containers beneath. Each row shows name, image, status/health badge, `orphaned`/`external` badge, published host ports, mounts (`bind` vs `volume`, warning icon on conflicts), and `[Logs] [Start/Stop/Restart] [Remove]` (mutating buttons hidden when `!canManage`).
    2. **Managed**: grouped with `[Open app]` / `[Open service]` link and `[Logs]` only (no mutating buttons).
    3. **Other Workspace**: compact opaque section showing name/state and `Protected (Other Workspace)` badge with no buttons.
    4. **Upberth Core**: compact/collapsible section showing `Protected` badge and `[Logs]` only.
  - **Logs dialog**: calls `action: "logs"`, shows scrollable monospace log output with `Copy` and `Refresh`.
  - **Remove confirm dialog**: lists exact container name(s) to remove; lists host `bind` mounts under **"Will NOT be deleted"**; renders an opt-in unchecked checkbox **"Also delete unused named Docker volumes"** displaying candidate named volume names (and noting shared volumes will be skipped); shows toast summarizing removed containers, removed volumes, and skipped volumes, then refreshes the list.

- [ ] **Step 3: Wire `"containers"` into `node-detail-panel.tsx` and `dashboard-shell.tsx`**
  Place `"containers"` between `"resources"` and `"proxy"`. Pass `canManage` based on workspace role (`developer`, `admin`, `owner`).

- [ ] **Step 4: Run web checks**
  Run: `cd apps/web && bun run typecheck && bun run lint && bun run build`
  *(Use whichever scripts exist in `apps/web/package.json`.)*
  Expected: PASS with zero errors.

- [ ] **Step 5: Commit**
  `git add apps/web/lib/control-plane.ts apps/web/components/node-containers-panel.tsx apps/web/components/node-detail-panel.tsx apps/web/components/dashboard-shell.tsx && git commit -m "feat(web): add Containers tab on node detail page"`

---

### Task 5: End-to-End Verification & Self-Review

- [ ] **Step 1: Run full workspace Rust tests**
  Run: `cargo test --workspace`
  Expected: PASS.
- [ ] **Step 2: Run web build check**
  Run: `bun run build` in `apps/web`
  Expected: PASS.
- [ ] **Step 3: Review `git diff --stat main`**
  Confirm no stray files (`apps/web/components/create-application-dialog.tsx`, `.agents/`, `skills-lock.json`) were staged or modified.
