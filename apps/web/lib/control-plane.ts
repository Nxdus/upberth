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

export interface TemperatureSensor {
  label: string
  temperature_celsius: number
  max_celsius?: number | null
  critical_celsius?: number | null
}

export interface GpuSensor {
  index: number
  name: string
  utilization_percent?: number | null
  memory_used_mb?: number | null
  memory_total_mb?: number | null
  temperature_celsius?: number | null
}

export interface TailscaleStatus {
  installed: boolean
  connected: boolean
  backend_state?: string | null
  tailscale_ip?: string | null
  tailscale_ips?: string[]
  dns_name?: string | null
  tailnet_name?: string | null
  auth_url?: string | null
  https_enabled?: boolean | null
  funnel_capable?: boolean | null
  health?: string[]
}

export interface TailscaleControlResponse {
  request_id: string
  success: boolean
  status?: TailscaleStatus | null
  auth_url?: string | null
  output: string
  error?: string | null
}

export interface HostMetrics {
  cpu_usage_percent: number
  memory_used_bytes: number
  memory_total_bytes: number
  disk_used_bytes: number
  disk_total_bytes: number
  network_rx_bytes_per_sec: number
  network_tx_bytes_per_sec: number
  load_avg_1m: number
  load_avg_5m: number
  load_avg_15m: number
  uptime_secs: number
  running_containers: number
  max_temperature_celsius?: number | null
  temperatures?: TemperatureSensor[]
  gpus?: GpuSensor[]
  lan_ips?: string[]
  tailscale?: TailscaleStatus | null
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
