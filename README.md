# Upberth

Open-source, lightweight Server Manager & self-hostable PaaS — built as a clean, fast, and transparent alternative to Coolify.

## Why Upberth?

- **Lightweight & Predictable**: Control Plane and Node Agent written in **Rust** (single binaries, low memory footprint, no SSH polling loops).
- **Control Plane + Agent Architecture**: Nodes connect outbound to the Control Plane over **mTLS + WebSocket** for real-time deployments, live logs, metrics, and interactive web terminal.
- **Clean Reverse Proxy**: Managed **Caddy** via its Admin API — automatic HTTPS, atomic zero-downtime upstream switches, and no cluttered Docker labels.
- **Transparent Docker & Compose Workflows**: Explicit env/secret precedence, pre-deploy diffs, healthcheck-gated cutovers, and one-click rollbacks.
- **Team & OSS/SaaS Ready**: Multi-workspace scoping, RBAC, PostgreSQL storage, and AGPL-3.0 licensing from day one.

## Repository Layout

```text
upberth/
├── Cargo.toml                  # Rust workspace
├── crates/
│   ├── upberth-protocol/       # Shared versioned WS protocol (Control Plane <-> Agent)
│   ├── upberth-server/         # Rust Control Plane (Axum, Tokio, SQLx/Postgres, WS, SSE)
│   ├── upberth-agent/          # Rust Node Agent (Docker, Caddy Admin API, Terminal, Backups, WS)
│   └── upberth-cli/            # Rust CLI (`upberth`) for CI/CD deploys, rollbacks, and logs
├── apps/
│   └── web/                    # Next.js + React + Tailwind + shadcn/ui (`base-lyra`) dashboard
├── deploy/                     # Production Dockerfiles & Linux systemd agent installer
├── docs/
│   ├── ARCHITECTURE.md         # System design, security, protocol, and data model
│   └── ROADMAP.md              # Phased delivery plan (Phase 0 -> Phase 4)
├── docker-compose.yml          # Production self-host stack (Postgres + Server + Web)
└── docker-compose.dev.yml      # Local PostgreSQL for development
```

## Quick Start (Local Development)

### Prerequisites

- Rust 1.85+ (`cargo`, `rustc`)
- Bun 1.2+ (or Node 22+)
- Docker (for local PostgreSQL and container workloads)

### 1. Start PostgreSQL (optional for initial in-memory smoke test)

```bash
docker compose -f docker-compose.dev.yml up -d
```

### 2. Run the Control Plane

```bash
cargo run -p upberth-server
```

Default endpoints:
- Health: `http://127.0.0.1:8080/health`
- Nodes API: `http://127.0.0.1:8080/api/v1/nodes`
- Agent WebSocket: `ws://127.0.0.1:8080/agent/ws`

### 3. Run a Local Node Agent

```bash
UPBERTH_SERVER_URL=ws://127.0.0.1:8080/agent/ws \
UPBERTH_NODE_NAME=local-dev \
UPBERTH_AGENT_TOKEN=dev-bootstrap-token \
cargo run -p upberth-agent
```

### 4. Run the Web Dashboard

```bash
cd apps/web
bun install
bun run dev
```

Open `http://localhost:3000`.

### 5. One-Line Self-Host (Head + Headless Nodes)

**Install Head (Control Plane + Dashboard + Postgres):**

- **Linux / macOS:**
  ```bash
  curl -fsSL https://raw.githubusercontent.com/Nxdus/upberth/main/deploy/install-head.sh | sh
  ```
  *(Pass `-s -- --with-agent` to also start a local `upberth-agent` container on the Head host, optionally with `--node-name <name>`.)*
- **Windows (PowerShell):**
  ```powershell
  irm https://raw.githubusercontent.com/Nxdus/upberth/main/deploy/install-head.ps1 | iex
  ```
  *(Or pass `-WithAgent` and optional `-NodeName <name>` when invoking the scriptblock.)*

**Enroll a Headless Node (`upberth-agent`):**

Open **Nodes → Enroll Node** in the Dashboard to mint a 15-minute token and copy the 1-line command served directly by your Head:

- **Linux (`systemd`) / macOS (`launchd`):**
  ```bash
  curl -fsSL https://<HEAD_URL>/install-node.sh | sudo sh -s -- --token ub_enroll_... --name prod-01
  ```
- **Windows (PowerShell Admin):**
  ```powershell
  & ([scriptblock]::Create((irm https://<HEAD_URL>/install-node.ps1))) -Token ub_enroll_... -Name win-01
  ```
- **Docker (cross-platform):**
  ```bash
  docker run -d --name upberth-agent --restart unless-stopped \
    -v /var/run/docker.sock:/var/run/docker.sock \
    -v upberth_agent_data:/var/lib/upberth-agent \
    -e UPBERTH_CONTROL_PLANE_URL=https://<HEAD_URL> \
    -e UPBERTH_ENROLL_TOKEN=ub_enroll_... \
    ghcr.io/nxdus/upberth-agent:latest
  ```

> To build from source instead of pulling prebuilt GHCR images, copy `.env.production.example` to `.env` and run `docker compose up -d --build`.

### 6. CLI (`upberth`)

```bash
UPBERTH_URL=http://127.0.0.1:8080 UPBERTH_API_KEY=ub_pat_... cargo run -p upberth-cli -- apps
```

### 7. MCP Server & Agent Skill

Every `upberth-server` instance exposes a Remote Streamable HTTP **MCP Server** at `/mcp` (20 domain-action tools, resources, and prompts) with both **Personal Access Token (`ub_pat_*`)** and **OAuth 2.1 + PKCE + Dynamic Client Registration** support:

- MCP endpoint: `https://<HEAD_URL>/mcp`
- Skill guide: [skills/upberth/SKILL.md](skills/upberth/SKILL.md) (also served at `/api/v1/mcp/skill` and `?format=zip`, and via MCP resource `upberth://skill`)
- Dashboard setup & connected OAuth clients: **Settings → MCP & Agents**

## Documentation

- [Project Wiki (ภาษาไทย)](wiki/index.md)
- [Architecture Specification](docs/ARCHITECTURE.md)
- [Product Roadmap](docs/ROADMAP.md)

## License

Licensed under the [GNU Affero General Public License v3.0 (AGPL-3.0)](LICENSE).
