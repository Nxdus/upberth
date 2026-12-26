# Node Host Containers Management — Design

Date: 2026-12-27
Status: Draft (awaiting approval)

## Intent & Why

On managed nodes, Docker containers created outside Upberth or left behind by deleted/recreated deployments (e.g. an orphaned `langkruabiz-app-cb6b2626-*` Compose stack holding `/data/langkruabiz-seaweedfs` and `langkrua-app-8fd9b833`) are invisible in the Upberth dashboard. Operators only discover them when a new deploy fails with a mount/port collision or healthcheck failure, and must SSH in with `sudo docker ps -a`, `docker logs`, and `docker rm -f`.

This feature adds a **Containers** tab on each Node detail page so operators can inspect every Docker container on a node, spot mount/port conflicts, read logs, and safely stop/restart/remove unmanaged or orphaned stacks without leaving Upberth.

## Goals

- List all Docker containers (running and stopped) on a node via the connected `upberth-agent`.
- Classify every container into one of three groups with clear badges:
  - **Core (`upberth_core`)**: Upberth Control Plane, web, updater, database, and proxy (`upberth-proxy`, `upberth-server*`, `upberth-web*`, `upberth-postgres*`, `upberth-updater*`, and any container sharing their Compose project) — **protected** (logs only; stop/restart/remove refused at UI, server, and agent layers).
  - **Managed (`managed`)**: Matches an active application deployment (single container or `compose:<project>`), active PR preview, active per-app Tailscale sidecar (`upberth-ts-<12-hex>`), or managed service in the requesting workspace DB — links directly to the owning app/service. Mutating actions are blocked at both UI and API (`409 Conflict`) so active resources stay managed from their App/Service page.
  - **Other Workspace (`other_workspace`)**: Internal server-side match against any *other* workspace referencing this node (via `list_node_workspace_ids`). Shown as an opaque protected item (no owner name/ID, no logs, no mutating actions; `403 Forbidden`) so operators can never accidentally delete another workspace's running container or leak cross-workspace data.
  - **Unmanaged (`orphaned` or `external`)**: Containers not owned by any active workspace resource. Sub-tag as `orphaned` when they look like a stale Upberth deployment (e.g. `upberth/*` image, `upberth-ts-*` sidecar whose app was deleted, or compose project matching `<slug>-<8-hex>` / `upberth-<uuid>`), otherwise `external`.
- Group Compose containers by `com.docker.compose.project` so operators can act on an entire stack (`Stop all`, `Remove stack`) as well as individual containers (`Logs`, `Start`, `Stop`, `Restart`, `Remove`).
- Detect and surface **host conflicts**: flag when 2+ containers share the same host bind-mount source path or published host TCP/UDP port.
- Provide an **opt-in `remove_volumes` checkbox** when removing a container or stack:
  - Default unchecked (`false`).
  - Removes **only** Docker named volumes (`Mount.Type == "volume"`) that are **not** mounted by any other remaining container on the host.
  - **Never** deletes host bind mounts (e.g. `/data/...`).
- Enforce RBAC (`viewer` can list & view logs; `developer` / `admin` / `owner` can start/stop/restart/remove via `require_infrastructure_editor`) and write audit log entries for all mutating actions.

## Non-Goals

- Full Portainer-style container creation, editing, exec shell, image browser, or network/volume manager.
- Auto-adopting arbitrary external containers into Upberth applications.
- Live WebSocket/SSE streaming of the container list (manual Refresh + auto-refresh after actions matches the existing `Proxy` and `Docker Cleanup` tabs).
- Automatic deletion of orphaned stacks on deploy/app-delete (separate follow-up task).

## Anti-Goals (Failure Conditions)

- Allowing any action (via UI, API, or crafted agent command) to stop or remove `upberth-server`, `upberth-web`, `upberth-postgres`, `upberth-updater`, or `upberth-proxy`.
- Misclassifying or allowing deletion/log inspection of another workspace's active container on a shared node.
- Deleting a host bind-mount directory or a named volume still referenced by another container.
- Exposing container secrets/env vars in the list API response (do **not** return `Config.Env`).

## Constraints

- Reuse the existing authenticated `upberth-server <-> upberth-agent` WebSocket channel and request/response `oneshot` pattern in `AppState`.
- Keep `PROTOCOL_VERSION = 1` (additive `ServerMessage` / `AgentMessage` enum variants; server and agent ship together in releases).
- Work with the existing catch-all Next.js proxy (`apps/web/app/api/upberth/[...path]/route.ts`) — no new Next.js API route files required.
- Respect workspace RBAC and scope `managed` matching strictly to the requesting workspace.

## Approaches Considered

