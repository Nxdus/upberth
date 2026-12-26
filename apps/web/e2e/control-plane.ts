import type {
  AlertEventRecord,
  ApplicationRecord,
  AuthState,
  DeploymentRecord,
  ManagedServiceRecord,
  ProjectRecord,
} from "../lib/api-types"
import type {
  NodeContainersResponse,
  NodeSnapshot,
} from "../lib/control-plane"

const date = "2026-01-01T12:00:00Z"
const workspace = {
  id: "studio",
  slug: "studio",
  name: "Studio",
  role: "owner",
}
const other = { id: "lab", slug: "lab", name: "Lab", role: "viewer" }
const project: ProjectRecord = {
  id: "catalog",
  workspace_id: workspace.id,
  slug: "catalog",
  name: "Catalog",
  description: "Catalog and storefront",
  default_environment_id: "prod",
  created_at: date,
}
const secondProject: ProjectRecord = {
  ...project,
  id: "labs",
  slug: "labs",
  workspace_id: other.id,
  name: "Lab experiments",
}
const node: NodeSnapshot = {
  node_id: "edge-1",
  node_name: "Edge 1",
  hostname: "edge-1",
  status: "online",
  agent_version: "0.2.0",
  os: "linux",
  arch: "x86_64",
  connected_at: date,
  last_heartbeat_at: date,
  capabilities: { docker: true, compose: true, caddy: true },
  metrics: {
    cpu_usage_percent: 18,
    memory_used_bytes: 2147483648,
    memory_total_bytes: 8589934592,
    disk_used_bytes: 16106127360,
    disk_total_bytes: 53687091200,
    network_rx_bytes_per_sec: 600,
    network_tx_bytes_per_sec: 500,
    load_avg_1m: 0.2,
    load_avg_5m: 0.3,
    load_avg_15m: 0.4,
    uptime_secs: 240000,
    running_containers: 3,
  },
}
const offline: NodeSnapshot = {
  ...node,
  node_id: "edge-2",
  node_name: "Edge 2",
  hostname: "edge-2",
  status: "offline",
  metrics: null,
}
const app: ApplicationRecord = {
  id: "storefront",
  workspace_id: workspace.id,
  project_id: project.id,
  environment_id: "prod",
  name: "Storefront",
  slug: "storefront",
  node_id: node.node_id,
  build_strategy: "dockerfile",
  git_repository: "https://example.test/storefront",
  git_branch: "main",
  github_connection_id: null,
  github_repo_full_name: null,
  image: null,
  dockerfile_path: "Dockerfile",
  compose_path: null,
  healthcheck_path: "/health",
  container_port: 3000,
  has_webhook_secret: false,
  pr_previews_enabled: false,
  preview_base_domain: null,
  active_deployment_id: "release-active",
  created_at: date,
}
const active: DeploymentRecord = {
  id: "release-active",
  workspace_id: workspace.id,
  application_id: app.id,
  node_id: node.node_id,
  status: "running",
  commit_sha: "a1b2c3d4e5",
  commit_message: "Release storefront",
  image_tag: "storefront:stable",
  container_name: "storefront",
  rollback_from_id: null,
  preview_pr_number: null,
  preview_domain: null,
  started_at: date,
  finished_at: date,
  created_at: date,
}
const deployments: DeploymentRecord[] = [
  {
    ...active,
    id: "release-failed",
    status: "failed",
    commit_sha: "f1e2d3c4b5",
    commit_message: "Update build",
    container_name: null,
    created_at: "2026-01-01T12:05:00Z",
  },
  active,
]
const service: ManagedServiceRecord = {
  id: "catalog-db",
  workspace_id: workspace.id,
  project_id: project.id,
  node_id: node.node_id,
  kind: "postgres",
  slug: "catalog-db",
  name: "Catalog database",
  image: "postgres:17",
  container_name: "catalog-db",
  host_port: 5432,
  status: "running",
  username: "catalog",
  database_name: "catalog",
  created_at: date,
}
const alert: AlertEventRecord = {
  id: "alert-memory",
  workspace_id: workspace.id,
  rule_id: "memory",
  node_id: node.node_id,
  node_name: node.node_name,
  metric: "memory",
  value: 92,
  threshold: 90,
  message: "Memory usage exceeded 90%",
  created_at: date,
}

