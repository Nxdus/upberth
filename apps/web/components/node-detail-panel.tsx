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
  SquareIcon,
} from "lucide-react"

import { DomainSetup } from "@/components/domain-setup"
import {
  MetricsGridSkeleton,
  TableCardSkeleton,
} from "@/components/loading-states"
import { NodeCleanupPanel } from "@/components/node-cleanup-panel"
import { NodeContainersPanel } from "@/components/node-containers-panel"
import { NodePortsPanel } from "@/components/node-ports-panel"
import { NodeFanControlCard } from "@/components/node-fan-control-card"
import { NodeMetricsGrid } from "@/components/node-metrics-chart"
import { StatusIndicator } from "@/components/status-indicator"
import { useLiveInvalidation } from "@/components/live-events"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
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
import { Spinner } from "@/components/ui/spinner"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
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
  | "general"
  | "resources"
  | "containers"
  | "ports"
  | "proxy"
  | "metrics"
  | "cleanup"

export const NODE_SECTION_LABELS: Record<NodeDetailSection, string> = {
  general: "General",
  resources: "Resources",
  containers: "Containers",
  ports: "Ports",
  proxy: "Proxy",
  metrics: "Metrics",
  cleanup: "Docker Cleanup",
}

const NODE_SECTIONS: NodeDetailSection[] = [
  "general",
  "resources",
  "containers",
  "ports",
  "proxy",
  "metrics",
  "cleanup",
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
            size="icon-sm"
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
        | "default"
        | "secondary",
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
  canManage = true,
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
  canManage?: boolean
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

  useLiveInvalidation(
    ["nodes", "routes", "containers"],
    () => {
      void loadProxyStatus()
    },
    {
      enabled: activeSection === "proxy" && node.status === "online",
      fallbackIntervalMs: 25_000,
    }
  )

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
    <div className="flex flex-col gap-6">
      {/* Node Header */}
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-2.5">
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="Back to nodes"
              render={<Link href="/nodes" />}
            >
              <ArrowLeftIcon />
            </Button>
            <h1 className="min-w-0 text-2xl font-semibold tracking-tight break-words">
              {node.node_name}
            </h1>
            <StatusIndicator status={node.status} />
          </div>
          <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 pl-10 font-mono text-xs text-muted-foreground">
            <span>{node.hostname}</span>
            <span className="text-border">·</span>
            <span>
              {node.os}/{node.arch}
            </span>
            <span className="text-border">·</span>
            <span>agent v{node.agent_version}</span>
            <span className="text-border">·</span>
            <span className="font-sans">
              Last seen {formatTimestamp(node.last_heartbeat_at)}
            </span>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <Button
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

      {/* Horizontal Section Tabs */}
      <Tabs
        value={activeSection}
        onValueChange={(value) => onSelectSection(value as NodeDetailSection)}
        className="gap-6"
      >
        <div className="overflow-x-auto border-b pb-0.5">
          <TabsList variant="line" className="w-fit flex-nowrap justify-start">
            {NODE_SECTIONS.map((section) => {
              const count =
                section === "resources"
                  ? nodeApps.length + nodeServices.length
                  : section === "proxy"
                    ? nodeRoutes.length
                    : 0
              return (
                <TabsTrigger key={section} value={section} className="flex-none">
                  <span>{NODE_SECTION_LABELS[section]}</span>
                  {count > 0 && (
                    <Badge variant="secondary" className="tabular-nums">
                      {count}
                    </Badge>
                  )}
                </TabsTrigger>
              )
            })}
          </TabsList>
        </div>

        {/* GENERAL SECTION */}
        <TabsContent value="general" className="flex flex-col gap-5">
          <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
            <Card size="sm">
              <CardHeader className="items-center">
                <CardDescription>CPU</CardDescription>
                <CardAction className="row-span-1 self-center">
                  <CpuIcon className="size-4 text-muted-foreground" />
                </CardAction>
              </CardHeader>
              <CardContent className="flex-1 gap-2">
                <span className="text-xl font-semibold tabular-nums">
                  {metrics ? `${cpuPct.toFixed(1)}%` : "—"}
                </span>
                <Progress
                  value={Math.round(cpuPct)}
                  aria-label="Node CPU utilization"
                  className="mt-auto gap-0"
                />
              </CardContent>
            </Card>

            <Card size="sm">
              <CardHeader className="items-center">
                <CardDescription>Memory</CardDescription>
                <CardAction className="row-span-1 self-center">
                  <MemoryStickIcon className="size-4 text-muted-foreground" />
                </CardAction>
              </CardHeader>
              <CardContent className="flex-1 gap-2">
                <div className="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
                  <span className="text-xl font-semibold tabular-nums">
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
                  className="mt-auto gap-0"
                />
              </CardContent>
            </Card>

            <Card size="sm">
              <CardHeader className="items-center">
                <CardDescription>Uptime</CardDescription>
                <CardAction className="row-span-1 self-center">
                  <ClockIcon className="size-4 text-muted-foreground" />
                </CardAction>
              </CardHeader>
              <CardContent className="flex-1">
                <span className="text-xl font-semibold tabular-nums">
                  {metrics ? formatUptime(metrics.uptime_secs) : "—"}
                </span>
              </CardContent>
            </Card>

            <Card size="sm">
              <CardHeader className="items-center">
                <CardDescription>Containers</CardDescription>
                <CardAction className="row-span-1 self-center">
                  <BoxIcon className="size-4 text-muted-foreground" />
                </CardAction>
              </CardHeader>
              <CardContent className="flex-1">
                <span className="text-xl font-semibold tabular-nums">
                  {metrics ? metrics.running_containers : "—"}
                </span>
              </CardContent>
            </Card>
          </div>

          <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
            <Card className={cn("h-full", !metrics && "lg:col-span-2")}>
              <CardHeader>
                <CardTitle>Host &amp; System</CardTitle>
              </CardHeader>
              <CardContent>
                <dl className="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-2">
                  <div className="flex min-w-0 flex-col gap-1">
                    <dt className="text-xs text-muted-foreground">Node ID</dt>
                    <dd className="flex min-h-8 min-w-0 items-center gap-1 font-mono text-xs">
                      <span className="truncate">{node.node_id}</span>
                      <CopyIconButton
                        value={node.node_id}
                        label="Node ID"
                        className="shrink-0 text-muted-foreground hover:text-foreground"
                      />
                    </dd>
                  </div>
                  <div className="flex min-w-0 flex-col gap-1">
                    <dt className="text-xs text-muted-foreground">Hostname</dt>
                    <dd className="flex min-h-8 min-w-0 items-center gap-1 font-mono text-xs">
                      <span className="truncate">{node.hostname}</span>
                      <CopyIconButton
                        value={node.hostname}
                        label="Hostname"
                        className="shrink-0 text-muted-foreground hover:text-foreground"
                      />
                    </dd>
                  </div>
                  <div className="flex min-w-0 flex-col gap-1">
                    <dt className="text-xs text-muted-foreground">Platform</dt>
                    <dd className="flex min-h-8 items-center font-mono text-xs">
                      {node.os}/{node.arch}
                    </dd>
                  </div>
                  <div className="flex min-w-0 flex-col gap-1">
                    <dt className="text-xs text-muted-foreground">
                      Agent Version
                    </dt>
                    <dd className="flex min-h-8 items-center font-mono text-xs">
                      v{node.agent_version}
                    </dd>
                  </div>
                  {metrics?.lan_ips && metrics.lan_ips.length > 0 && (
                    <div className="flex min-w-0 flex-col gap-1 sm:col-span-2">
                      <dt className="text-xs text-muted-foreground">
                        {metrics.lan_ips.length > 1 ? "LAN IPs" : "LAN IP"}
                      </dt>
                      <dd className="flex flex-wrap items-center gap-x-4 gap-y-1 font-mono text-xs">
                        {metrics.lan_ips.map((ip) => (
                          <span
                            key={ip}
                            className="inline-flex min-h-8 items-center gap-1"
                          >
                            <span>{ip}</span>
                            <CopyIconButton
                              value={ip}
                              label={`LAN IP ${ip}`}
                              className="shrink-0 text-muted-foreground hover:text-foreground"
                            />
                          </span>
                        ))}
                      </dd>
                    </div>
                  )}
                  <div className="flex min-w-0 flex-col gap-1">
                    <dt className="text-xs text-muted-foreground">
                      Connected Since
                    </dt>
                    <dd className="flex min-h-8 items-center font-mono text-xs text-muted-foreground tabular-nums">
                      {formatTimestamp(node.connected_at)}
                    </dd>
                  </div>
                  <div className="flex min-w-0 flex-col gap-1">
                    <dt className="text-xs text-muted-foreground">
                      Last Heartbeat
                    </dt>
                    <dd className="flex min-h-8 items-center font-mono text-xs text-muted-foreground tabular-nums">
                      {formatTimestamp(node.last_heartbeat_at)}
                    </dd>
                  </div>
                </dl>
              </CardContent>
            </Card>

            {metrics && (
              <Card className="h-full">
                <CardHeader className="items-center">
                  <CardTitle className="flex flex-wrap items-center gap-2">
                    <span>Tailscale</span>
                    <StatusIndicator
                      status={
                        metrics.tailscale?.installed
                          ? metrics.tailscale.connected
                            ? "online"
                            : "offline"
                          : "offline"
                      }
                      label={
                        metrics.tailscale?.installed
                          ? metrics.tailscale.connected
                            ? "Connected"
                            : metrics.tailscale.backend_state || "Disconnected"
                          : "Not installed"
                      }
                    />
                  </CardTitle>
                  {metrics.tailscale?.installed && (
                    <CardAction className="row-span-1 self-center">
                      {metrics.tailscale.connected ? (
                        <Button
                          size="sm"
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
                          size="sm"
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
                    </CardAction>
                  )}
                </CardHeader>
                <CardContent className="gap-4">
                  {metrics.tailscale?.installed ? (
                    <>
                      {!metrics.tailscale.connected && (
                        <div className="flex flex-col gap-2">
                          <div className="flex items-center gap-2">
                            <Input
                              type="password"
                              placeholder="Optional auth key (tskey-auth-...)"
                              aria-label="Tailscale auth key"
                              value={tsAuthKey}
                              onChange={(e) => setTsAuthKey(e.target.value)}
                              className="font-mono text-xs"
                              disabled={tsBusy !== null}
                            />
                            {(tsAuthUrl || metrics.tailscale.auth_url) && (
                              <a
                                href={
                                  tsAuthUrl ?? metrics.tailscale.auth_url ?? "#"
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

                      <dl className="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-2">
                        {metrics.tailscale.tailnet_name && (
                          <div className="flex min-w-0 flex-col gap-1 sm:col-span-2">
                            <dt className="text-xs text-muted-foreground">
                              Tailnet
                            </dt>
                            <dd className="flex min-h-8 min-w-0 items-center gap-1 font-mono text-xs">
                              <span className="truncate">
                                {metrics.tailscale.tailnet_name}
                              </span>
                              <CopyIconButton
                                value={metrics.tailscale.tailnet_name}
                                label="Tailnet"
                                className="shrink-0 text-muted-foreground hover:text-foreground"
                              />
                            </dd>
                          </div>
                        )}
                        {metrics.tailscale.dns_name && (
                          <div className="flex min-w-0 flex-col gap-1 sm:col-span-2">
                            <dt className="text-xs text-muted-foreground">
                              MagicDNS
                            </dt>
                            <dd className="flex min-h-8 min-w-0 items-center gap-1 font-mono text-xs">
                              <span className="truncate">
                                {metrics.tailscale.dns_name.replace(/\.$/, "")}
                              </span>
                              <CopyIconButton
                                value={metrics.tailscale.dns_name.replace(
                                  /\.$/,
                                  ""
                                )}
                                label="MagicDNS"
                                className="shrink-0 text-muted-foreground hover:text-foreground"
                              />
                            </dd>
                          </div>
                        )}
                        {((metrics.tailscale.tailscale_ips?.length ?? 0) > 0 ||
                          metrics.tailscale.tailscale_ip) && (
                          <div className="flex min-w-0 flex-col gap-1 sm:col-span-2">
                            <dt className="text-xs text-muted-foreground">
                              Tailscale IP
                            </dt>
                            <dd className="flex flex-wrap items-center gap-x-4 gap-y-1 font-mono text-xs">
                              {(metrics.tailscale.tailscale_ips?.length
                                ? metrics.tailscale.tailscale_ips
                                : metrics.tailscale.tailscale_ip
                                  ? [metrics.tailscale.tailscale_ip]
                                  : []
                              ).map((ip) => (
                                <span
                                  key={ip}
                                  className="inline-flex min-h-8 min-w-0 items-center gap-1"
                                >
                                  <span className="truncate">{ip}</span>
                                  <CopyIconButton
                                    value={ip}
                                    label={`Tailscale IP ${ip}`}
                                    className="shrink-0 text-muted-foreground hover:text-foreground"
                                  />
                                </span>
                              ))}
                            </dd>
                          </div>
                        )}
                        {(metrics.tailscale.https_enabled != null ||
                          metrics.tailscale.funnel_capable != null) && (
                          <div className="flex min-w-0 flex-col gap-1.5 sm:col-span-2">
                            <dt className="text-xs text-muted-foreground">
                              Capabilities
                            </dt>
                            <dd className="flex flex-wrap items-center gap-1.5">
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
                            </dd>
                          </div>
                        )}
                      </dl>

                      {(metrics.tailscale.health?.length ?? 0) > 0 && (
                        <div className="flex flex-col gap-1 text-xs text-muted-foreground">
                          {metrics.tailscale.health?.map((msg) => (
                            <div key={msg} className="flex items-start gap-1.5">
                              <AlertTriangleIcon className="mt-0.5 size-3.5 shrink-0 text-status-warning" />
                              <span>{msg}</span>
                            </div>
                          ))}
                        </div>
                      )}
                    </>
                  ) : (
                    <div className="flex flex-col items-start gap-2 text-sm text-muted-foreground">
                      <p>
                        Install Tailscale on this host to enable private mesh
                        networking and{" "}
                        <code className="font-mono text-xs">*.ts.net</code>{" "}
                        routes.
                      </p>
                      <a
                        href="https://tailscale.com/download"
                        target="_blank"
                        rel="noopener noreferrer"
                        className="inline-flex items-center gap-1 text-sm font-medium text-foreground underline underline-offset-4"
                      >
                        Install Tailscale
                        <ExternalLinkIcon className="size-3.5" />
                      </a>
                    </div>
                  )}
                </CardContent>
              </Card>
            )}
          </div>

          <Card>
            <CardHeader>
              <CardTitle>Capabilities</CardTitle>
            </CardHeader>
            <CardContent className="grid grid-cols-1 gap-0 divide-y text-sm lg:grid-cols-3 lg:divide-x lg:divide-y-0">
              <div className="flex items-center justify-between gap-4 py-2.5 first:pt-0 lg:py-0 lg:pr-4">
                <span className="font-medium">Docker Engine</span>
                <StatusIndicator
                  status={node.capabilities.docker ? "active" : "offline"}
                  label={
                    node.capabilities.docker ? "Available" : "Not detected"
                  }
                />
              </div>
              <div className="flex items-center justify-between gap-4 py-2.5 lg:px-4 lg:py-0">
                <span className="font-medium">Docker Compose</span>
                <StatusIndicator
                  status={node.capabilities.compose ? "active" : "offline"}
                  label={
                    node.capabilities.compose ? "Available" : "Not detected"
                  }
                />
              </div>
              <div className="flex items-center justify-between gap-4 py-2.5 last:pb-0 lg:py-0 lg:pl-4">
                <span className="font-medium">Caddy Reverse Proxy</span>
                <StatusIndicator
                  status={node.capabilities.caddy ? "active" : "offline"}
                  label={node.capabilities.caddy ? "Available" : "Not detected"}
                />
              </div>
            </CardContent>
          </Card>
        </TabsContent>

        {/* RESOURCES SECTION */}
        <TabsContent value="resources" className="flex flex-col gap-5">
          <Card>
            <CardHeader>
              <CardTitle>Applications ({nodeApps.length})</CardTitle>
              <CardAction>
                <Button
                  size="sm"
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
                <Empty className="py-8">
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
                              size="icon-sm"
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
              <CardTitle>Managed Services ({nodeServices.length})</CardTitle>
              <CardAction>
                <Button
                  size="sm"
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
                <Empty className="py-8">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <DatabaseIcon />
                    </EmptyMedia>
                    <EmptyTitle>No managed services on this node</EmptyTitle>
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
        </TabsContent>

        {/* HOST CONTAINERS SECTION */}
        <TabsContent value="containers" className="flex flex-col gap-5">
          <NodeContainersPanel
            nodeId={node.node_id}
            nodeOnline={isOnline}
            canManage={canManage}
            appsProjectMap={Object.fromEntries(
              apps.map((a) => [a.id, a.project_id])
            )}
          />
        </TabsContent>

        {/* NODE PORTS SECTION */}
        <TabsContent value="ports" className="flex flex-col gap-5">
          <NodePortsPanel nodeId={node.node_id} isOnline={isOnline} />
        </TabsContent>

        {/* PROXY (CADDY) SECTION */}
        <TabsContent value="proxy" className="flex flex-col gap-5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-base font-medium">Caddy Reverse Proxy</h2>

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
                    {proxyActionBusy === "restart" ? "Restarting…" : "Restart"}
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

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
            <Card size="sm">
              <CardHeader>
                <CardDescription>Container</CardDescription>
              </CardHeader>
              <CardContent className="gap-1.5">
                <div>
                  <StatusIndicator
                    status={proxyStatus?.running ? "running" : "offline"}
                    label={proxyStatus?.running ? "Running" : "Stopped"}
                  />
                </div>
                <span className="font-mono text-xs text-muted-foreground">
                  upberth-proxy · caddy:2-alpine
                </span>
              </CardContent>
            </Card>

            <Card size="sm">
              <CardHeader>
                <CardDescription>Admin API</CardDescription>
              </CardHeader>
              <CardContent className="gap-1.5">
                <div>
                  <StatusIndicator
                    status={
                      (proxyStatus?.admin_reachable ?? node.capabilities.caddy)
                        ? "active"
                        : "offline"
                    }
                    label={
                      (proxyStatus?.admin_reachable ?? node.capabilities.caddy)
                        ? "Reachable"
                        : "Unreachable"
                    }
                  />
                </div>
                <span className="font-mono text-xs text-muted-foreground">
                  127.0.0.1:2019
                </span>
              </CardContent>
            </Card>

            <Card size="sm">
              <CardHeader>
                <CardDescription>Bound Routes</CardDescription>
              </CardHeader>
              <CardContent className="gap-0.5">
                <span className="text-xl font-semibold tabular-nums">
                  {nodeRoutes.length}
                </span>
                <span className="font-mono text-xs text-muted-foreground">
                  ports :80 / :443
                </span>
              </CardContent>
            </Card>
          </div>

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
            compact
            collapsibleSummary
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
            <Empty className="min-h-80 border md:max-h-[600px]">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <GlobeIcon />
                </EmptyMedia>
                <EmptyTitle>No routes bound to this node</EmptyTitle>
              </EmptyHeader>
            </Empty>
          ) : (
            <Card>
              <CardContent>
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
              </CardContent>
            </Card>
          )}
        </TabsContent>

        {/* METRICS SECTION */}
        <TabsContent value="metrics" className="flex flex-col gap-5">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-base font-medium">Host Metrics</h2>
            <Button
              size="sm"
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
            <Empty className="min-h-80 border md:max-h-[600px]">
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
              <CardContent className="gap-0 divide-y text-xs">
                {node.metrics.gpus.map((gpu) => (
                  <div
                    key={gpu.index}
                    className="flex flex-wrap items-center justify-between gap-2 py-2.5 first:pt-0 last:pb-0"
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
                          <span>{Math.round(gpu.temperature_celsius)}°C</span>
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
                    size="sm"
                    variant="ghost"
                    render={<Link href="/alerts" />}
                  >
                    All alerts
                    <ArrowRightIcon data-icon="inline-end" />
                  </Button>
                </CardAction>
              </CardHeader>
              <CardContent className="gap-0 divide-y text-xs">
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
        </TabsContent>

        {/* DOCKER CLEANUP SECTION */}
        <TabsContent value="cleanup">
          <NodeCleanupPanel node={node} />
        </TabsContent>
      </Tabs>
    </div>
  )
}
