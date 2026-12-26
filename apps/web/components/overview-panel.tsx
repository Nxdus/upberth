"use client"

import * as React from "react"
import Link from "next/link"
import {
  AlertTriangleIcon,
  ClockIcon,
  CpuIcon,
  FolderPlusIcon,
  MemoryStickIcon,
  MoreHorizontalIcon,
  PlusIcon,
  ScrollTextIcon,
} from "lucide-react"

import { DeploymentSheet } from "@/components/deployment-sheet"
import { PageHeader } from "@/components/layout/page-header"
import {
  KpiStripSkeleton,
  TableCardSkeleton,
} from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert"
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
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import {
  Empty,
  EmptyContent,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Progress, ProgressLabel } from "@/components/ui/progress"
import { Separator } from "@/components/ui/separator"
import { Skeleton } from "@/components/ui/skeleton"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { DOMAIN_ICONS, getServiceKindIcon } from "@/lib/icons"
import type {
  AlertEventRecord,
  ApplicationRecord,
  DeploymentRecord,
  ManagedServiceRecord,
  ProjectRecord,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"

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

function formatRelativeTime(iso: string, referenceMs: number): string {
  const ts = Date.parse(iso)
  if (Number.isNaN(ts)) return "—"
  const diffSecs = Math.max(0, Math.floor((referenceMs - ts) / 1000))
  if (diffSecs < 60) return `${diffSecs}s ago`
  const mins = Math.floor(diffSecs / 60)
  if (mins < 60) return `${mins}m ago`
  const hours = Math.floor(mins / 60)
  if (hours < 24) return `${hours}h ago`
  const days = Math.floor(hours / 24)
  return `${days}d ago`
}

function formatDuration(
  startedAt: string | null,
  finishedAt: string | null
): string | null {
  if (!startedAt || !finishedAt) return null
  const start = Date.parse(startedAt)
  const end = Date.parse(finishedAt)
  if (Number.isNaN(start) || Number.isNaN(end) || end < start) return null
  const secs = Math.round((end - start) / 1000)
  if (secs < 60) return `${secs}s`
  return `${Math.floor(secs / 60)}m ${secs % 60}s`
}

export function OverviewPanel({
  nodes,
  projects,
  apps,
  recentDeployments,
  services,
  servicesStatus,
  workspaceLoading = false,
  workspaceLoadError = false,
  onRetryServices,
  alertEvents,
  fetchedAt,
  onOpenNewProject,
  onOpenEnrollNode,
  onOpenNewApp,
}: {
  nodes: NodeSnapshot[]
  projects: ProjectRecord[]
  apps: ApplicationRecord[]
  recentDeployments: DeploymentRecord[]
  services: ManagedServiceRecord[]
  servicesStatus: "loading" | "ready" | "error"
  workspaceLoading?: boolean
  workspaceLoadError?: boolean
  onRetryServices: () => void
  alertEvents: AlertEventRecord[]
  fetchedAt: string
  onOpenNewProject: () => void
  onOpenEnrollNode: () => void
  onOpenNewApp: () => void
}) {
  const [inspectDeploymentId, setInspectDeploymentId] = React.useState<
    string | null
  >(null)

  const referenceMs = React.useMemo(() => {
    const parsed = Date.parse(fetchedAt)
    return Number.isNaN(parsed) ? 0 : parsed
  }, [fetchedAt])

  const projectById = React.useMemo(
    () => new Map(projects.map((p) => [p.id, p])),
    [projects]
  )
  const appById = React.useMemo(
    () => new Map(apps.map((a) => [a.id, a])),
    [apps]
  )

  const onlineNodes = nodes.filter((n) => n.status === "online")
  const nodesWithMetrics = onlineNodes.filter((n) => n.metrics !== null)

  const totalContainers = nodesWithMetrics.reduce(
    (sum, n) => sum + (n.metrics?.running_containers ?? 0),
    0
  )
  const avgCpu =
    nodesWithMetrics.length > 0
      ? nodesWithMetrics.reduce(
          (sum, n) => sum + (n.metrics?.cpu_usage_percent ?? 0),
          0
        ) / nodesWithMetrics.length
      : null

  const totalMemUsed = nodesWithMetrics.reduce(
    (sum, n) => sum + (n.metrics?.memory_used_bytes ?? 0),
    0
  )
  const totalMemCap = nodesWithMetrics.reduce(
    (sum, n) => sum + (n.metrics?.memory_total_bytes ?? 0),
    0
  )
  const memPercent =
    totalMemCap > 0 ? Math.min(100, (totalMemUsed / totalMemCap) * 100) : null

  const runningServices = services.filter(
    (s) => s.status.toLowerCase() === "running"
  ).length

  const hasProjects = projects.length > 0

  const offlineNodes = nodes.filter((node) => node.status === "offline")
  const clusterStatus = workspaceLoading
    ? { status: "unknown", label: "Checking node status" }
    : workspaceLoadError
      ? { status: "unknown", label: "Partial workspace data" }
      : nodes.length === 0
        ? { status: "offline", label: "No nodes enrolled" }
        : offlineNodes.length
          ? { status: "degraded", label: `${offlineNodes.length} offline` }
          : { status: "healthy", label: "All nodes online" }

  const NodesIcon = DOMAIN_ICONS.nodes
  const AppsIcon = DOMAIN_ICONS.applications
  const ServicesIcon = DOMAIN_ICONS.services
  const ObservabilityIcon = DOMAIN_ICONS.observability
  const DeploymentsIcon = DOMAIN_ICONS.deployments

  return (
    <div className="flex flex-col gap-6">
      <PageHeader
        title="Workspace Overview"
        status={
          <StatusIndicator
            status={clusterStatus.status}
            label={clusterStatus.label}
          />
        }
        actions={
          <>
            <Button onClick={hasProjects ? onOpenNewApp : onOpenNewProject}>
              {hasProjects ? (
                <>
                  <PlusIcon data-icon="inline-start" />
                  New Application
                </>
              ) : (
                <>
                  <FolderPlusIcon data-icon="inline-start" />
                  New Project
                </>
              )}
            </Button>
            <DropdownMenu>
              <DropdownMenuTrigger
                render={
                  <Button
                    variant="outline"
                    size="icon"
                    aria-label="More workspace actions"
                  />
                }
              >
                <MoreHorizontalIcon />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuGroup>
                  {hasProjects && (
                    <DropdownMenuItem onClick={onOpenNewProject}>
                      <FolderPlusIcon />
                      <span>New Project</span>
                    </DropdownMenuItem>
                  )}
                  <DropdownMenuItem onClick={onOpenEnrollNode}>
                    <NodesIcon />
                    <span>Enroll Node</span>
                  </DropdownMenuItem>
                </DropdownMenuGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          </>
        }
      />

      {offlineNodes.length > 0 && (
        <Alert variant="destructive">
          <AlertTriangleIcon />
          <AlertTitle>
            {offlineNodes.length === 1
              ? `${offlineNodes[0].node_name} is offline`
              : `${offlineNodes.length} nodes are offline`}
          </AlertTitle>
          <AlertDescription>
            Check node connectivity and agent health to restore deployments.
          </AlertDescription>
          <AlertAction>
            <Button
              size="sm"
              variant="outline"
              className="text-foreground"
              render={
                <Link
                  href={
                    offlineNodes.length === 1
                      ? `/nodes/${offlineNodes[0].node_id}`
                      : "/nodes"
                  }
                />
              }
            >
              {offlineNodes.length === 1 ? "View node" : "View nodes"}
            </Button>
          </AlertAction>
        </Alert>
      )}

      {workspaceLoading ? (
        <KpiStripSkeleton count={4} />
      ) : (
        <section
          aria-label="Workspace summary"
          className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4"
        >
          <Link href="/nodes" className="group block rounded-xl outline-none">
            <Card className="h-full transition-colors group-hover:border-foreground/25 group-focus-visible:ring-2 group-focus-visible:ring-ring">
              <CardHeader className="flex flex-row items-center justify-between pb-2">
                <CardTitle className="text-sm font-medium text-muted-foreground">
                  Nodes
                </CardTitle>
                <NodesIcon className="size-4 text-muted-foreground" />
              </CardHeader>
              <CardContent className="flex flex-col gap-1">
                <div className="text-2xl font-semibold tracking-tight tabular-nums">
                  {onlineNodes.length}
                  <span className="ml-1.5 text-sm font-normal text-muted-foreground">
                    / {nodes.length} online
                  </span>
                </div>
                <p className="text-xs text-muted-foreground tabular-nums">
                  {totalContainers} running container
                  {totalContainers === 1 ? "" : "s"}
                </p>
              </CardContent>
            </Card>
          </Link>

          <Link
            href="/applications"
            className="group block rounded-xl outline-none"
          >
            <Card className="h-full transition-colors group-hover:border-foreground/25 group-focus-visible:ring-2 group-focus-visible:ring-ring">
              <CardHeader className="flex flex-row items-center justify-between pb-2">
                <CardTitle className="text-sm font-medium text-muted-foreground">
                  Applications
                </CardTitle>
                <AppsIcon className="size-4 text-muted-foreground" />
              </CardHeader>
              <CardContent className="flex flex-col gap-1">
                <div className="text-2xl font-semibold tracking-tight tabular-nums">
                  {apps.length}
                </div>
                <p className="text-xs text-muted-foreground tabular-nums">
                  {projects.length} project{projects.length === 1 ? "" : "s"}
                </p>
              </CardContent>
            </Card>
          </Link>

          <Link
            href="/services"
            className="group block rounded-xl outline-none"
          >
            <Card className="h-full transition-colors group-hover:border-foreground/25 group-focus-visible:ring-2 group-focus-visible:ring-ring">
              <CardHeader className="flex flex-row items-center justify-between pb-2">
                <CardTitle className="text-sm font-medium text-muted-foreground">
                  Services
                </CardTitle>
                <ServicesIcon className="size-4 text-muted-foreground" />
              </CardHeader>
              <CardContent className="flex flex-col gap-1">
                {servicesStatus === "loading" ? (
                  <div
                    className="flex flex-col gap-1.5"
                    role="status"
                    aria-label="Loading services…"
                  >
                    <Skeleton className="h-7 w-16" />
                    <Skeleton className="h-3.5 w-24" />
                  </div>
                ) : (
                  <>
                    <div className="text-2xl font-semibold tracking-tight tabular-nums">
                      {servicesStatus === "ready" ? runningServices : "—"}
                      {servicesStatus === "ready" && (
                        <span className="ml-1.5 text-sm font-normal text-muted-foreground">
                          / {services.length}
                        </span>
                      )}
                    </div>
                    <p className="text-xs text-muted-foreground">
                      {servicesStatus === "error"
                        ? "Services unavailable"
                        : services.length === 0
                          ? "None provisioned"
                          : "Managed instances"}
                    </p>
                  </>
                )}
              </CardContent>
            </Card>
          </Link>

          <Link
            href="/observability"
            className="group block rounded-xl outline-none"
          >
            <Card className="h-full transition-colors group-hover:border-foreground/25 group-focus-visible:ring-2 group-focus-visible:ring-ring">
              <CardHeader className="flex flex-row items-center justify-between pb-2">
                <CardTitle className="text-sm font-medium text-muted-foreground">
                  Cluster Load
                </CardTitle>
                <ObservabilityIcon className="size-4 text-muted-foreground" />
              </CardHeader>
              <CardContent className="flex flex-col gap-2">
                {avgCpu !== null && memPercent !== null ? (
                  <>
                    <div className="flex items-baseline justify-between gap-2">
                      <span className="text-2xl font-semibold tracking-tight tabular-nums">
                        {avgCpu.toFixed(1)}%
                      </span>
                      <span className="text-xs text-muted-foreground tabular-nums">
                        RAM {memPercent.toFixed(0)}%
                      </span>
                    </div>
                    <Progress
                      value={Math.round(memPercent)}
                      aria-label="Cluster memory utilization"
                      className="gap-0"
                    />
                  </>
                ) : (
                  <>
                    <div className="text-2xl font-semibold tracking-tight text-muted-foreground">
                      N/A
                    </div>
                    <p className="text-xs text-muted-foreground">
                      Awaiting telemetry
                    </p>
                  </>
                )}
              </CardContent>
            </Card>
          </Link>
        </section>
      )}

      <div className="grid grid-cols-1 gap-6 xl:grid-cols-12">
        <div className="flex flex-col gap-6 xl:col-span-8">
          <Card>
            <CardHeader>
              <CardTitle>Recent Deployments</CardTitle>
              <CardAction>
                <Button
                  size="sm"
                  variant="ghost"
                  render={<Link href="/deployments" />}
                >
                  View all
                </Button>
              </CardAction>
            </CardHeader>
            <CardContent>
              {workspaceLoading ? (
                <TableCardSkeleton
                  headers={["Application", "Status", "Release", "Time", ""]}
                  columns={["text", "status", "mono", "mono", "action"]}
                  rows={3}
                  label="Loading recent deployments…"
                />
              ) : recentDeployments.length === 0 ? (
                <Empty className="py-8">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <DeploymentsIcon />
                    </EmptyMedia>
                    <EmptyTitle>No deployments yet</EmptyTitle>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      variant="outline"
                      onClick={hasProjects ? onOpenNewApp : onOpenNewProject}
                    >
                      {hasProjects ? (
                        <>
                          <PlusIcon data-icon="inline-start" />
                          New Application
                        </>
                      ) : (
                        <>
                          <FolderPlusIcon data-icon="inline-start" />
                          New Project
                        </>
                      )}
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : (
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Application</TableHead>
                      <TableHead>Status</TableHead>
                      <TableHead className="hidden md:table-cell">
                        Release
                      </TableHead>
                      <TableHead className="hidden sm:table-cell">
                        Time
                      </TableHead>
                      <TableHead className="w-12 text-right">Logs</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {recentDeployments.map((dep) => {
                      const app = appById.get(dep.application_id)
                      const project = app
                        ? projectById.get(app.project_id)
                        : undefined
                      const sourceLabel = dep.commit_sha
                        ? `${dep.commit_sha.slice(0, 7)}${dep.commit_message ? ` ${dep.commit_message}` : ""}`
                        : (dep.image_tag ?? "manual")
                      const duration = formatDuration(
                        dep.started_at,
                        dep.finished_at
                      )

                      return (
                        <TableRow key={dep.id}>
                          <TableCell>
                            <div className="flex min-w-0 items-center gap-2">
                              {app ? (
                                <Link
                                  href={`/applications/${app.project_id}/${app.id}?tab=deployments&deployment=${encodeURIComponent(dep.id)}`}
                                  className="flex min-w-0 flex-col hover:underline"
                                >
                                  <span className="truncate font-medium">
                                    {app.name}
                                  </span>
                                  {project && (
                                    <span className="truncate text-xs text-muted-foreground">
                                      {project.name}
                                    </span>
                                  )}
                                  <span className="truncate text-xs text-muted-foreground sm:hidden">
                                    {formatRelativeTime(
                                      dep.created_at,
                                      referenceMs
                                    )}
                                  </span>
                                </Link>
                              ) : (
                                <span className="truncate font-medium">
                                  {dep.application_id.slice(0, 8)}
                                </span>
                              )}
                              {dep.preview_pr_number && (
                                <Badge variant="outline">
                                  PR #{dep.preview_pr_number}
                                </Badge>
                              )}
                            </div>
                          </TableCell>
                          <TableCell>
                            <StatusIndicator status={dep.status} />
                          </TableCell>
                          <TableCell className="hidden max-w-52 truncate font-mono text-xs text-muted-foreground md:table-cell">
                            {sourceLabel}
                          </TableCell>
                          <TableCell className="hidden font-mono text-xs text-muted-foreground tabular-nums sm:table-cell">
                            <Tooltip>
                              <TooltipTrigger className="cursor-default">
                                {formatRelativeTime(
                                  dep.created_at,
                                  referenceMs
                                )}
                                {duration ? ` (${duration})` : ""}
                              </TooltipTrigger>
                              <TooltipContent>
                                {new Date(dep.created_at).toLocaleString()}
                              </TooltipContent>
                            </Tooltip>
                          </TableCell>
                          <TableCell className="text-right">
                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <Button
                                    size="icon-sm"
                                    variant="ghost"
                                    aria-label={`Inspect build logs for ${app?.name ?? dep.id}`}
                                    onClick={() =>
                                      setInspectDeploymentId(dep.id)
                                    }
                                  />
                                }
                              >
                                <ScrollTextIcon />
                              </TooltipTrigger>
                              <TooltipContent>
                                Inspect build logs
                              </TooltipContent>
                            </Tooltip>
                          </TableCell>
                        </TableRow>
                      )
                    })}
                  </TableBody>
                </Table>
              )}
            </CardContent>
          </Card>
        </div>

        <div className="flex flex-col gap-6 xl:col-span-4">
          <Card>
            <CardHeader>
              <CardTitle>Nodes</CardTitle>
              <CardAction>
                <Button
                  size="sm"
                  variant="ghost"
                  render={<Link href="/nodes" />}
                >
                  Manage
                </Button>
              </CardAction>
            </CardHeader>
            <CardContent className="flex flex-col gap-4">
              {workspaceLoading ? (
                <div
                  className="flex flex-col gap-2.5"
                  role="status"
                  aria-label="Loading nodes…"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="flex flex-col gap-1.5">
                      <Skeleton className="h-4 w-28" />
                      <Skeleton className="h-3 w-36" />
                    </div>
                    <Skeleton className="h-5 w-16 rounded-full" />
                  </div>
                  <Skeleton className="h-2 w-full" />
                  <Skeleton className="h-2 w-full" />
                </div>
              ) : nodes.length === 0 ? (
                <Empty className="py-6">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <NodesIcon />
                    </EmptyMedia>
                    <EmptyTitle>No nodes enrolled</EmptyTitle>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button variant="outline" onClick={onOpenEnrollNode}>
                      <NodesIcon data-icon="inline-start" />
                      Enroll Node
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : (
                nodes.slice(0, 4).map((node, index) => {
                  const metrics = node.metrics
                  const cpuPct = metrics
                    ? Math.min(100, Math.max(0, metrics.cpu_usage_percent))
                    : 0
                  const memPct =
                    metrics && metrics.memory_total_bytes > 0
                      ? Math.min(
                          100,
                          (metrics.memory_used_bytes /
                            metrics.memory_total_bytes) *
                            100
                        )
                      : 0

                  return (
                    <React.Fragment key={node.node_id}>
                      {index > 0 && <Separator />}
                      <div className="flex flex-col gap-2.5">
                        <div className="flex items-start justify-between gap-2">
                          <div className="flex min-w-0 flex-col gap-0.5">
                            <Link
                              href={`/nodes/${node.node_id}`}
                              className="truncate text-sm font-medium hover:underline"
                            >
                              {node.node_name}
                            </Link>
                            <div className="flex flex-wrap items-center gap-2 font-mono text-xs text-muted-foreground">
                              <span>
                                {node.os}/{node.arch}
                              </span>
                              {metrics && (
                                <span className="inline-flex items-center gap-1 tabular-nums">
                                  <ClockIcon className="size-3.5" />
                                  {formatUptime(metrics.uptime_secs)}
                                </span>
                              )}
                            </div>
                          </div>
                          <StatusIndicator status={node.status} />
                        </div>

                        {metrics && (
                          <div className="flex flex-col gap-2">
                            <Progress
                              value={Math.round(cpuPct)}
                              className="gap-1.5"
                            >
                              <div className="flex w-full items-center justify-between text-xs">
                                <ProgressLabel className="inline-flex items-center gap-1.5 text-muted-foreground">
                                  <CpuIcon className="size-3.5" />
                                  CPU
                                </ProgressLabel>
                                <span className="font-mono text-muted-foreground tabular-nums">
                                  {cpuPct.toFixed(1)}%
                                </span>
                              </div>
                            </Progress>

                            <Progress
                              value={Math.round(memPct)}
                              className="gap-1.5"
                            >
                              <div className="flex w-full items-center justify-between text-xs">
                                <ProgressLabel className="inline-flex items-center gap-1.5 text-muted-foreground">
                                  <MemoryStickIcon className="size-3.5" />
                                  Memory
                                </ProgressLabel>
                                <span className="font-mono text-muted-foreground tabular-nums">
                                  {formatGiB(metrics.memory_used_bytes)} /{" "}
                                  {formatGiB(metrics.memory_total_bytes)}
                                </span>
                              </div>
                            </Progress>
                          </div>
                        )}
                      </div>
                    </React.Fragment>
                  )
                })
              )}
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>Managed Services</CardTitle>
              <CardAction>
                <Button
                  size="sm"
                  variant="ghost"
                  render={<Link href="/services" />}
                >
                  Manage
                </Button>
              </CardAction>
            </CardHeader>
            <CardContent>
              {workspaceLoading || servicesStatus === "loading" ? (
                <div
                  className="flex flex-col gap-2.5"
                  role="status"
                  aria-label="Loading services…"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <Skeleton className="size-4 shrink-0" />
                      <Skeleton className="h-3.5 w-28" />
                    </div>
                    <Skeleton className="h-5 w-16 rounded-full" />
                  </div>
                  <Separator />
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <Skeleton className="size-4 shrink-0" />
                      <Skeleton className="h-3.5 w-24" />
                    </div>
                    <Skeleton className="h-5 w-16 rounded-full" />
                  </div>
                </div>
              ) : servicesStatus === "error" ? (
                <div className="flex items-center justify-between gap-2 text-sm text-muted-foreground">
                  <span>Unable to load services</span>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={onRetryServices}
                  >
                    Retry
                  </Button>
                </div>
              ) : services.length === 0 ? (
                <div className="flex items-center justify-between gap-2 text-sm text-muted-foreground">
                  <span>No services provisioned</span>
                  <Button
                    size="sm"
                    variant="outline"
                    render={<Link href="/services" />}
                  >
                    Provision
                  </Button>
                </div>
              ) : (
                <div className="flex flex-col gap-3">
                  {services.slice(0, 4).map((svc, index) => {
                    const KindIcon = getServiceKindIcon(svc.kind)
                    return (
                      <React.Fragment key={svc.id}>
                        {index > 0 && <Separator />}
                        <div className="flex items-center justify-between gap-2 text-sm">
                          <div className="flex min-w-0 items-center gap-2">
                            <KindIcon className="size-4 shrink-0 text-muted-foreground" />
                            <Link
                              href={`/services/${svc.id}`}
                              className="truncate font-medium hover:underline"
                            >
                              {svc.name}
                            </Link>
                            <span className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
                              :{svc.host_port}
                            </span>
                          </div>
                          <StatusIndicator status={svc.status} />
                        </div>
                      </React.Fragment>
                    )
                  })}
                </div>
              )}
            </CardContent>
          </Card>

          {alertEvents.length > 0 && (
            <Card>
              <CardHeader>
                <CardTitle>Recent Alerts</CardTitle>
                <CardAction>
                  <Button
                    size="sm"
                    variant="ghost"
                    render={<Link href="/alerts" />}
                  >
                    View all
                  </Button>
                </CardAction>
              </CardHeader>
              <CardContent className="flex flex-col gap-3">
                {alertEvents.slice(0, 3).map((ev, index) => (
                  <React.Fragment key={ev.id}>
                    {index > 0 && <Separator />}
                    <div className="flex flex-col gap-1 text-sm">
                      <div className="flex items-center justify-between gap-2">
                        <span className="inline-flex min-w-0 items-center gap-1.5 font-medium text-destructive">
                          <AlertTriangleIcon className="size-4 shrink-0" />
                          <span className="truncate">{ev.node_name}</span>
                        </span>
                        <span className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
                          {formatRelativeTime(ev.created_at, referenceMs)}
                        </span>
                      </div>
                      <span className="truncate text-xs text-muted-foreground">
                        {ev.message}
                      </span>
                    </div>
                  </React.Fragment>
                ))}
              </CardContent>
            </Card>
          )}
        </div>
      </div>

      <DeploymentSheet
        deploymentId={inspectDeploymentId}
        onOpenChange={(open) => {
          if (!open) setInspectDeploymentId(null)
        }}
      />
    </div>
  )
}
