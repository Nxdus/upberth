"use client"

import * as React from "react"
import Link from "next/link"
import {
  ActivityIcon,
  AlertTriangleIcon,
  ArrowLeftIcon,
  ArrowRightIcon,
  BoxIcon,
  CheckIcon,
  ClockIcon,
  CopyIcon,
  CpuIcon,
  DatabaseIcon,
  ExternalLinkIcon,
  GlobeIcon,
  HardDriveIcon,
  LayersIcon,
  MemoryStickIcon,
  PlayIcon,
  RefreshCwIcon,
  RotateCcwIcon,
  ServerIcon,
  SquareIcon,
  Trash2Icon,
} from "lucide-react"

import { DomainSetup } from "@/components/domain-setup"
import {
  MetricsGridSkeleton,
  TableCardSkeleton,
} from "@/components/loading-states"
import { NodeCleanupPanel } from "@/components/node-cleanup-panel"
import { NodeFanControlCard } from "@/components/node-fan-control-card"
import { NodeMetricsGrid } from "@/components/node-metrics-chart"
import { StatusIndicator } from "@/components/status-indicator"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Input } from "@/components/ui/input"
import { Progress } from "@/components/ui/progress"
import { Separator } from "@/components/ui/separator"
import { Spinner } from "@/components/ui/spinner"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { toast } from "@/components/ui/toast"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import type {
  AlertEventRecord,
  ApplicationRecord,
  ManagedServiceKind,
  ManagedServiceRecord,
  MetricSampleRecord,
  NodeRouteItem,
  ProjectRecord,
  ProxyControlResponse,
  ReconcileNodeProxyResponse,
} from "@/lib/api-types"
import type {
  NodeSnapshot,
  TailscaleControlResponse,
} from "@/lib/control-plane"
import { cn } from "@/lib/utils"

export type NodeDetailSection =
  "general" | "resources" | "proxy" | "metrics" | "cleanup"

export const NODE_SECTION_LABELS: Record<NodeDetailSection, string> = {
  general: "General",
  resources: "Resources",
  proxy: "Proxy",
  metrics: "Metrics",
  cleanup: "Docker Cleanup",
}

const NODE_NAV_ITEMS: Array<{
  id: NodeDetailSection
  label: string
  icon: React.ComponentType<{ className?: string }>
}> = [
  { id: "general", label: "General", icon: ServerIcon },
  { id: "resources", label: "Resources", icon: LayersIcon },
  { id: "proxy", label: "Proxy", icon: GlobeIcon },
  { id: "metrics", label: "Metrics", icon: ActivityIcon },
  { id: "cleanup", label: "Docker Cleanup", icon: Trash2Icon },
]

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`
}

function formatUptime(secs: number): string {
  const days = Math.floor(secs / 86400)
  const hours = Math.floor((secs % 86400) / 3600)
  const mins = Math.floor((secs % 3600) / 60)
  if (days > 0) return `${days}d ${hours}h`
  if (hours > 0) return `${hours}h ${mins}m`
  return `${mins}m`
}

function formatTimestamp(iso: string | null): string {
  if (!iso) return "—"
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return "—"
  return d.toLocaleString()
}

function ServiceKindIcon({ kind }: { kind: ManagedServiceKind }) {
  if (kind === "postgres") {
    return <DatabaseIcon className="size-3.5 shrink-0 text-muted-foreground" />
  }
  if (kind === "redis") {
    return <LayersIcon className="size-3.5 shrink-0 text-muted-foreground" />
  }
  return <HardDriveIcon className="size-3.5 shrink-0 text-muted-foreground" />
}

function CopyIconButton({
  value,
  label,
  className,
}: {
  value: string
  label: string
  className?: string
}) {
  const [copied, setCopied] = React.useState(false)
  const timerRef = React.useRef<number | null>(null)

  React.useEffect(() => {
    return () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current)
    }
  }, [])

  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            type="button"
            size="icon-xs"
            variant="ghost"
            aria-label={`Copy ${label}`}
            className={className}
            onClick={async (event) => {
              event.stopPropagation()
              try {
                await navigator.clipboard.writeText(value)
                toast.add({ type: "success", title: `${label} copied` })
                setCopied(true)
                if (timerRef.current !== null) {
                  window.clearTimeout(timerRef.current)
                }
                timerRef.current = window.setTimeout(
                  () => setCopied(false),
                  1500
                )
              } catch {
                toast.add({
                  type: "error",
                  title: "Could not copy to clipboard",
                })
              }
            }}
          >
            {copied ? (
              <CheckIcon className="text-status-success" />
            ) : (
              <CopyIcon />
            )}
          </Button>
        }
      />
      <TooltipContent>{copied ? "Copied" : `Copy ${label}`}</TooltipContent>
    </Tooltip>
  )
}

function getNodeRoutePresentation(route: NodeRouteItem, node: NodeSnapshot) {
  const mode = route.exposure_mode ?? "domain"
  const path =
    route.path_prefix && route.path_prefix !== "/" ? route.path_prefix : ""

  if (mode === "local_port") {
    const ip = node.metrics?.lan_ips?.[0] ?? node.hostname
    const port = route.listen_port
    const href = ip && port ? `http://${ip}:${port}` : null
    return {
      mode,
      badgeLabel: "LAN Port",
      badgeVariant: "secondary" as const,
      href,
      display: href ?? (port ? `:${port}` : "—"),
      tlsLabel: port ? `:${port} → :${route.target_port}` : "HTTP",
    }
  }

  if (mode === "local_domain") {
    const href = route.host ? `http://${route.host}${path}` : null
    return {
      mode,
      badgeLabel: "Local Host",
      badgeVariant: "secondary" as const,
      href,
      display: href ?? "—",
      tlsLabel: "HTTP",
    }
  }

  if (mode === "tailscale") {
    const isTcp = route.tailscale_protocol === "tcp"
    const rawDns =
      node.metrics?.tailscale?.dns_name?.replace(/\.$/, "") ||
      route.host ||
      null
    const dns =
      rawDns && rawDns !== "tailscale" ? rawDns.replace(/:\d+$/, "") : null
    const portSuffix =
      isTcp || (route.listen_port && route.listen_port !== 443)
        ? `:${route.listen_port ?? 443}`
        : ""
    const href = !isTcp && dns ? `https://${dns}${portSuffix}${path}` : null
    return {
      mode,
      badgeLabel: route.tailscale_funnel
        ? isTcp
          ? "Funnel TCP"
          : "Tailscale Funnel"
        : isTcp
          ? "Tailscale TCP"
          : "Tailscale",
      badgeVariant: (route.tailscale_funnel ? "default" : "secondary") as
        "default" | "secondary",
      href,
      display: isTcp
        ? dns
          ? `tcp://${dns}${portSuffix}`
          : `Tailscale TCP${portSuffix}`
        : (href ?? `Tailscale${portSuffix}${path}`),
      tlsLabel: `${isTcp ? "TCP" : "HTTPS"} :${route.listen_port ?? 443}`,
    }
  }

  const scheme = route.auto_https ? "https" : "http"
  const href = route.host ? `${scheme}://${route.host}${path}` : null
  return {
    mode,
    badgeLabel: "Domain",
    badgeVariant: "outline" as const,
    href,
    display: href ?? "—",
    tlsLabel: route.auto_https ? "Auto-HTTPS" : "HTTP",
  }
}

