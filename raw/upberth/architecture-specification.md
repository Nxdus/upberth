# Upberth architecture specification

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/docs/ARCHITECTURE.md
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** docs/ARCHITECTURE.md

# Upberth Architecture Specification

> Status: Phase 0 Baseline (`v0.1.0-dev`)

## 1. Design Goals

Upberth is an open-source Server Manager and self-hostable PaaS engineered around five core principles:

1. **Low overhead & high predictability**: Both the Control Plane and Node Agent compile to static Rust binaries. No PHP/Laravel queue workers, no periodic SSH shell loops.
2. **Outbound Agent connectivity**: Managed servers initiate an outbound TLS/WebSocket connection to the Control Plane. Nodes behind NAT or strict inbound firewalls still work without exposing SSH.
3. **Declarative Reverse Proxy via Caddy**: Routing and TLS certificates are reconciled directly through Caddy's local Admin API rather than stuffing complex routing rules into Docker container labels.
4. **Transparent deployments**: Users can inspect the exact resolved Docker Compose/Dockerfile build inputs, environment diff, and healthcheck gate before traffic switches.
5. **Multi-workspace by design**: Every resource (nodes, projects, environments, deployments, secrets, webhooks) is scoped to a `workspace_id` so the same codebase supports solo self-hosting, teams, and hosted SaaS.

---

## 2. High-Level Topology

```mermaid
flowchart LR
  User["Browser (Next.js + shadcn/ui)"] -->|HTTPS / REST / SSE / WS| CP["upberth-server (Rust Control Plane)"]
  GitHub["GitHub App / Webhooks"] -->|Signed HTTPS Webhook| CP
  CP <-->|SQLx| PG[("PostgreSQL")]
  CP <==>|"mTLS + WebSocket (upberth-protocol)"| Agent1["upberth-agent (Node A)"]
  CP <==>|"mTLS + WebSocket (upberth-protocol)"| Agent2["upberth-agent (Node B)"]

  subgraph NodeA["Managed Server (Linux)"]
    Agent1 -->|Unix Socket / Bollard| Docker["Docker Engine / Compose"]
    Agent1 -->|Local Admin API :2019| Caddy["Caddy Proxy (Auto-HTTPS)"]
    Caddy -->|HTTP / Upstream Health| Containers["App & Service Containers"]
  end
```

---

## 3. Component Responsibilities

### 3.1 `crates/upberth-protocol`
- Single source of truth for typed messages exchanged between `upberth-server` and `upberth-agent`.
- Versioned protocol (`PROTOCOL_VERSION = 1`) serialized as JSON (upgradeable to MessagePack/CBOR without changing semantics).
- Core message families:
  - **Lifecycle**: `AgentHello`, `ServerWelcome`, `Heartbeat`, `HeartbeatAck`
  - **Telemetry**: `HostMetrics` (CPU %, RAM used/total, disk used/total, container counts, uptime)
  - **Deployments**: `DeployRequest`, `DeployLogChunk`, `DeployStatusUpdate`, `RollbackRequest`
  - **Proxy**: `ReconcileRoutesRequest`, `ReconcileRoutesResult`
  - **Runtime Ops**: `ContainerAction`, `StreamLogsStart/Stop`, `TerminalOpen/Input/Resize/Output/Close`

### 3.2 `crates/upberth-server` (Control Plane)
- **HTTP / WebSocket Runtime**: `axum` + `tokio` + `tower-http`.
- **Persistence**: PostgreSQL via `sqlx` with versioned SQL migrations (`migrations/`).
- **Agent Connection Hub**: Tracks active agent WebSocket sessions, enforces heartbeats and liveness timeouts, routes RPC commands to target nodes, and fans out live log/metric streams to subscribed UI clients.
- **Deployment Orchestrator**: Receives GitHub webhook pushes or manual deploy triggers, creates immutable `deployments` rows, snapshots encrypted env/config, computes pre-deploy diff, dispatches build/run specs to the target node agent, and updates state transitions (`queued -> building -> healthchecking -> switching -> running | failed | rolled_back`).
- **Secrets Vault**: Encrypts environment variables, Git credentials, and backup S3 keys at rest using `AES-256-GCM` with keys derived via `HKDF-SHA256` from a master key (`UPBERTH_MASTER_KEY`). Secrets are decrypted only in memory when dispatching to an authenticated node agent.
- **Auth & RBAC**: Workspace-scoped roles (`owner`, `admin`, `developer`, `viewer`), session auth for dashboard, API tokens for automation, and signed outbound webhooks.

