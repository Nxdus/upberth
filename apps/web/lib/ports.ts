export type PortSource =
  | "managed_service"
  | "compose_app"
  | "route_lan"
  | "route_tailscale"
  | "tailscale_sidecar"
  | "core_proxy"
  | "single_container_ephemeral"
  | "docker_container"
  | "os_process"
  | "other_workspace"

export type PortEntryState =
  | "listening"
  | "running"
  | "stopped"
  | "reserved"
  | "ephemeral"
  | "core"

export interface NodePortEntry {
  port: number
  protocol: string
  host_ip: string
  state: PortEntryState
  source: PortSource
  reserves_host_port: boolean
  owner_type?: string | null
  owner_id?: string | null
  owner_name: string
  container_name?: string | null
  compose_project?: string | null
  compose_service?: string | null
  container_port?: number | null
  pid?: number | null
  process_name?: string | null
  link_href?: string | null
  is_conflict: boolean
  conflicting_with: string[]
}

export interface NodePortConflict {
  port: number
  protocol: string
  host_ip: string
  existing_source: PortSource
  existing_state: PortEntryState
  existing_owner: string
  existing_owner_type?: string | null
  existing_owner_id?: string | null
  existing_container_name?: string | null
  suggested_ports: number[]
  message: string
}

export interface NodePortCandidate {
  port: number
  protocol?: string
  host_ip?: string
  label?: string
}

export interface PortExclusion {
  application_id?: string
  service_id?: string
  route_id?: string
  container_names?: string[]
  compose_project?: string
}

export interface NodePortsResponse {
  node_id: string
  online: boolean
  scan_fresh: boolean
  scan_warning?: string | null
  scanned_at?: string | null
  can_override: boolean
  entries: NodePortEntry[]
  conflicts: NodePortConflict[]
}

export interface NodePortCheckResponse {
  node_id: string
  online: boolean
  scan_fresh: boolean
  scan_warning?: string | null
  can_override: boolean
  ok: boolean
  conflicts: NodePortConflict[]
  suggestions: Record<string, number[]>
}

export interface SuggestPortsResponse {
  node_id: string
  requested_port: number
  protocol: string
  host_ip: string
  available: boolean
  suggested_ports: number[]
  scan_warning?: string | null
}

export interface ComposePortOverride {
  service: string
  host_ip?: string | null
  container_port: number
  protocol: string
  host_port: number
}

export interface ParsedComposePort {
  service: string
  raw_spec: string
  host_ip?: string | null
  host_port?: number | null
  effective_host_port?: number | null
  container_port: number
  protocol: string
  is_range: boolean
  range_end_host_port?: number | null
  unresolved_env?: string | null
  env_var_name?: string | null
  overridden: boolean
}

export interface ParseComposePortsResponse {
  ports: ParsedComposePort[]
  overrides: ComposePortOverride[]
  conflicts: NodePortConflict[]
  online: boolean
  scan_fresh: boolean
  scan_warning?: string | null
  can_override: boolean
  parse_error?: string | null
}

export interface PortConflictErrorPayload {
  error?: string
  code?: string
  requires_override?: boolean
  can_override?: boolean
  scan_warning?: string | null
  conflicts?: NodePortConflict[]
  suggestions?: Record<string, number[]>
}

export const PORT_SOURCE_LABELS: Record<PortSource, string> = {
  managed_service: "Service",
  compose_app: "Compose",
  route_lan: "LAN Route",
  route_tailscale: "Tailscale",
  tailscale_sidecar: "TS Sidecar",
  core_proxy: "Core Proxy",
  single_container_ephemeral: "Ephemeral",
  docker_container: "Container",
  os_process: "OS Process",
  other_workspace: "Other WS",
}

export const PORT_STATE_LABELS: Record<PortEntryState, string> = {
  listening: "Listening",
  running: "Running",
  stopped: "Stopped (reserved)",
  reserved: "Reserved",
  ephemeral: "Ephemeral",
  core: "Core",
}