### Approach A — Reuse `ContainerActionResponse` JSON payload
Add list/remove variants returning serialized JSON inside `ContainerActionResponse.output` (similar to `DetectComposeServices`).
- *Trade-off:* Slightly smaller diff in `state.rs` and `ws.rs`, but smuggles untyped JSON strings across the wire and diverges from the repo's typed control messages (`ProxyControl`, `DockerPrune`, `FanControl`, `TailscaleControl`).

### Approach B — Dedicated Typed Protocol Messages (Selected)
Add typed `ListHostContainers` / `HostContainersResult` and `HostContainerControl` / `HostContainerControlResult` messages across `upberth-protocol`, `upberth-server`, and `upberth-agent`.
- *Trade-off:* ~40 extra lines of boilerplate across `protocol`/`state`/`ws`, in exchange for end-to-end Rust type safety, clean shared core-protection checks, and straightforward unit testing for classification, conflict detection, and volume safety.

*(Live-streaming container events over SSE/WS was excluded as unnecessary complexity for an operator cleanup view.)*

## Detailed Design

### 1. Protocol (`crates/upberth-protocol/src/lib.rs`)

Add variants to `ServerMessage` and `AgentMessage`:

- `ServerMessage::ListHostContainers { request_id: Uuid }`
- `AgentMessage::HostContainersResult(HostContainersResponse)`
- `ServerMessage::HostContainerControl(HostContainerControlCommand)`
- `AgentMessage::HostContainerControlResult(HostContainerControlResponse)`

Types:
- `HostContainerMount { mount_type: String /* bind | volume | tmpfs | ... */, source: String, destination: String, name: Option<String>, rw: bool }`
- `HostContainerPort { host_ip: Option<String>, host_port: Option<u16>, container_port: u16, protocol: String }`
- `HostContainerInfo { id: String, name: String, image: String, state: String, status: String, health: Option<String>, created_at: Option<String>, compose_project: Option<String>, compose_service: Option<String>, ports: Vec<HostContainerPort>, mounts: Vec<HostContainerMount>, is_core_protected: bool }`
- `HostContainersResponse { request_id: Uuid, success: bool, containers: Vec<HostContainerInfo>, error: Option<String> }`
- `HostContainerControlAction`: `Start | Stop | Restart | Logs | Remove`
- `HostContainerControlTarget`: `Container { container_name: String } | ComposeProject { project_name: String }`
- `HostContainerControlCommand { request_id: Uuid, target: HostContainerControlTarget, action: HostContainerControlAction, #[serde(default)] remove_volumes: bool }`
- `HostContainerControlResponse { request_id: Uuid, success: bool, output: String, removed_containers: Vec<String>, removed_volumes: Vec<String>, skipped_volumes: Vec<String>, error: Option<String> }`

### 2. Agent (`crates/upberth-agent/src/host_containers.rs`)

New focused module wired from `main.rs` (kept separate from app-scoped `container.rs`):

- **Core protection helper `is_protected_core_container(name, image, compose_project)`**:
  Returns `true` if any of:
  - Name (leading `/` stripped) equals `upberth-proxy` or starts with `upberth-server`, `upberth-web`, `upberth-postgres`, `upberth-updater`.
  - Image (lowercased) starts with `ghcr.io/nxdus/upberth-` or contains `/upberth-server`, `/upberth-web`, `/upberth-updater`, `/upberth-agent`.
  - Any container in the same `compose_project` as a protected `upberth-server`/`upberth-web`/`upberth-postgres`/`upberth-updater` container (determined dynamically during listing/removal so custom Head compose project names are also protected).
  - *Note:* `upberth-ts-<12-hex>` per-app Tailscale sidecars are **not** hardcoded as core here; they are classified server-side as `managed` when owned by an active `app_tailscale_sidecars` row, or `orphaned` when the app was deleted while the node was offline (so operators can clean them and their `upberth_ts_<12-hex>` volume up). `upberth-ingress-*` is a Docker network, not a container.
- **Listing (`list_host_containers`)**:
  1. `docker ps -a --quiet --no-trunc` (10s timeout).
  2. If non-empty, `docker inspect --type container` with a JSON template returning **only** `.Id`, `.Name`, `.Config.Image`, `.State`, `.Created`, `Config.Labels` (`com.docker.compose.project`, `com.docker.compose.service`), `.NetworkSettings.Ports`, and `.Mounts` (**no** `.Config.Env`).
  3. Compute dynamic `protected_projects` set from any container matching the Head core rules, and mark `is_core_protected = true` for all containers in those projects as well as standalone protected containers.