### 3.3 `crates/upberth-agent` (Node Agent)
- Lightweight Rust daemon installed on each managed Linux server (systemd service or minimal container).
- **Connectivity**: Connects outbound to `upberth-server` over WebSocket (mTLS in production; bootstrap token enrollment flow generates a node keypair + CSR and receives a signed client certificate from the Control Plane CA).
- **Docker Driver**: Talks directly to Docker Engine socket (`/var/run/docker.sock`) via `bollard` + `docker compose` for multi-container stacks.
- **Caddy Driver**: Maintains Upberth-owned routes via Caddy's Admin API (`127.0.0.1:2019` or Unix socket). Supports:
  - Automatic Let's Encrypt HTTPS (HTTP-01 and DNS-01 plugins)
  - Blue/green upstream swap after the new container passes its HTTP/TCP healthcheck
  - Instant rollback by pointing the route back to the previous healthy container/release
- **Telemetry & Logs**: Collects lightweight host CPU/RAM/disk metrics and streams container stdout/stderr without storing bulky state on the node.
- **Web Terminal**: Spawns interactive container `exec` sessions multiplexed over the existing agent WebSocket channel.

### 3.4 `apps/web` (Dashboard)
- **Framework**: Next.js (App Router), React 19, TypeScript, Tailwind CSS v4, `shadcn/ui`.
- **UX Focus**:
  - Workspace switcher + clean left navigation (Overview, Nodes, Projects, Deployments, Backups, Settings)
  - Real-time node health, live deployment build/runtime log viewer, pre-deploy config/env diff, and one-click rollback
  - Strictly typed API client talking to `upberth-server` via server-side proxy routes (`/api/upberth/*`) so browser sessions never expose raw backend credentials.

---

## 4. Security Architecture

| Layer | Mechanism |
| --- | --- |
| Node enrollment | One-time short-lived enrollment token (TTL 15 min) exchanges a node CSR for an X.509 client certificate signed by the Control Plane's internal CA. |
| Agent transport | TLS 1.3 + mutual TLS (mTLS) over WebSocket (`wss://`). Development mode optionally permits bearer token over `ws://127.0.0.1` only when explicitly enabled. |
| Secrets at rest | `AES-256-GCM` per-record nonce + AAD bound to `(workspace_id, scope_id, key_name)`. Master key via `UPBERTH_MASTER_KEY`. |
| GitHub Webhooks | `X-Hub-Signature-256` HMAC verification with constant-time comparison and delivery ID deduplication. |
| Multi-tenant isolation | All queries include explicit `workspace_id` predicates and RBAC permission checks at the service layer. |
| Audit logging | Sensitive actions (deploy, env mutation, rollback, terminal open, node enrollment/revocation) write immutable `audit_logs`. |

---

## 5. Deployment Lifecycle (Zero-Downtime Flow)

1. **Trigger**: GitHub webhook (push to tracked branch) or manual UI trigger creates a `deployments` record (`status = queued`) with an immutable commit SHA and config snapshot.
2. **Pre-deploy Diff**: Control Plane compares the pending release's commit, compose/Dockerfile hash, and env keys against the active release.
3. **Build on Target Node**: Agent clones repo (shallow fetch with GitHub App installation token), builds image tagged `upberth/<app_id>:<deployment_id>`, and streams build logs to the Control Plane.
4. **Start Candidate Container**: Agent starts the new container on an isolated internal port/network without disrupting the current live container.
5. **Healthcheck Gate**: Agent polls the configured HTTP path (e.g. `/health`, expected 2xx) or container health status until healthy or timeout.
6. **Atomic Caddy Cutover**: Once healthy, Agent updates Caddy's upstream for the application's domain(s) via the Caddy Admin API.
7. **Drain & Retain Previous**: Old container is gracefully stopped after a short drain window, while the previous image tag is retained for instant rollback.
8. **Failure / Rollback**: If build or healthcheck fails, Caddy is untouched and live traffic experiences zero downtime.

---

## 6. Core PostgreSQL Schema (Initial Baseline)

See [`crates/upberth-server/migrations/0001_init.sql`](../crates/upberth-server/migrations/0001_init.sql) for the exact DDL. Core tables:

- `workspaces` & `workspace_members` — multi-workspace isolation & RBAC roles
- `nodes` & `node_enrollment_tokens` — managed servers, agent metadata, cert fingerprints, live status
- `projects` & `environments` — logical grouping (e.g. `production`, `staging`)
- `applications` — Git source, build strategy (`dockerfile` | `compose` | `image`), healthcheck config, domain bindings
- `env_variables` — workspace/app-scoped encrypted runtime & build-time variables
- `deployments` — immutable release ledger, status transitions, commit metadata, duration, rollback pointer
- `routes` — declarative domains, TLS mode, upstream targets synced to Caddy
- `audit_logs` — security & operational audit trail