// Served only on loopback for browser tests. Each browser context chooses its
// scenario with a cookie so parallel tests never share mutable fixture state.
Bun.serve({
  hostname: "127.0.0.1",
  port: 3211,
  async fetch(request) {
    const { pathname, searchParams } = new URL(request.url)
    const route = pathname.replace(/^\/api\/v1/, "")
    const cookies = new Map(
      (request.headers.get("cookie") ?? "")
        .split("; ")
        .map((entry) => entry.split("=", 2) as [string, string])
    )
    const scenario = cookies.get("e2e-scenario")
    const selected =
      cookies.get("e2e-workspace") === other.id ? other : workspace
    const isLab = selected.id === other.id
    const empty = scenario === "empty"
    const nodes =
      empty || isLab ? [] : scenario === "healthy" ? [node] : [node, offline]
    const session: AuthState = {
      initialized: true,
      user:
        scenario === "signed-out"
          ? null
          : {
              id: "test-user",
              email: "owner@example.test",
              display_name: "Test owner",
              is_instance_admin: true,
            },
      workspace:
        scenario === "signed-out"
          ? null
          : scenario === "viewer"
            ? { ...selected, role: "viewer" }
            : selected,
      onboarding_completed: scenario !== "onboarding",
    }
    const releaseList =
      empty || isLab
        ? []
        : scenario === "healthy"
          ? [active]
          : scenario === "older-failure"
            ? [
                { ...active, created_at: "2026-01-01T12:10:00Z" },
                deployments[0],
              ]
            : deployments
    if (route === "/health")
      return Response.json({
        status: "ok",
        service: "upberth",
        version: "0.2.0",
        protocol_version: 1,
        database: "connected",
        connected_nodes: nodes.filter((item) => item.status === "online")
          .length,
      })
    if (route === "/workspaces/lab/switch" && request.method === "POST") {
      return Response.json(
        { ...session, workspace: other },
        {
          headers: {
            "Set-Cookie": "e2e-workspace=lab; Path=/; HttpOnly; SameSite=Lax",
          },
        }
      )
    }
    if (route === "/projects" && isLab && scenario === "switch-error") {
      await new Promise((resolve) => setTimeout(resolve, 350))
      return Response.json(
        { error: "Workspace projects unavailable" },
        { status: 503 }
      )
    }
    if (route === "/deployments/history") {
      const status = searchParams.get("status")
      const rows = releaseList.filter(
        (release) => !status || release.status === status
      )
      return Response.json({ deployments: rows, next_cursor: null })
    }
    const details = releaseList.find(
      (item) => route === `/deployments/${item.id}`
    )
    if (details) return Response.json(details)
    if (route === "/applications" && request.method === "POST") {
      const body = (await request.json()) as {
        name: string
        environment_id?: string
      }
      return Response.json({
        ...app,
        id: "new-app",
        name: body.name,
        environment_id: body.environment_id ?? "prod",
      })
    }
    if (route === "/applications/new-app/deploy" && request.method === "POST") {
      return Response.json(
        { error: "Target node no longer available" },
        { status: 409 }
      )
    }
    const responses: Record<string, unknown> = {
      "/auth/me": session,
      "/auth/providers": {},
      "/nodes": { nodes },
      "/workspace/nodes": { nodes },
      "/workspaces": { workspaces: [workspace, other] },
      "/projects": {
        projects: empty ? [] : isLab ? [secondProject] : [project],
      },
      "/projects/catalog/environments": {
        environments: [
          {
            id: "prod",
            project_id: project.id,
            name: "Production",
            slug: "production",
            created_at: date,
          },
          {
            id: "staging",
            project_id: project.id,
            name: "Staging",
            slug: "staging",
            created_at: date,
          },
        ],
      },
      "/applications": { applications: empty || isLab ? [] : [app] },
      "/deployments": { deployments: releaseList },
      "/applications/storefront/deployments": { deployments: releaseList },
      "/applications/storefront/env": { variables: [] },
      "/applications/storefront/routes": { routes: [] },
      "/applications/storefront/service-links": {
        links:
          empty || isLab
            ? []
            : [
                {
                  id: "catalog-link",
                  workspace_id: workspace.id,
                  application_id: app.id,
                  service_id: service.id,
                  service_name: service.name,
                  service_status: service.status,
                  service_project_id: project.id,
                },
              ],
      },
      "/applications/storefront/previews": { previews: [] },
      "/nodes/edge-1/routes": { routes: [] },
      "/nodes/edge-1/containers": (empty || isLab
        ? { node_id: node.node_id, containers: [], conflicts: [] }
        : {
            node_id: node.node_id,
            containers: [
              {
                id: "c-legacy-web-1234567890",
                name: "legacy-web",
                image: "nginx:1.27-alpine",
                state: "running",
                status: "Up 2 days (healthy)",
                health: "healthy",
                compose_project: "legacy-stack",
                compose_service: "web",
                ports: [
                  {
                    host_ip: "0.0.0.0",
                    host_port: 8081,
                    container_port: 80,
                    protocol: "tcp",
                  },
                  {
                    host_ip: "::",
                    host_port: 8081,
                    container_port: 80,
                    protocol: "tcp",
                  },
                ],
                mounts: [
                  {
                    mount_type: "bind",
                    source: "/srv/shared-data",
                    destination: "/usr/share/nginx/html",
                    rw: false,
                  },
                ],
                is_core_protected: false,
                category: "orphaned",
                conflicts: [
                  {
                    kind: "bind_mount",
                    value: "/srv/shared-data",
                    other_containers: ["legacy-worker"],
                  },
                ],
              },
              {
                id: "c-legacy-worker-1234567890",
                name: "legacy-worker",
                image: "alpine:3.20",
                state: "running",
                status: "Up 2 days",
                compose_project: "legacy-stack",
                compose_service: "worker",
                ports: [],
                mounts: [
                  {
                    mount_type: "bind",
                    source: "/srv/shared-data",
                    destination: "/data",
                    rw: true,
                  },
                ],
                is_core_protected: false,
                category: "orphaned",
                conflicts: [
                  {
                    kind: "bind_mount",
                    value: "/srv/shared-data",
                    other_containers: ["legacy-web"],
                  },
                ],
              },
              {
                id: "c-solo-db-1234567890",
                name: "upberth-dev-postgres",
                image: "postgres:17-alpine",
                state: "running",
                status: "Up 3 hours (healthy)",
                health: "healthy",
                compose_project: "solo-db",
                compose_service: "postgres",
                ports: [
                  {
                    host_ip: "0.0.0.0",
                    host_port: 5434,
                    container_port: 5432,
                    protocol: "tcp",
                  },
                  {
                    host_ip: "::",
                    host_port: 5434,
                    container_port: 5432,
                    protocol: "tcp",
                  },
                ],
                mounts: [
                  {
                    mount_type: "volume",
                    name: "upberth_pg_data",
                    source: "/var/lib/docker/volumes/upberth_pg_data/_data",
                    destination: "/var/lib/postgresql/data",
                    rw: true,
                  },
                ],
                is_core_protected: false,
                category: "external",
                conflicts: [],
              },
              {
                id: "c-storefront-1234567890",
                name: "storefront-web",
                image: "storefront:stable",
                state: "running",
                status: "Up 1 hour",
                ports: [],
                mounts: [],
                is_core_protected: false,
                category: "managed",
                owner_type: "application",
                owner_id: app.id,
                owner_name: app.name,
                conflicts: [],
              },
              {
                id: "c-proxy-1234567890",
                name: "upberth-proxy",
                image: "caddy:2-alpine",
                state: "running",
                status: "Up 5 days",
                ports: [
                  {
                    host_ip: "0.0.0.0",
                    host_port: 443,
                    container_port: 443,
                    protocol: "tcp",
                  },
                ],
                mounts: [],
                is_core_protected: true,
                category: "upberth_core",
                conflicts: [],
              },
            ],
            conflicts: [
              {
                kind: "bind_mount",
                value: "/srv/shared-data",
                containers: ["legacy-web", "legacy-worker"],
              },
            ],
          }) satisfies NodeContainersResponse,
      "/services": { services: empty || isLab ? [] : [service] },
      "/alerts/events": {
        events: empty || isLab || scenario === "healthy" ? [] : [alert],
      },
      "/alerts/incidents":
        empty || isLab
          ? []
          : [
              { ...alert, last_seen_at: date, resolved_at: null },
              {
                ...alert,
                id: "alert-resolved",
                node_id: offline.node_id,
                node_name: offline.node_name,
                last_seen_at: date,
                resolved_at: date,
              },
            ],
      "/alerts/events/alert-memory": {
        ...alert,
        last_seen_at: date,
        resolved_at: null,
      },
      "/alerts/events/alert-resolved": {
        ...alert,
        id: "alert-resolved",
        node_id: offline.node_id,
        node_name: offline.node_name,
        last_seen_at: date,
        resolved_at: date,
      },
      "/alerts/rules": { rules: [] },
      "/notifications/channels": { channels: [] },
      "/nodes/edge-1/metrics": { samples: [] },
      "/backups/policies": { policies: [] },
      "/backups/runs": {
        runs:
          empty || isLab
            ? []
            : [
                {
                  id: "backup-01",
                  workspace_id: workspace.id,
                  policy_id: "daily",
                  service_id: service.id,
                  status: "succeeded",
                  object_key: "catalog/backup.sql.gz",
                  size_bytes: 2048,
                  started_at: date,
                  finished_at: date,
                  local_path: null,
                  sha256: null,
                  error_message: null,
                },
              ],
      },
      "/services/catalog-db/connection": {
        service_id: service.id,
        connection_uri: "postgres://fixture@localhost/catalog",
        internal_uri: "postgres://fixture@catalog-db/catalog",
        username: "fixture",
        password: "fixture-only",
        database_name: "catalog",
        host_port: 5432,
      },
      "/workspace/members": { members: [] },
      "/workspace/invitations": { invitations: [] },
      "/api-keys": { keys: [] },
      "/audit-logs": { events: [] },
      "/github/connections": { connections: [] },
      "/domains/settings": {
        workspace_id: workspace.id,
        panel_domain: "panel.example.test",
        panel_url: null,
        panel_auto_https: true,
        panel_web_port: 3000,
        panel_api_port: 8080,
        wildcard_domain: "example.test",
        wildcard_auto_https: true,
        server_public_ip: "192.0.2.10",
        origin_cert_configured: false,
        origin_cert_domains: [],
        origin_cert_fingerprint: null,
        updated_at: date,
      },
      "/system/updates": { update_available: false },
    }
    const deployment = releaseList.find(
      (item) => route === `/deployments/${item.id}/logs/stream`
    )
    if (deployment) {
      const line = {
        deployment_id: deployment.id,
        sequence: 1,
        stream: deployment.status === "failed" ? "stderr" : "stdout",
        line:
          deployment.status === "failed"
            ? "Build failed for release-failed"
            : "Build succeeded for release-active",
        timestamp: date,
      }
      return new Response(`event: log\ndata: ${JSON.stringify(line)}\n\n`, {
        headers: { "Content-Type": "text/event-stream" },
      })
    }
    return route in responses
      ? Response.json(responses[route])
      : Response.json({ error: "Fixture route unavailable" }, { status: 404 })
  },
})
