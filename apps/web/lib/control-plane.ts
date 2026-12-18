export interface ControlPlaneHealth {
  status: string
  service: string
  version: string
  protocol_version: number
  database: "connected" | "disabled"
  connected_nodes: number
}

export interface NodeCapabilities {
  docker: boolean
  compose: boolean
  caddy: boolean
}

export interface HostMetrics {
  cpu_usage_percent: number
  memory_used_bytes: number
  memory_total_bytes: number
  uptime_secs: number
  running_containers: number
}

export interface NodeSnapshot {
  node_id: string
  node_name: string
  hostname: string
  status: "online" | "offline"
  agent_version: string
  os: string
  arch: string
  capabilities: NodeCapabilities
  metrics: HostMetrics | null
  connected_at: string
  last_heartbeat_at: string | null
}

export interface ControlPlaneOverview {
  reachable: boolean
  apiUrl: string
  health: ControlPlaneHealth | null
  nodes: NodeSnapshot[]
  fetchedAt: string
  error: string | null
}

const DEFAULT_API_URL = "http://127.0.0.1:8080"

export async function fetchControlPlaneOverview(): Promise<ControlPlaneOverview> {
  const apiUrl = process.env.UPBERTH_API_URL ?? DEFAULT_API_URL
  const fetchedAt = new Date().toISOString()

  try {
    const [healthRes, nodesRes] = await Promise.all([
      fetch(`${apiUrl}/health`, {
        cache: "no-store",
        signal: AbortSignal.timeout(2500),
      }),
      fetch(`${apiUrl}/api/v1/nodes`, {
        cache: "no-store",
        signal: AbortSignal.timeout(2500),
      }),
    ])

    if (!healthRes.ok || !nodesRes.ok) {
      return {
        reachable: false,
        apiUrl,
        health: null,
        nodes: [],
        fetchedAt,
        error: `Control plane returned HTTP ${healthRes.status}/${nodesRes.status}`,
      }
    }

    const health = (await healthRes.json()) as ControlPlaneHealth
    const nodesPayload = (await nodesRes.json()) as { nodes: NodeSnapshot[] }

    return {
      reachable: true,
      apiUrl,
      health,
      nodes: nodesPayload.nodes ?? [],
      fetchedAt,
      error: null,
    }
  } catch (err) {
    return {
      reachable: false,
      apiUrl,
      health: null,
      nodes: [],
      fetchedAt,
      error:
        err instanceof Error ? err.message : "Unable to reach upberth-server",
    }
  }
}
