# Upberth product roadmap

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/docs/ROADMAP.md
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** docs/ROADMAP.md

# Upberth Product Roadmap

This roadmap tracks Upberth from initial monorepo foundation to a production-ready open-source PaaS.

## Phase 0 — Foundation & Monorepo Scaffold (Current)
- [x] Architecture spec (`docs/ARCHITECTURE.md`) & Roadmap (`docs/ROADMAP.md`)
- [x] AGPL-3.0 license and repository structure
- [x] Rust Cargo workspace (`upberth-protocol`, `upberth-server`, `upberth-agent`)
- [x] Initial PostgreSQL schema migration (`0001_init.sql`)
- [x] Agent ↔ Control Plane WebSocket handshake, heartbeat, and host telemetry loop
- [x] Next.js + Tailwind v4 + shadcn/ui dashboard shell displaying live connected nodes

## Phase 1 — Core PaaS MVP (End-to-End Deploy Loop)
- [x] PostgreSQL persistence wired into `upberth-server` (`sqlx`) + automatic migrations on startup (`0001_init.sql`, `0002_phase1_core.sql`, plus in-memory dev fallback)
- [x] Authentication (Email/Password Argon2id + HttpOnly session cookies) & default Workspace bootstrap on first run
- [x] Secure Node Enrollment flow (15-min one-time enrollment tokens, persistent per-node credentials & token auth)
- [x] GitHub Push Webhook integration (branch tracking, constant-time HMAC-SHA256 `X-Hub-Signature-256` auto-deploy)
- [x] Agent Docker & Compose deployer (`Dockerfile`, `docker compose`, and prebuilt image pipelines with HTTP healthcheck gate)
- [x] Encrypted Environment Variables & Secrets (`AES-256-GCM` + HKDF + AAD) with build vs runtime separation
- [x] Caddy Admin API driver on Agent (declarative routes + automatic Let's Encrypt HTTPS)
- [x] Live Build & Runtime Log streaming (Agent → Control Plane → Web UI via SSE)

## Phase 2 — Superior DX & Deployment Reliability
- [x] Healthcheck-gated zero-downtime cutover (candidate container → HTTP healthcheck → Caddy switch → graceful drain of previous container)
- [x] Pre-deploy Diff view (config/domain changes and added/removed env keys vs active release)
- [x] One-click Rollback to any previous retained release image
- [x] Interactive Web Terminal (`docker exec` multiplexed over Agent WebSocket with short-lived WS tickets)
- [x] PR Preview Deployments with automatic container cleanup on PR close via GitHub webhook
- [x] Container & Resource quick controls (restart, stop, start, inspect)

## Phase 3 — Operations, Backups & Observability
- [x] One-click Managed Services / Databases (PostgreSQL 17, Redis 7, SeaweedFS S3 with encrypted connection URIs & persistent volumes)
- [x] Scheduled Database & Volume Backups to S3-compatible storage + retention policy + one-click restore
- [x] Host & Container Metrics history (CPU, RAM time-series samples) + threshold alert rules & event log
- [x] Outbound Notifications & Webhooks (Discord, Slack, signed generic HTTP webhooks with `X-Upberth-Signature-256`)
- [x] Disk cleanup / Docker image & build cache pruning (`POST /api/v1/nodes/{id}/prune`)

## Phase 4 — Teams, RBAC & Hosted-Ready OSS
- [x] Multi-workspace switcher, team invitations, and granular RBAC (`owner`, `admin`, `developer`, `viewer`)
- [x] Personal & Workspace API keys (`ub_pat_*`) + CLI (`crates/upberth-cli`) for CI/CD deploys & rollbacks
- [x] Comprehensive Audit Log viewer & JSON/CSV export (`GET /api/v1/audit-logs`, `/export`)
- [x] Control Plane & rolling Agent version reporting (`GET /api/v1/system/version`)
- [x] Production self-host packaging (`docker-compose.yml`, `deploy/Dockerfile.*`, and Linux systemd `deploy/install-agent.sh`)
