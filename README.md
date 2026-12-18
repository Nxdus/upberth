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

### 5. Production Self-Host (Docker Compose + Linux Agent)

```bash
cp .env.production.example .env
# Edit .env with strong POSTGRES_PASSWORD, UPBERTH_MASTER_KEY, and UPBERTH_AGENT_TOKEN
docker compose up -d --build
```

Install the agent on remote Linux nodes with `deploy/install-agent.sh` after minting an enrollment token in **Nodes → Enroll Node**.

### 6. CLI (`upberth`)

```bash
UPBERTH_URL=http://127.0.0.1:8080 UPBERTH_API_KEY=ub_pat_... cargo run -p upberth-cli -- apps
```

## Documentation

- [Architecture Specification](docs/ARCHITECTURE.md)
- [Product Roadmap](docs/ROADMAP.md)

## License

Licensed under the [GNU Affero General Public License v3.0 (AGPL-3.0)](LICENSE).