export function NodeDetailPanel({
  node,
  activeSection,
  projects,
  apps,
  services,
  alertEvents,
  onSelectSection,
  onRefresh,
  refreshing,
}: {
  node: NodeSnapshot
  activeSection: NodeDetailSection
  projects: ProjectRecord[]
  apps: ApplicationRecord[]
  services: ManagedServiceRecord[]
  alertEvents: AlertEventRecord[]
  onSelectSection: (section: NodeDetailSection) => void
  onRefresh: () => void
  refreshing: boolean
}) {
  const [samples, setSamples] = React.useState<MetricSampleRecord[]>([])
  const [metricsStatus, setMetricsStatus] = React.useState<
    "loading" | "ready" | "error"
  >("loading")
  const [nodeRoutes, setNodeRoutes] = React.useState<NodeRouteItem[]>([])
  const [routesStatus, setRoutesStatus] = React.useState<
    "loading" | "ready" | "error"
  >("loading")
  const [reconcilingProxy, setReconcilingProxy] = React.useState(false)
  const [proxyStatus, setProxyStatus] =
    React.useState<ProxyControlResponse | null>(null)
  const [proxyActionBusy, setProxyActionBusy] = React.useState<
    "start" | "restart" | "stop" | "status" | null
  >(null)
  const [proxyError, setProxyError] = React.useState<string | null>(null)
  const [tsBusy, setTsBusy] = React.useState<"up" | "down" | null>(null)
  const [tsAuthKey, setTsAuthKey] = React.useState("")
  const [tsAuthUrl, setTsAuthUrl] = React.useState<string | null>(null)

  async function handleTailscaleControl(action: "up" | "down") {
    setTsBusy(action)
    try {
      const res = await fetch(
        `/api/upberth/nodes/${node.node_id}/tailscale/${action}`,
        {
          method: "POST",
          headers:
            action === "up"
              ? { "Content-Type": "application/json" }
              : undefined,
          body:
            action === "up"
              ? JSON.stringify({ auth_key: tsAuthKey.trim() || undefined })
              : undefined,
        }
      )
      const data = (await res.json().catch(() => ({}))) as Partial<
        TailscaleControlResponse & { error?: string }
      >
      if (data.auth_url) setTsAuthUrl(data.auth_url)
      if (!res.ok || data.success === false) {
        toast.add({
          type: "error",
          title: `Tailscale ${action} failed`,
          description: data.error ?? undefined,
        })
      } else {
        setTsAuthKey("")
        toast.add({
          type: "success",
          title:
            action === "up"
              ? data.auth_url
                ? "Login URL ready"
                : "Tailscale connected"
              : "Tailscale disconnected",
          description: data.auth_url
            ? "Open the login URL to finish connecting."
            : undefined,
        })
      }
      onRefresh()
    } finally {
      setTsBusy(null)
    }
  }

  const projectById = React.useMemo(
    () => new Map(projects.map((p) => [p.id, p])),
    [projects]
  )

  const nodeApps = React.useMemo(
    () => apps.filter((a) => a.node_id === node.node_id),
    [apps, node.node_id]
  )
  const nodeServices = React.useMemo(
    () => services.filter((s) => s.node_id === node.node_id),
    [services, node.node_id]
  )
  const nodeAlerts = React.useMemo(
    () => alertEvents.filter((e) => e.node_id === node.node_id),
    [alertEvents, node.node_id]
  )

  const loadNodeExtras = React.useCallback(async () => {
    const [metricsRes, routesRes] = await Promise.all([
      fetch(`/api/upberth/nodes/${node.node_id}/metrics?limit=30`, {
        cache: "no-store",
      }),
      fetch(`/api/upberth/nodes/${node.node_id}/routes`, {
        cache: "no-store",
      }),
    ])
    if (metricsRes.ok) {
      const m = (await metricsRes.json()) as { samples: MetricSampleRecord[] }
      setSamples(m.samples)
      setMetricsStatus("ready")
    } else {
      setMetricsStatus((prev) => (prev === "ready" ? prev : "error"))
    }
    if (routesRes.ok) {
      const r = (await routesRes.json()) as { routes: NodeRouteItem[] }
      setNodeRoutes(r.routes)
      setRoutesStatus("ready")
    } else {
      setRoutesStatus((prev) => (prev === "ready" ? prev : "error"))
    }
  }, [node.node_id])

  const loadProxyStatus = React.useCallback(async () => {
    if (node.status !== "online") return
    const res = await fetch(`/api/upberth/nodes/${node.node_id}/proxy/status`, {
      method: "POST",
    })
    if (res.ok) {
      const data = (await res.json()) as ProxyControlResponse
      setProxyStatus(data)
    }
  }, [node.node_id, node.status])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      if (active) await loadNodeExtras()
    })()
    return () => {
      active = false
    }
  }, [loadNodeExtras])

  React.useEffect(() => {
    if (activeSection !== "proxy") return
    let active = true
    ;(async () => {
      if (active) await loadProxyStatus()
    })()
    return () => {
      active = false
    }
  }, [activeSection, loadProxyStatus])

  async function handleProxyAction(action: "start" | "restart" | "stop") {
    setProxyActionBusy(action)
    setProxyError(null)
    try {
      const res = await fetch(
        `/api/upberth/nodes/${node.node_id}/proxy/${action}`,
        { method: "POST" }
      )
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        const msg =
          (data as { error?: string }).error ?? `Failed to ${action} proxy`
        setProxyError(msg)
        toast.add({
          type: "error",
          title: `Proxy ${action} failed`,
          description: msg,
        })
        return
      }
      const result = data as ProxyControlResponse
      setProxyStatus(result)
      onRefresh()
      if (result.success) {
        toast.add({
          type: "success",
          title:
            action === "start"
              ? "Caddy proxy started"
              : action === "restart"
                ? "Caddy proxy restarted"
                : "Caddy proxy stopped",
          description: result.output || node.node_name,
        })
      } else {
        const msg = result.error ?? `Proxy ${action} failed`
        setProxyError(msg)
        toast.add({
          type: "error",
          title: `Proxy ${action} failed`,
          description: msg,
        })
      }
    } finally {
      setProxyActionBusy(null)
    }
  }

  async function handleReconcileProxy() {
    setReconcilingProxy(true)
    setProxyError(null)
    try {
      const res = await fetch(
        `/api/upberth/nodes/${node.node_id}/proxy/reconcile`,
        { method: "POST" }
      )
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        const msg =
          (data as { error?: string }).error ?? "Caddy Admin API unreachable"
        setProxyError(msg)
        toast.add({
          type: "error",
          title: "Proxy reconcile failed",
          description: msg,
        })
        await loadProxyStatus()
        return
      }
      const result = data as ReconcileNodeProxyResponse
      toast.add({
        type: "success",
        title: "Proxy routes applied",
        description: `${result.reconciled_routes} route(s) synced on ${node.node_name}`,
      })
      onRefresh()
      await Promise.all([loadNodeExtras(), loadProxyStatus()])
    } finally {
      setReconcilingProxy(false)
    }
  }

  const metrics = node.metrics
  const cpuPct = metrics
    ? Math.min(100, Math.max(0, metrics.cpu_usage_percent))
    : 0
  const memPct =
    metrics && metrics.memory_total_bytes > 0
      ? Math.min(
          100,
          (metrics.memory_used_bytes / metrics.memory_total_bytes) * 100
        )
      : 0
  const isOnline = node.status === "online"

  return (
    <div className="flex flex-col gap-5">
      {/* Node Header */}
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-2.5">
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label="Back to nodes"
              render={<Link href="/nodes" />}
            >
              <ArrowLeftIcon />
            </Button>
            <h1 className="min-w-0 font-heading text-xl font-semibold tracking-tight break-words sm:text-2xl">
              {node.node_name}
            </h1>
            <StatusIndicator status={node.status} />
          </div>
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 pl-7 font-mono text-xs text-muted-foreground">
            <span>{node.hostname}</span>
            <span>
              {node.os}/{node.arch}
            </span>
            <span>agent v{node.agent_version}</span>
          </div>
          <p className="pl-7 text-xs text-muted-foreground">
            Last seen {formatTimestamp(node.last_heartbeat_at)}
          </p>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <Button
            size="sm"
            variant="outline"
            disabled={refreshing}
            onClick={() => {
              onRefresh()
              void loadNodeExtras()
            }}
          >
            {refreshing ? (
              <Spinner data-icon="inline-start" />
            ) : (
              <RefreshCwIcon data-icon="inline-start" />
            )}
            Validate &amp; Sync
          </Button>
        </div>
      </div>

      <Separator />

      {/* Inner Sidebar + Section Content (matches Settings & Applications) */}
      <div className="flex flex-col gap-6 md:flex-row md:items-start">
        <aside className="relative w-full shrink-0 md:w-52 md:border-r md:pr-4">
          <nav
            aria-label="Node sections"
            className="flex gap-1 overflow-x-auto pr-6 pb-1 md:flex-col md:overflow-visible md:pr-0 md:pb-0"
          >
            {NODE_NAV_ITEMS.map((item) => {
              const Icon = item.icon
              const isActive = activeSection === item.id
              const badgeCount =
                item.id === "resources"
                  ? nodeApps.length + nodeServices.length
                  : item.id === "proxy"
                    ? nodeRoutes.length
                    : 0

              return (
                <button
                  key={item.id}
                  type="button"
                  aria-current={isActive ? "page" : undefined}
                  onClick={() => onSelectSection(item.id)}
                  className={cn(
                    "flex shrink-0 items-center justify-between gap-2 px-3 py-2 text-left text-xs transition-colors hover:bg-muted hover:text-foreground md:w-full",
                    isActive
                      ? "bg-accent font-medium text-accent-foreground md:border-l-2 md:border-primary"
                      : "text-muted-foreground"
                  )}
                >
                  <span className="flex items-center gap-2">
                    <Icon className="size-4 shrink-0" />
                    <span>{item.label}</span>
                  </span>
                  {badgeCount > 0 && (
                    <span className="font-mono text-muted-foreground tabular-nums">
                      {badgeCount}
                    </span>
                  )}
                </button>
              )
            })}
          </nav>
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-y-0 right-0 w-8 bg-gradient-to-l from-background to-transparent md:hidden"
          />
        </aside>

        <div className="flex min-w-0 flex-1 flex-col gap-5">
          {/* GENERAL SECTION */}
          {activeSection === "general" && (
            <>
              <section className="grid grid-cols-2 gap-px border bg-border lg:grid-cols-4">
                <div className="flex flex-col justify-between gap-2.5 bg-card p-4">
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <span>CPU</span>
                    <CpuIcon className="size-3.5" />
                  </div>
                  <div className="flex flex-col gap-2">
                    <span className="font-heading text-xl font-semibold tabular-nums">
                      {metrics ? `${cpuPct.toFixed(1)}%` : "—"}
                    </span>
                    <Progress
                      value={Math.round(cpuPct)}
                      aria-label="Node CPU utilization"
                      className="gap-0"
                    />
                  </div>
                </div>

                <div className="flex flex-col justify-between gap-2.5 bg-card p-4">
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <span>Memory</span>
                    <MemoryStickIcon className="size-3.5" />
                  </div>
                  <div className="flex flex-col gap-2">
                    <div className="flex flex-col gap-0.5">
                      <span className="font-heading text-xl font-semibold tabular-nums">
                        {metrics ? `${memPct.toFixed(0)}%` : "—"}
                      </span>
                      {metrics && (
                        <span className="font-mono text-xs text-muted-foreground tabular-nums">
                          {formatGiB(metrics.memory_used_bytes)} /{" "}
                          {formatGiB(metrics.memory_total_bytes)}
                        </span>
                      )}
                    </div>
                    <Progress
                      value={Math.round(memPct)}
                      aria-label="Node memory utilization"
                      className="gap-0"
                    />
                  </div>
                </div>

                <div className="flex flex-col justify-between gap-2.5 bg-card p-4">
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <span>Uptime</span>
                    <ClockIcon className="size-3.5" />
                  </div>
                  <span className="font-heading text-xl font-semibold tabular-nums">
                    {metrics ? formatUptime(metrics.uptime_secs) : "—"}
                  </span>
                </div>

                <div className="flex flex-col justify-between gap-2.5 bg-card p-4">
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <span>Containers</span>
                    <BoxIcon className="size-3.5" />
                  </div>
                  <span className="font-heading text-xl font-semibold tabular-nums">
                    {metrics ? metrics.running_containers : "—"}
                  </span>
                </div>
              </section>

              <div className="flex flex-col gap-5">
                <Card>
                  <CardHeader>
                    <CardTitle>System Specification</CardTitle>
                  </CardHeader>
                  <CardContent className="flex flex-col divide-y text-xs">
                    <div className="group/row flex items-center justify-between gap-4 py-2.5 first:pt-0">
                      <span className="text-muted-foreground">Node ID</span>
                      <div className="flex min-w-0 items-center gap-1.5 font-mono">
                        <span className="truncate">{node.node_id}</span>
                        <CopyIconButton
                          value={node.node_id}
                          label="Node ID"
                          className="opacity-70 transition-opacity group-hover/row:opacity-100 focus-visible:opacity-100"
                        />
                      </div>
                    </div>
                    <div className="flex items-center justify-between gap-4 py-2.5">
                      <span className="text-muted-foreground">Hostname</span>
                      <span className="font-mono">{node.hostname}</span>
                    </div>
                    {metrics?.lan_ips && metrics.lan_ips.length > 0 && (
                      <div className="group/row flex items-start justify-between gap-4 py-2.5">
                        <span className="pt-0.5 text-muted-foreground">
                          {metrics.lan_ips.length > 1 ? "LAN IPs" : "LAN IP"}
                        </span>
                        <div className="flex flex-col items-end gap-1 font-mono">
                          {metrics.lan_ips.map((ip) => (
                            <span
                              key={ip}
                              className="inline-flex items-center gap-1"
                            >
                              <span>{ip}</span>
                              <CopyIconButton
                                value={ip}
                                label={`LAN IP ${ip}`}
                                className="opacity-70 transition-opacity group-hover/row:opacity-100 focus-visible:opacity-100"
                              />
                            </span>
                          ))}
                        </div>
                      </div>
                    )}
                    {metrics &&
                      (metrics.tailscale?.installed ? (
                        <>
                          <div className="flex flex-wrap items-center justify-between gap-3 py-2.5">
                            <span className="text-muted-foreground">
                              Tailscale
                            </span>
                            <div className="flex flex-wrap items-center gap-2">
                              <StatusIndicator
                                status={
                                  metrics.tailscale.connected
                                    ? "online"
                                    : "offline"
                                }
                                label={
                                  metrics.tailscale.connected
                                    ? "Connected"
                                    : metrics.tailscale.backend_state ||
                                      "Disconnected"
                                }
                              />
                              {metrics.tailscale.connected ? (
                                <Button
                                  size="xs"
                                  variant="outline"
                                  disabled={tsBusy !== null}
                                  onClick={() => handleTailscaleControl("down")}
                                >
                                  {tsBusy === "down" ? (
                                    <Spinner data-icon="inline-start" />
                                  ) : (
                                    <SquareIcon data-icon="inline-start" />
                                  )}
                                  Disconnect
                                </Button>
                              ) : (
                                <Button
                                  size="xs"
                                  variant="outline"
                                  disabled={tsBusy !== null}
                                  onClick={() => handleTailscaleControl("up")}
                                >
                                  {tsBusy === "up" ? (
                                    <Spinner data-icon="inline-start" />
                                  ) : (
                                    <PlayIcon data-icon="inline-start" />
                                  )}
                                  Connect
                                </Button>
                              )}
                            </div>
                          </div>
                          {!metrics.tailscale.connected && (
                            <div className="flex flex-col gap-2 py-2.5">
                              <div className="flex items-center gap-2">
                                <Input
                                  type="password"
                                  placeholder="Optional auth key (tskey-auth-...)"
                                  aria-label="Tailscale auth key"
                                  value={tsAuthKey}
                                  onChange={(e) => setTsAuthKey(e.target.value)}
                                  className="h-7 font-mono text-xs"
                                  disabled={tsBusy !== null}
                                />
                                {(tsAuthUrl || metrics.tailscale.auth_url) && (
                                  <a
                                    href={
                                      tsAuthUrl ??
                                      metrics.tailscale.auth_url ??
                                      "#"
                                    }
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    className="inline-flex shrink-0 items-center gap-1 text-xs font-medium underline"
                                  >
                                    Login URL
                                    <ExternalLinkIcon className="size-3" />
                                  </a>
                                )}
                              </div>
                            </div>
                          )}
                          {metrics.tailscale.tailnet_name && (
                            <div className="flex items-center justify-between gap-4 py-2.5">
                              <span className="text-muted-foreground">
                                Tailnet
                              </span>
                              <span className="font-mono">
                                {metrics.tailscale.tailnet_name}
                              </span>
                            </div>
                          )}
                          {((metrics.tailscale.tailscale_ips?.length ?? 0) >
                            0 ||
                            metrics.tailscale.tailscale_ip) && (
                            <div className="group/row flex items-start justify-between gap-4 py-2.5">
                              <span className="text-muted-foreground">
                                Tailscale IP
                              </span>
                              <div className="flex min-w-0 flex-col items-end gap-0.5 font-mono">
                                {(metrics.tailscale.tailscale_ips?.length
                                  ? metrics.tailscale.tailscale_ips
                                  : metrics.tailscale.tailscale_ip
                                    ? [metrics.tailscale.tailscale_ip]
                                    : []
                                ).map((ip) => (
                                  <div
                                    key={ip}
                                    className="flex min-w-0 items-center gap-1"
                                  >
                                    <span className="truncate">{ip}</span>
                                    <CopyIconButton
                                      value={ip}
                                      label="Tailscale IP"
                                      className="opacity-70 transition-opacity group-hover/row:opacity-100 focus-visible:opacity-100"
                                    />
                                  </div>
                                ))}
                              </div>
                            </div>
                          )}
                          {metrics.tailscale.dns_name && (
                            <div className="group/row flex items-center justify-between gap-4 py-2.5">
                              <span className="text-muted-foreground">
                                MagicDNS
                              </span>
                              <div className="flex min-w-0 items-center gap-1 font-mono">
                                <span className="truncate">
                                  {metrics.tailscale.dns_name.replace(
                                    /\.$/,
                                    ""
                                  )}
                                </span>
                                <CopyIconButton
                                  value={metrics.tailscale.dns_name.replace(
                                    /\.$/,
                                    ""
                                  )}
                                  label="MagicDNS"
                                  className="opacity-70 transition-opacity group-hover/row:opacity-100 focus-visible:opacity-100"
                                />
                              </div>
                            </div>
                          )}
                          {(metrics.tailscale.https_enabled != null ||
                            metrics.tailscale.funnel_capable != null) && (
                            <div className="flex flex-wrap items-center justify-between gap-4 py-2.5">
                              <span className="text-muted-foreground">
                                Tailscale Capabilities
                              </span>
                              <div className="flex flex-wrap items-center gap-1.5">
                                {metrics.tailscale.https_enabled != null && (
                                  <Badge
                                    variant={
                                      metrics.tailscale.https_enabled
                                        ? "secondary"
                                        : "outline"
                                    }
                                  >
                                    HTTPS:{" "}
                                    {metrics.tailscale.https_enabled
                                      ? "Enabled"
                                      : "Disabled"}
                                  </Badge>
                                )}
                                {metrics.tailscale.funnel_capable != null && (
                                  <Badge
                                    variant={
                                      metrics.tailscale.funnel_capable
                                        ? "secondary"
                                        : "outline"
                                    }
                                  >
                                    Funnel ACL:{" "}
                                    {metrics.tailscale.funnel_capable
                                      ? "Allowed"
                                      : "Not enabled"}
                                  </Badge>
                                )}
                              </div>
                            </div>
                          )}
                          {(metrics.tailscale.health?.length ?? 0) > 0 && (
                            <div className="flex flex-col gap-1 py-2.5 text-xs text-muted-foreground">
                              {metrics.tailscale.health?.map((msg) => (
                                <div
                                  key={msg}
                                  className="flex items-start gap-1.5"
                                >
                                  <AlertTriangleIcon className="mt-0.5 size-3.5 shrink-0 text-[var(--status-warning)]" />
                                  <span>{msg}</span>
                                </div>
                              ))}
                            </div>
                          )}
                        </>
                      ) : (
                        <div className="flex items-start justify-between gap-4 py-2.5">
                          <span className="text-muted-foreground">
                            Tailscale
                          </span>
                          <div className="flex flex-col items-end gap-0.5 text-right">
                            <span className="text-muted-foreground">
                              Not installed
                            </span>
                            <a
                              href="https://tailscale.com/download"
                              target="_blank"
                              rel="noopener noreferrer"
                              className="inline-flex items-center gap-1 text-xs text-muted-foreground/85 underline"
                            >
                              Install Tailscale to enable *.ts.net routes
                              <ExternalLinkIcon className="size-3" />
                            </a>
                          </div>
                        </div>
                      ))}
                    <div className="flex items-center justify-between gap-4 py-2.5">
                      <span className="text-muted-foreground">Platform</span>
                      <span className="font-mono">
                        {node.os}/{node.arch}
                      </span>
                    </div>
                    <div className="flex items-center justify-between gap-4 py-2.5">
                      <span className="text-muted-foreground">
                        Agent Version
                      </span>
                      <span className="font-mono">v{node.agent_version}</span>
                    </div>
                    <div className="flex items-center justify-between gap-4 py-2.5">
                      <span className="text-muted-foreground">
                        Connected Since
                      </span>
                      <span className="font-mono text-muted-foreground tabular-nums">
                        {formatTimestamp(node.connected_at)}
                      </span>
                    </div>
                    <div className="flex items-center justify-between gap-4 py-2.5 last:pb-0">
                      <span className="text-muted-foreground">
                        Last Heartbeat
                      </span>
                      <span className="font-mono text-muted-foreground tabular-nums">
                        {formatTimestamp(node.last_heartbeat_at)}
                      </span>
                    </div>
                  </CardContent>
                </Card>

                <Card>
                  <CardHeader>
                    <CardTitle>Capabilities</CardTitle>
                  </CardHeader>
                  <CardContent className="grid grid-cols-1 divide-y text-xs lg:grid-cols-3 lg:divide-x lg:divide-y-0">
                    <div className="flex items-center justify-between gap-4 py-2.5 first:pt-0 lg:py-0 lg:pr-4">
                      <span className="font-medium">Docker Engine</span>
                      <StatusIndicator
                        status={node.capabilities.docker ? "active" : "offline"}
                        label={
                          node.capabilities.docker
                            ? "Available"
                            : "Not detected"
                        }
                      />
                    </div>
                    <div className="flex items-center justify-between gap-4 py-2.5 lg:px-4 lg:py-0">
                      <span className="font-medium">Docker Compose</span>
                      <StatusIndicator
                        status={
                          node.capabilities.compose ? "active" : "offline"
                        }
                        label={
                          node.capabilities.compose
                            ? "Available"
                            : "Not detected"
                        }
                      />
                    </div>
                    <div className="flex items-center justify-between gap-4 py-2.5 last:pb-0 lg:py-0 lg:pl-4">
                      <span className="font-medium">Caddy Reverse Proxy</span>
                      <StatusIndicator
                        status={node.capabilities.caddy ? "active" : "offline"}
                        label={
                          node.capabilities.caddy ? "Available" : "Not detected"
                        }
                      />
                    </div>
                  </CardContent>
                </Card>
              </div>
            </>
          )}

          {/* RESOURCES SECTION */}
          {activeSection === "resources" && (
            <>
              <Card>
                <CardHeader>
                  <CardTitle>Applications ({nodeApps.length})</CardTitle>
                  <CardAction>
                    <Button
                      size="xs"
                      variant="ghost"
                      render={<Link href="/applications" />}
                    >
                      All applications
                      <ArrowRightIcon data-icon="inline-end" />
                    </Button>
                  </CardAction>
                </CardHeader>
                <CardContent>
                  {nodeApps.length === 0 ? (
                    <Empty className="border py-8">
                      <EmptyHeader>
                        <EmptyMedia variant="icon">
                          <BoxIcon />
                        </EmptyMedia>
                        <EmptyTitle>
                          No applications assigned to this node
                        </EmptyTitle>
                      </EmptyHeader>
                    </Empty>
                  ) : (
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Application</TableHead>
                          <TableHead>Project</TableHead>
                          <TableHead>Strategy</TableHead>
                          <TableHead>Port</TableHead>
                          <TableHead className="w-10" />
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {nodeApps.map((app) => {
                          const project = projectById.get(app.project_id)
                          return (
                            <TableRow key={app.id}>
                              <TableCell className="font-medium">
                                <Link
                                  href={`/applications/${app.project_id}/${app.id}`}
                                  className="hover:underline"
                                >
                                  {app.name}
                                </Link>
                              </TableCell>
                              <TableCell className="text-muted-foreground">
                                {project?.name ?? "—"}
                              </TableCell>
                              <TableCell>
                                <Badge variant="outline">
                                  {app.build_strategy}
                                </Badge>
                              </TableCell>
                              <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                                :{app.container_port}
                              </TableCell>
                              <TableCell className="text-right">
                                <Button
                                  size="icon-xs"
                                  variant="ghost"
                                  aria-label={`Open ${app.name}`}
                                  render={
                                    <Link
                                      href={`/applications/${app.project_id}/${app.id}`}
                                    />
                                  }
                                >
                                  <ArrowRightIcon />
                                </Button>
                              </TableCell>
                            </TableRow>
                          )
                        })}
                      </TableBody>
                    </Table>
                  )}
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle>
                    Managed Services ({nodeServices.length})
                  </CardTitle>
                  <CardAction>
                    <Button
                      size="xs"
                      variant="ghost"
                      render={<Link href="/services" />}
                    >
                      All services
                      <ArrowRightIcon data-icon="inline-end" />
                    </Button>
                  </CardAction>
                </CardHeader>
                <CardContent>
                  {nodeServices.length === 0 ? (
                    <Empty className="border py-8">
                      <EmptyHeader>
                        <EmptyMedia variant="icon">
                          <DatabaseIcon />
                        </EmptyMedia>
                        <EmptyTitle>
                          No managed services on this node
                        </EmptyTitle>
                      </EmptyHeader>
                    </Empty>
                  ) : (
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Service</TableHead>
                          <TableHead>Image</TableHead>
                          <TableHead>Port</TableHead>
                          <TableHead>Status</TableHead>
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {nodeServices.map((svc) => (
                          <TableRow key={svc.id}>
                            <TableCell className="font-medium">
                              <Link
                                href={`/services/${svc.id}`}
                                className="inline-flex items-center gap-2 hover:underline"
                              >
                                <ServiceKindIcon kind={svc.kind} />
                                {svc.name}
                              </Link>
                            </TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground">
                              {svc.image}
                            </TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                              :{svc.host_port}
                            </TableCell>
                            <TableCell>
                              <StatusIndicator status={svc.status} />
                            </TableCell>
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  )}
                </CardContent>
              </Card>
            </>
          )}

          {/* PROXY (CADDY) SECTION */}
          {activeSection === "proxy" && (
            <>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="font-heading text-sm font-medium">
                  Caddy Reverse Proxy
                </h2>

                <div className="flex flex-wrap items-center gap-2">
                  {proxyStatus?.running || node.capabilities.caddy ? (
                    <>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={!isOnline || Boolean(proxyActionBusy)}
                        onClick={() => void handleProxyAction("restart")}
                      >
                        {proxyActionBusy === "restart" ? (
                          <Spinner data-icon="inline-start" />
                        ) : (
                          <RotateCcwIcon data-icon="inline-start" />
                        )}
                        {proxyActionBusy === "restart"
                          ? "Restarting…"
                          : "Restart"}
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={!isOnline || Boolean(proxyActionBusy)}
                        onClick={() => void handleProxyAction("stop")}
                      >
                        {proxyActionBusy === "stop" ? (
                          <Spinner data-icon="inline-start" />
                        ) : (
                          <SquareIcon data-icon="inline-start" />
                        )}
                        {proxyActionBusy === "stop" ? "Stopping…" : "Stop"}
                      </Button>
                      <Button
                        size="sm"
                        disabled={
                          !isOnline ||
                          reconcilingProxy ||
                          Boolean(proxyActionBusy)
                        }
                        onClick={() => void handleReconcileProxy()}
                      >
                        {reconcilingProxy ? (
                          <Spinner data-icon="inline-start" />
                        ) : (
                          <RefreshCwIcon data-icon="inline-start" />
                        )}
                        {reconcilingProxy ? "Syncing…" : "Reconcile Routes"}
                      </Button>
                    </>
                  ) : (
                    <Button
                      size="sm"
                      disabled={!isOnline || Boolean(proxyActionBusy)}
                      onClick={() => void handleProxyAction("start")}
                    >
                      {proxyActionBusy === "start" ? (
                        <Spinner data-icon="inline-start" />
                      ) : (
                        <PlayIcon data-icon="inline-start" />
                      )}
                      {proxyActionBusy === "start"
                        ? "Starting Proxy…"
                        : "Start Proxy"}
                    </Button>
                  )}
                </div>
              </div>

              <section className="grid grid-cols-1 gap-px border bg-border sm:grid-cols-3">
                <div className="flex flex-col justify-between gap-2 bg-card p-4">
                  <span className="text-xs text-muted-foreground">
                    Container
                  </span>
                  <div className="flex flex-col gap-1">
                    <StatusIndicator
                      status={proxyStatus?.running ? "running" : "offline"}
                      label={proxyStatus?.running ? "Running" : "Stopped"}
                    />
                    <span className="font-mono text-xs text-muted-foreground">
                      upberth-proxy · caddy:2-alpine
                    </span>
                  </div>
                </div>

                <div className="flex flex-col justify-between gap-2 bg-card p-4">
                  <span className="text-xs text-muted-foreground">
                    Admin API
                  </span>
                  <div className="flex flex-col gap-1">
                    <StatusIndicator
                      status={
                        (proxyStatus?.admin_reachable ??
                        node.capabilities.caddy)
                          ? "active"
                          : "offline"
                      }
                      label={
                        (proxyStatus?.admin_reachable ??
                        node.capabilities.caddy)
                          ? "Reachable"
                          : "Unreachable"
                      }
                    />
                    <span className="font-mono text-xs text-muted-foreground">
                      127.0.0.1:2019
                    </span>
                  </div>
                </div>

                <div className="flex flex-col justify-between gap-2 bg-card p-4">
                  <span className="text-xs text-muted-foreground">
                    Bound Routes
                  </span>
                  <div className="flex flex-col gap-1">
                    <span className="font-heading text-xl font-semibold tabular-nums">
                      {nodeRoutes.length}
                    </span>
                    <span className="font-mono text-xs text-muted-foreground">
                      ports :80 / :443
                    </span>
                  </div>
                </div>
              </section>

              {proxyError && (
                <Alert variant="destructive">
                  <AlertTriangleIcon />
                  <AlertTitle>Proxy error</AlertTitle>
                  <AlertDescription className="font-mono text-xs break-all">
                    {proxyError}
                  </AlertDescription>
                </Alert>
              )}

              <DomainSetup
                nodeId={node.node_id}
                primaryAction={false}
                onChanged={() => void loadNodeExtras()}
              />

              {routesStatus === "loading" ? (
                <TableCardSkeleton
                  headers={[
                    "Mode",
                    "URL / Target",
                    "Application",
                    "Upstream",
                    "TLS / Port",
                  ]}
                  columns={["badge", "mono", "text", "mono", "badge"]}
                  rows={2}
                  label="Loading node routes…"
                />
              ) : nodeRoutes.length === 0 ? (
                <Empty className="border bg-card py-10">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <GlobeIcon />
                    </EmptyMedia>
                    <EmptyTitle>No routes bound to this node</EmptyTitle>
                  </EmptyHeader>
                </Empty>
              ) : (
                <div className="border bg-card">
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>Mode</TableHead>
                        <TableHead>URL / Target</TableHead>
                        <TableHead>Application</TableHead>
                        <TableHead>Upstream</TableHead>
                        <TableHead>TLS / Port</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {nodeRoutes.map((r) => {
                        const routeInfo = getNodeRoutePresentation(r, node)
                        return (
                          <TableRow key={r.id}>
                            <TableCell>
                              <Badge variant={routeInfo.badgeVariant}>
                                {routeInfo.badgeLabel}
                              </Badge>
                            </TableCell>
                            <TableCell className="font-mono text-xs font-medium">
                              <div className="flex items-center gap-1.5">
                                {routeInfo.href ? (
                                  <a
                                    href={routeInfo.href}
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    className="inline-flex min-w-0 items-center gap-1.5 hover:underline"
                                  >
                                    <span className="truncate">
                                      {routeInfo.display}
                                    </span>
                                    <ExternalLinkIcon className="size-3 shrink-0 text-muted-foreground" />
                                  </a>
                                ) : (
                                  <span>{routeInfo.display}</span>
                                )}
                                {routeInfo.href && (
                                  <CopyIconButton
                                    value={routeInfo.href}
                                    label="URL"
                                  />
                                )}
                              </div>
                            </TableCell>
                            <TableCell>
                              <Link
                                href={`/applications/${r.project_id}/${r.application_id}`}
                                className="font-medium hover:underline"
                              >
                                {r.application_name}
                              </Link>
                            </TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                              127.0.0.1:{r.target_port}
                            </TableCell>
                            <TableCell>
                              <Badge variant="outline" className="font-mono">
                                {routeInfo.tlsLabel}
                              </Badge>
                            </TableCell>
                          </TableRow>
                        )
                      })}
                    </TableBody>
                  </Table>
                </div>
              )}
            </>
          )}

          {/* METRICS SECTION */}
          {activeSection === "metrics" && (
            <>
              <div className="flex items-center justify-between gap-2">
                <h2 className="font-heading text-sm font-medium">
                  Host Metrics
                </h2>
                <Button
                  size="xs"
                  variant="outline"
                  onClick={() => void loadNodeExtras()}
                >
                  <RefreshCwIcon data-icon="inline-start" />
                  Refresh
                </Button>
              </div>

              {metricsStatus === "loading" ? (
                <MetricsGridSkeleton count={6} label="Loading node metrics…" />
              ) : samples.length === 0 ? (
                <Empty className="border bg-card py-10">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <ActivityIcon />
                    </EmptyMedia>
                    <EmptyTitle>No metric samples recorded yet</EmptyTitle>
                  </EmptyHeader>
                </Empty>
              ) : (
                <NodeMetricsGrid samples={samples} />
              )}

              {node.metrics?.gpus && node.metrics.gpus.length > 0 && (
                <Card>
                  <CardHeader>
                    <CardTitle>GPUs ({node.metrics.gpus.length})</CardTitle>
                  </CardHeader>
                  <CardContent className="flex flex-col gap-2 text-xs">
                    {node.metrics.gpus.map((gpu) => (
                      <div
                        key={gpu.index}
                        className="flex flex-wrap items-center justify-between gap-2 border px-3 py-2"
                      >
                        <span className="font-medium">
                          #{gpu.index} {gpu.name}
                        </span>
                        <div className="flex items-center gap-3 font-mono text-muted-foreground tabular-nums">
                          {gpu.utilization_percent !== null &&
                            gpu.utilization_percent !== undefined && (
                              <span>
                                {Math.round(gpu.utilization_percent)}% util
                              </span>
                            )}
                          {gpu.memory_used_mb !== null &&
                            gpu.memory_total_mb !== null &&
                            gpu.memory_used_mb !== undefined &&
                            gpu.memory_total_mb !== undefined && (
                              <span>
                                {gpu.memory_used_mb} / {gpu.memory_total_mb} MiB
                              </span>
                            )}
                          {gpu.temperature_celsius !== null &&
                            gpu.temperature_celsius !== undefined && (
                              <span>
                                {Math.round(gpu.temperature_celsius)}°C
                              </span>
                            )}
                        </div>
                      </div>
                    ))}
                  </CardContent>
                </Card>
              )}

              <NodeFanControlCard
                nodeId={node.node_id}
                isOnline={node.status === "online"}
              />

              {nodeAlerts.length > 0 && (
                <Card>
                  <CardHeader>
                    <CardTitle>Node Alerts ({nodeAlerts.length})</CardTitle>
                    <CardAction>
                      <Button
                        size="xs"
                        variant="ghost"
                        render={<Link href="/observability" />}
                      >
                        Observability
                        <ArrowRightIcon data-icon="inline-end" />
                      </Button>
                    </CardAction>
                  </CardHeader>
                  <CardContent className="flex flex-col divide-y text-xs">
                    {nodeAlerts.slice(0, 5).map((ev) => (
                      <div
                        key={ev.id}
                        className="flex items-center justify-between gap-3 py-2.5 first:pt-0 last:pb-0"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <AlertTriangleIcon className="size-3.5 shrink-0 text-destructive" />
                          <span className="truncate">{ev.message}</span>
                        </div>
                        <span className="shrink-0 font-mono text-muted-foreground tabular-nums">
                          {new Date(ev.created_at).toLocaleString()}
                        </span>
                      </div>
                    ))}
                  </CardContent>
                </Card>
              )}
            </>
          )}

          {/* DOCKER CLEANUP SECTION */}
          {activeSection === "cleanup" && <NodeCleanupPanel node={node} />}
        </div>
      </div>
    </div>
  )
}
