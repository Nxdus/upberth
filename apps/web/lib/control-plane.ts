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

export type NodeContainerCategory =
  | "upberth_core"
  | "managed"
  | "other_workspace"
  | "orphaned"
  | "external"

export interface HostContainerMount {
  mount_type: string
  source: string
  destination: string
  name?: string
  rw: boolean
}

export interface HostContainerPort {
  host_ip?: string
  host_port?: number
  container_port: number
  protocol: string
}

export interface ContainerConflict {
  kind: "bind_mount" | "port" | string
  value: string
  other_containers: string[]
}

export interface ContainerConflictSummary {
  kind: "bind_mount" | "port" | string
  value: string
  containers: string[]
}

export interface NodeContainerItem {
  id: string
  name: string
  image: string
  state: string
  status: string
  health?: string
  created_at?: string
  compose_project?: string
  compose_service?: string
  ports: HostContainerPort[]
  mounts: HostContainerMount[]
  is_core_protected: boolean
  category: NodeContainerCategory
  owner_type?: "application" | "service" | string
  owner_id?: string
  owner_name?: string
  conflicts: ContainerConflict[]
}

export interface NodeContainersResponse {
  node_id: string
  containers: NodeContainerItem[]
  conflicts: ContainerConflictSummary[]
}

export type HostContainerControlAction =
  | "start"
  | "stop"
  | "restart"
  | "logs"
  | "remove"

export type HostContainerControlTarget =
  | { kind: "container"; container_name: string }
  | { kind: "compose_project"; project_name: string }

export interface HostContainerControlResponse {
  request_id: string
  success: boolean
  output: string
  removed_containers: string[]
  removed_volumes: string[]
  skipped_volumes: string[]
  error?: string
}

export async function fetchNodeContainers(
  nodeId: string
): Promise<NodeContainersResponse> {
  const res = await fetch(`/api/upberth/nodes/${nodeId}/containers`, {
    cache: "no-store",
  })
  if (!res.ok) {
    const body = (await res.json().catch(() => ({}))) as { error?: string }
    throw new Error(body.error ?? `Failed to load containers (${res.status})`)
  }
  return (await res.json()) as NodeContainersResponse
}

export async function runNodeContainerAction(
  nodeId: string,
  payload: {
    target: HostContainerControlTarget
    action: HostContainerControlAction
    remove_volumes?: boolean
    force_override?: boolean
    override_reason?: string
  }
): Promise<HostContainerControlResponse> {
  const res = await fetch(`/api/upberth/nodes/${nodeId}/containers/action`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  })
  if (!res.ok) {
    const body = (await res.json().catch(() => ({}))) as {
      error?: string
      code?: string
      can_override?: boolean
      conflicts?: unknown[]
      suggestions?: Record<string, number[]>
    }
    const err = new Error(
      body.error ?? `Container action failed (${res.status})`
    ) as Error & {
      status?: number
      payload?: typeof body
    }
    err.status = res.status
    err.payload = body
    throw err
  }
  return (await res.json()) as HostContainerControlResponse
}