- **Control (`control_host_containers`)**:
  - First re-inspects target container(s) on the host (never trusts client claims).
  - For `ComposeProject`: resolves all containers with `label=com.docker.compose.project=<name>` (excluding `com.docker.compose.oneoff=True`? Actually include all containers of the project so nothing is left behind).
  - Refuses `Stop`, `Restart`, and `Remove` (and `Start` on already-protected? Allow read-only `Logs` on core; refuse `Stop`/`Restart`/`Remove` on any protected container or project containing a protected container).
  - For `Logs` (single container): reuses `docker logs --timestamps --tail 200 <name>`, sorted chronologically.
  - For `Start` / `Stop` / `Restart`: executes `docker <action> <containers...>`.
  - For `Remove`:
    1. If `remove_volumes == true`, inspect **all** containers on the host to find:
       - `candidate_volumes`: distinct `Mount.Name` where `Mount.Type == "volume"` on the target containers being removed.
       - `shared_volumes`: any `Mount.Name` also mounted by at least one **non-target** container.
       - `to_delete = candidate_volumes - shared_volumes` (and report `shared_volumes` in `skipped_volumes`).
    2. Remove target containers with `docker rm -f -- <names...>` (without `-v` so we explicitly control which named volumes are deleted and never delete anonymous/shared ones unexpectedly).
    3. For each volume in `to_delete`, run `docker volume rm -- <vol>` and record success in `removed_volumes` (or add to `skipped_volumes` if Docker refuses because it's still in use).
    4. Host `bind` mounts are never touched.
- **Input validation:** validate container names/project names against safe Docker identifier characters (`^[a-zA-Z0-9][a-zA-Z0-9_.-]*$`) and always pass `--` before positional names where supported.

### 3. Server (`crates/upberth-server`)

- **`state.rs`**: Add `pending_host_containers` and `pending_host_container_controls` `oneshot` maps with register/resolve helpers mirroring `pending_proxy_controls`.
- **`ws.rs`**: Resolve `AgentMessage::HostContainersResult` and `AgentMessage::HostContainerControlResult`.
- **New routes in `lib.rs` / `routes.rs` (or small `host_containers.rs` module)**:
  - `GET /api/v1/nodes/{id}/containers` — lists & enriches host containers for the node.
  - `POST /api/v1/nodes/{id}/containers/action` — executes `start | stop | restart | logs | remove` on a container or compose project.
- **Server-side verification & RBAC**:
  - Verify `node_id` belongs to `sess.workspace.id` (existing workspace node check; returns `404` otherwise).
  - For `GET`: allow any authenticated workspace member (`AuthUser`).
  - For `POST .../containers/action`:
    - Re-list/classify target container(s) on the server first before dispatching mutations (never trust client-supplied category).
    - `other_workspace` target (or `ComposeProject` containing any `other_workspace` container): return `403 Forbidden` for **both** `logs` and mutating actions.
    - `upberth_core` target (or `ComposeProject` containing any `upberth_core` container): allow `logs` (single container), return `403 Forbidden` for `start | stop | restart | remove`.
    - `managed` target (or `ComposeProject` containing any `managed` container): allow `logs` (single container), return `409 Conflict` for **all** mutating actions (`start | stop | restart | remove`), directing the user to manage it from the owning App/Service page.
    - `orphaned` / `external` targets: allow `logs` for any workspace member; require `crate::phase3::require_infrastructure_editor(&sess.role)` (`developer`, `admin`, `owner`; `403` for `viewer`) for `start | stop | restart | remove`.
  - Write audit log entry (`node.host_container.<action>`) with target, `remove_volumes`, `removed_containers`, `removed_volumes`, and `skipped_volumes`.
- **Classification (`classify_containers`)**:
  - For `sess.workspace.id`, collect:
    - `managed_containers`: `container_name` from active deployments (`app.active_deployment_id` + active PR previews), active `app_tailscale_sidecars` (`upberth-ts-<12-hex>`), and `managed_services`.
    - `managed_compose_projects`: `compose:<project>` stripped from active deployments (including `app.active_deployment_id` on this node).
  - For every *other* workspace ID returned by `state.repo.list_node_workspace_ids(node_id)`, collect the same active container/compose-project sets solely to mark matching containers as `other_workspace` (without returning any owner metadata, image? keep image/name opaque or name+state only so no cross-workspace leakage).
  - Map each `HostContainerInfo` to enriched `NodeContainerItem`:
    - `category`: `upberth_core` | `managed` | `other_workspace` | `orphaned` | `external`
    - `owner_type`: `Option<"application" | "service">`
    - `owner_id`: `Option<Uuid>`
    - `owner_name`: `Option<String>`
    - `conflicts`: `Vec<ContainerConflict>` (`kind`: `"bind_mount" | "port"`, `value`: `String`, `other_containers`: `Vec<String>`)
- **Conflict detection (`detect_conflicts`)**:
  - Bind mounts: normalize trailing slashes on `mount.source` (ignoring empty paths); flag when 2+ distinct containers mount the same host path (e.g. `/data/langkruabiz-seaweedfs`). Ignore common read-only system paths like `/var/run/docker.sock`, `/etc/localtime`, `/etc/timezone`, `/proc`, `/sys`.
  - Ports: flag when 2+ running containers publish the exact same `(host_port, protocol)` with overlapping host IP (`0.0.0.0` / `::` / empty / identical IP).

### 4. Web UI (`apps/web`)

- Extend `NodeDetailSection` in `apps/web/components/node-detail-panel.tsx` and `VALID_NODE_SECTIONS` in `apps/web/components/dashboard-shell.tsx` with `"containers"` (`Containers` tab between `Resources` and `Proxy`).
- Add typed API functions/interfaces in `apps/web/lib/control-plane.ts`.
- Create focused component `apps/web/components/node-containers-panel.tsx`:
  - Top toolbar: filter pills (`All`, `Unmanaged`, `Managed`, `Core`) + `Refresh` button.
  - Conflict alert banner (shown only when `conflicts.length > 0`), listing the conflicting paths/ports and container names.
  - Grouped display:
    1. **Unmanaged / Orphaned** (default expanded; Compose projects grouped with `[Stop all]` and `[Remove stack]`, standalone containers listed below).
    2. **Managed** (grouped by app/service with `[Open app]` / `[Open service]` link; read-only actions here to avoid lifecycle drift).
    3. **Upberth Core** (collapsed or compact section showing `Protected` badge and `[Logs]` only).
  - Container row shows: name, image, status/health badge, published host ports, mounts (distinguishing `bind` vs `volume`, with warning icon on conflicting mounts/ports).
  - **Logs dialog**: fetches `POST .../containers/action` with `action: "logs"` and displays scrollable monospace output with copy & refresh.
  - **Remove confirmation dialog**: lists exact container name(s) that will be removed, shows host bind mounts explicitly labeled **"Will NOT be deleted"**, and provides an opt-in unchecked checkbox **"Also delete unused named Docker volumes"** showing the candidate named volume names (and noting any shared volumes that will be skipped). Shows toast summarizing removed containers, removed volumes, and any skipped volumes.
  - Respects user role (hides mutating buttons for `viewer`).

## Decisions Made (Builder Calls)

- **Dynamic Head compose project protection:** protect any container sharing a Compose project with `upberth-server`/`upberth-web`/`upberth-postgres`/`upberth-updater`, not just a hardcoded project name.
- **Ignore `/var/run/docker.sock`, `/etc/localtime`, `/etc/timezone` in bind-mount conflict detection** so normal monitoring/proxy mounts don't trigger noisy false-positive warnings.
- **Block raw mutating actions (`start | stop | restart | remove`) on `managed` containers/projects** (`409 Conflict`) so active apps/services aren't desynchronized from Upberth's DB; keep all lifecycle actions on the App/Service page.
- **Guard other workspaces on shared nodes (`other_workspace`)**: cross-check `list_node_workspace_ids(node_id)` so another workspace's active containers/sidecars are never shown as `orphaned`/`external` or exposed to logs/mutations (`403 Forbidden`).
- **Classify `upberth-ts-<12-hex>` dynamically** via `app_tailscale_sidecars` instead of hard-protecting all `upberth-ts-*` as core, so deleted-app sidecars can be cleaned up along with their `upberth_ts_<12-hex>` named volume.
- **Keep `remove_volumes` implemented explicitly via `docker volume rm`** (after excluding volumes mounted by any other container) instead of `docker rm -v`, so shared named volumes are guaranteed safe and host bind mounts are never touched.
- **One new file per layer:** `crates/upberth-agent/src/host_containers.rs`, `crates/upberth-server/src/host_containers.rs`, and `apps/web/components/node-containers-panel.tsx`.

## Left to the Builder

- Exact Tailwind/Shadcn `base-vega` badge/table spacing matching existing `node-detail-panel.tsx` tabs.
- Exact `orphan` heuristic edge cases (e.g., matching `<slug>-<8 hex>` or `upberth-` prefix when not in `managed` or `core`).
- Unit tests for:
  - Agent: `is_protected_core_container`, dynamic `protected_projects`, safe identifier validation, shared vs exclusive named volume filtering.
  - Server: classification (`upberth_core` / `managed` / `orphaned` / `external`), bind-mount & port conflict detection (including ignored system paths), RBAC rejection for `viewer`, and `403`/`409` guards on `remove`.