export async function fetchNodePorts(nodeId: string): Promise<NodePortsResponse> {
  const res = await fetch(`/api/upberth/nodes/${nodeId}/ports`, {
    cache: "no-store",
  })
  const data = await res.json().catch(() => ({}))
  if (!res.ok) {
    throw new Error(
      (data as { error?: string }).error ?? "Failed to load node ports"
    )
  }
  return data as NodePortsResponse
}

export async function checkNodePorts(
  nodeId: string,
  candidates: NodePortCandidate[],
  exclude?: PortExclusion
): Promise<NodePortCheckResponse> {
  const res = await fetch(`/api/upberth/nodes/${nodeId}/ports/check`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ candidates, exclude: exclude ?? {} }),
  })
  const data = await res.json().catch(() => ({}))
  if (!res.ok) {
    throw new Error(
      (data as { error?: string }).error ?? "Failed to check node ports"
    )
  }
  return data as NodePortCheckResponse
}

export async function suggestNodePorts(
  nodeId: string,
  params: {
    port: number
    protocol?: string
    host_ip?: string
    count?: number
    exclude_application_id?: string
    exclude_service_id?: string
    exclude_route_id?: string
  }
): Promise<SuggestPortsResponse> {
  const sp = new URLSearchParams({
    port: String(params.port),
    protocol: params.protocol ?? "tcp",
    host_ip: params.host_ip ?? "0.0.0.0",
    count: String(params.count ?? 5),
  })
  if (params.exclude_application_id) {
    sp.set("exclude_application_id", params.exclude_application_id)
  }
  if (params.exclude_service_id) {
    sp.set("exclude_service_id", params.exclude_service_id)
  }
  if (params.exclude_route_id) {
    sp.set("exclude_route_id", params.exclude_route_id)
  }
  const res = await fetch(
    `/api/upberth/nodes/${nodeId}/ports/suggest?${sp.toString()}`,
    { cache: "no-store" }
  )
  const data = await res.json().catch(() => ({}))
  if (!res.ok) {
    throw new Error(
      (data as { error?: string }).error ?? "Failed to suggest free ports"
    )
  }
  return data as SuggestPortsResponse
}

export async function parseAppComposePorts(
  appId: string,
  composePortOverrides?: ComposePortOverride[]
): Promise<ParseComposePortsResponse> {
  const res = await fetch(
    `/api/upberth/applications/${appId}/compose-ports/parse`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(
        composePortOverrides
          ? { compose_port_overrides: composePortOverrides }
          : {}
      ),
    }
  )
  const data = await res.json().catch(() => ({}))
  if (!res.ok) {
    throw new Error(
      (data as { error?: string }).error ?? "Failed to parse Compose ports"
    )
  }
  return data as ParseComposePortsResponse
}

export async function saveAppComposePorts(
  appId: string,
  payload: {
    overrides: ComposePortOverride[]
    force_override?: boolean
    override_reason?: string
  }
): Promise<{ ok: boolean; status: number; data: unknown }> {
  const res = await fetch(`/api/upberth/applications/${appId}/compose-ports`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  })
  const data = await res.json().catch(() => ({}))
  return { ok: res.ok, status: res.status, data }
}

export async function checkTemplatePorts(
  templateId: string,
  payload: {
    node_id?: string
    env_overrides?: Record<string, string>
    compose_port_overrides?: ComposePortOverride[]
  }
): Promise<ParseComposePortsResponse> {
  const res = await fetch(
    `/api/upberth/templates/${encodeURIComponent(templateId)}/check-ports`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    }
  )
  const data = await res.json().catch(() => ({}))
  if (!res.ok) {
    throw new Error(
      (data as { error?: string }).error ?? "Failed to check template ports"
    )
  }
  return data as ParseComposePortsResponse
}
