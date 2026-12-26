"use client"

import * as React from "react"
import Link from "next/link"
import {
  AlertTriangleIcon,
  BoxIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  CopyIcon,
  ExternalLinkIcon,
  FolderGit2Icon,
  HardDriveIcon,
  LayersIcon,
  LockIcon,
  PlayIcon,
  RefreshCwIcon,
  RotateCcwIcon,
  ScrollTextIcon,
  ShieldIcon,
  SquareIcon,
  Trash2Icon,
} from "lucide-react"

import { TableCardSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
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
import { Checkbox } from "@/components/ui/checkbox"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Label } from "@/components/ui/label"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"
import {
  fetchNodeContainers,
  runNodeContainerAction,
  type ContainerConflictSummary,
  type HostContainerControlAction,
  type HostContainerControlTarget,
  type NodeContainerItem,
} from "@/lib/control-plane"
import { cn } from "@/lib/utils"

type FilterTab = "all" | "unmanaged" | "managed" | "core"

interface RemoveDialogState {
  target: HostContainerControlTarget
  label: string
  containers: NodeContainerItem[]
  bindMounts: string[]
  candidateVolumes: string[]
  sharedVolumes: string[]
}

function formatPorts(c: NodeContainerItem): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const p of c.ports) {
    if (p.host_port == null) continue
    const ip = p.host_ip && p.host_ip !== "0.0.0.0" ? `${p.host_ip}:` : ""
    const label = `${ip}${p.host_port}→${p.container_port}/${p.protocol}`
    if (!seen.has(label)) {
      seen.add(label)
      out.push(label)
    }
  }
  return out
}

function containerStatusKind(c: NodeContainerItem): string {
  if (c.health === "healthy") return "healthy"
  if (c.health === "unhealthy") return "failed"
  if (c.state === "running") return "running"
  if (c.state === "restarting") return "building"
  return "offline"
}

export function NodeContainersPanel({
  nodeId,
  nodeOnline,
  canManage,
  appsProjectMap,
}: {
  nodeId: string
  nodeOnline: boolean
  canManage: boolean
  appsProjectMap?: Record<string, string>
}) {
  const [containers, setContainers] = React.useState<NodeContainerItem[]>([])
  const [conflicts, setConflicts] = React.useState<ContainerConflictSummary[]>(
    []
  )
  const [loadState, setLoadState] = React.useState<
    "loading" | "ready" | "error"
  >("loading")
  const [loadError, setLoadError] = React.useState<string | null>(null)
  const [refreshing, setRefreshing] = React.useState(false)
  const [filter, setFilter] = React.useState<FilterTab>("all")
  const [busyKey, setBusyKey] = React.useState<string | null>(null)
  const [coreExpanded, setCoreExpanded] = React.useState(false)

  const [logsOpen, setLogsOpen] = React.useState(false)
  const [logsContainer, setLogsContainer] = React.useState<string | null>(null)
  const [logsLoading, setLogsLoading] = React.useState(false)
  const [logsOutput, setLogsOutput] = React.useState("")
  const [logsError, setLogsError] = React.useState<string | null>(null)

  const [removeDialog, setRemoveDialog] =
    React.useState<RemoveDialogState | null>(null)
  const [removeVolumes, setRemoveVolumes] = React.useState(false)
  const [removing, setRemoving] = React.useState(false)

  const loadContainers = React.useCallback(async () => {
    if (!nodeOnline) {
      setLoadState("ready")
      return
    }
    setLoadState((prev) => (prev === "ready" ? "ready" : "loading"))
    setRefreshing(true)
    setLoadError(null)
    try {
      const data = await fetchNodeContainers(nodeId)
      setContainers(data.containers)
      setConflicts(data.conflicts)
      setLoadState("ready")
    } catch (err) {
      setLoadError(
        err instanceof Error ? err.message : "Failed to load containers"
      )
      setLoadState("error")
    } finally {
      setRefreshing(false)
    }
  }, [nodeId, nodeOnline])

  React.useEffect(() => {
    if (!nodeOnline) return
    let active = true
    void fetchNodeContainers(nodeId)
      .then((data) => {
        if (!active) return
        setContainers(data.containers)
        setConflicts(data.conflicts)
        setLoadError(null)
        setLoadState("ready")
      })
      .catch((err: unknown) => {
        if (!active) return
        setLoadError(
          err instanceof Error ? err.message : "Failed to load containers"
        )
        setLoadState("error")
      })
    return () => {
      active = false
    }
  }, [nodeId, nodeOnline])

  async function openLogs(containerName: string) {
    setLogsContainer(containerName)
    setLogsOpen(true)
    setLogsLoading(true)
    setLogsError(null)
    setLogsOutput("")
    try {
      const resp = await runNodeContainerAction(nodeId, {
        target: { kind: "container", container_name: containerName },
        action: "logs",
      })
      if (!resp.success) {
        setLogsError(resp.error ?? "Failed to read logs")
      } else {
        setLogsOutput(resp.output || "No log output.")
      }
    } catch (err) {
      setLogsError(err instanceof Error ? err.message : "Failed to read logs")
    } finally {
      setLogsLoading(false)
    }
  }

  async function handleQuickAction(
    target: HostContainerControlTarget,
    action: Exclude<HostContainerControlAction, "logs" | "remove">,
    label: string
  ) {
    const key =
      target.kind === "container"
        ? `c:${target.container_name}:${action}`
        : `p:${target.project_name}:${action}`
    setBusyKey(key)
    try {
      const resp = await runNodeContainerAction(nodeId, { target, action })
      if (!resp.success) {
        toast.add({
          type: "error",
          title: `Failed to ${action} ${label}`,
          description: resp.error,
        })
      } else {
        toast.add({
          type: "success",
          title: `${action[0].toUpperCase()}${action.slice(1)} completed`,
          description: resp.output || label,
        })
      }
      await loadContainers()
    } catch (err) {
      toast.add({
        type: "error",
        title: `Failed to ${action} ${label}`,
        description: err instanceof Error ? err.message : undefined,
      })
    } finally {
      setBusyKey(null)
    }
  }

  function promptRemove(
    target: HostContainerControlTarget,
    label: string,
    targetContainers: NodeContainerItem[]
  ) {
    const targetNames = new Set(targetContainers.map((c) => c.name))
    const bindSet = new Set<string>()
    const candidateVols = new Set<string>()
    const otherVols = new Set<string>()

    for (const c of containers) {
      const isTarget = targetNames.has(c.name)
      for (const m of c.mounts) {
        if (isTarget && m.mount_type === "bind" && m.source) {
          bindSet.add(m.source)
        }
        if (m.mount_type === "volume" && m.name) {
          if (isTarget) candidateVols.add(m.name)
          else otherVols.add(m.name)
        }
      }
    }

    const exclusiveVols = Array.from(candidateVols)
      .filter((v) => !otherVols.has(v))
      .sort()
    const sharedVols = Array.from(candidateVols)
      .filter((v) => otherVols.has(v))
      .sort()

    setRemoveVolumes(false)
    setRemoveDialog({
      target,
      label,
      containers: targetContainers,
      bindMounts: Array.from(bindSet).sort(),
      candidateVolumes: exclusiveVols,
      sharedVolumes: sharedVols,
    })
  }

  async function confirmRemove() {
    if (!removeDialog) return
    setRemoving(true)
    try {
      const resp = await runNodeContainerAction(nodeId, {
        target: removeDialog.target,
        action: "remove",
        remove_volumes: removeVolumes,
      })
      if (!resp.success) {
        toast.add({
          type: "error",
          title: `Failed to remove ${removeDialog.label}`,
          description: resp.error,
        })
      } else {
        const parts = [`Removed ${resp.removed_containers.length} container(s)`]
        if (resp.removed_volumes.length > 0) {
          parts.push(`deleted ${resp.removed_volumes.length} volume(s)`)
        }
        if (resp.skipped_volumes.length > 0) {
          parts.push(
            `skipped ${resp.skipped_volumes.length} shared/busy volume(s)`
          )
        }
        toast.add({
          type: "success",
          title: "Removal completed",
          description: parts.join(" · "),
        })
        setRemoveDialog(null)
      }
      await loadContainers()
    } catch (err) {
      toast.add({
        type: "error",
        title: `Failed to remove ${removeDialog.label}`,
        description: err instanceof Error ? err.message : undefined,
      })
    } finally {
      setRemoving(false)
    }
  }

  const unmanaged = containers.filter(
    (c) => c.category === "orphaned" || c.category === "external"
  )
  const managed = containers.filter((c) => c.category === "managed")
  const otherWorkspace = containers.filter(
    (c) => c.category === "other_workspace"
  )
  const core = containers.filter((c) => c.category === "upberth_core")

  const unmanagedStacks = React.useMemo(() => {
    const groups = new Map<string, NodeContainerItem[]>()
    const standalone: NodeContainerItem[] = []
    for (const c of unmanaged) {
      if (c.compose_project) {
        const arr = groups.get(c.compose_project) ?? []
        arr.push(c)
        groups.set(c.compose_project, arr)
      } else {
        standalone.push(c)
      }
    }
    return {
      stacks: Array.from(groups.entries()).sort(([a], [b]) =>
        a.localeCompare(b)
      ),
      standalone,
    }
  }, [unmanaged])

  const managedGroups = React.useMemo(() => {
    const groups = new Map<
      string,
      {
        ownerType?: string
        ownerId?: string
        ownerName: string
        items: NodeContainerItem[]
      }
    >()
    for (const c of managed) {
      const key = `${c.owner_type ?? "unknown"}:${c.owner_id ?? c.name}`
      const existing = groups.get(key)
      if (existing) {
        existing.items.push(c)
      } else {
        groups.set(key, {
          ownerType: c.owner_type,
          ownerId: c.owner_id,
          ownerName: c.owner_name ?? c.name,
          items: [c],
        })
      }
    }
    return Array.from(groups.values()).sort((a, b) =>
      a.ownerName.localeCompare(b.ownerName)
    )
  }, [managed])

  function renderContainerRow(c: NodeContainerItem, allowMutations: boolean) {
    const ports = formatPorts(c)
    const isRunning = c.state === "running"
    const isBusy = busyKey?.startsWith(`c:${c.name}:`) ?? false
    const conflictSet = new Set(c.conflicts.map((x) => x.value))

    return (
      <div
        key={c.id}
        className="flex flex-col gap-2 border-t px-4 py-3 first:border-t-0 lg:flex-row lg:items-start lg:justify-between"
      >
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate font-mono text-sm font-medium">
              {c.name}
            </span>
            <StatusIndicator
              status={containerStatusKind(c)}
              label={c.status}
            />
            {c.category === "orphaned" && (
              <Badge variant="outline" className="border-amber-500/40 text-amber-600 dark:text-amber-400">
                Orphaned
              </Badge>
            )}
            {c.category === "external" && (
              <Badge variant="secondary">External</Badge>
            )}
            {c.category === "upberth_core" && (
              <Badge variant="outline">
                <ShieldIcon className="mr-1 size-3" />
                Protected
              </Badge>
            )}
          </div>

          {c.image && (
            <span className="truncate font-mono text-xs text-muted-foreground">
              {c.image}
            </span>
          )}

          {(ports.length > 0 || c.mounts.length > 0) && (
            <div className="flex flex-wrap gap-1.5 pt-0.5">
              {ports.map((p) => {
                const rawPort = p.split("→")[0].split(":").pop()
                const isConflict = Array.from(conflictSet).some(
                  (v) => rawPort && v.startsWith(`${rawPort}/`)
                )
                return (
                  <Badge
                    key={p}
                    variant={isConflict ? "destructive" : "secondary"}
                    className="font-mono text-[11px] font-normal"
                  >
                    {isConflict && (
                      <AlertTriangleIcon className="mr-1 size-3" />
                    )}
                    {p}
                  </Badge>
                )
              })}
              {c.mounts.map((m, i) => {
                const isBind = m.mount_type === "bind"
                const normalized =
                  m.source.length > 1
                    ? m.source.replace(/\/+$/, "")
                    : m.source
                const isConflict = isBind && conflictSet.has(normalized)
                const label =
                  isBind && m.source
                    ? `${m.source} → ${m.destination}`
                    : m.name
                      ? `vol:${m.name} → ${m.destination}`
                      : `${m.mount_type} → ${m.destination}`
                return (
                  <Badge
                    key={`${m.destination}-${i}`}
                    variant={isConflict ? "destructive" : "outline"}
                    className="max-w-full truncate font-mono text-[11px] font-normal"
                    title={label}
                  >
                    {isConflict ? (
                      <AlertTriangleIcon className="mr-1 size-3 shrink-0" />
                    ) : (
                      <HardDriveIcon className="mr-1 size-3 shrink-0" />
                    )}
                    <span className="truncate">{label}</span>
                  </Badge>
                )
              })}
            </div>
          )}
        </div>

        <div className="flex shrink-0 flex-wrap items-center gap-1.5">
          {c.category !== "other_workspace" && (
            <Button
              size="xs"
              variant="outline"
              onClick={() => void openLogs(c.name)}
            >
              <ScrollTextIcon data-icon="inline-start" />
              Logs
            </Button>
          )}
          {allowMutations && canManage && (
            <>
              {isRunning ? (
                <>
                  <Button
                    size="xs"
                    variant="outline"
                    disabled={isBusy}
                    onClick={() =>
                      void handleQuickAction(
                        { kind: "container", container_name: c.name },
                        "restart",
                        c.name
                      )
                    }
                  >
                    {busyKey === `c:${c.name}:restart` ? (
                      <Spinner data-icon="inline-start" />
                    ) : (
                      <RotateCcwIcon data-icon="inline-start" />
                    )}
                    Restart
                  </Button>
                  <Button
                    size="xs"
                    variant="outline"
                    disabled={isBusy}
                    onClick={() =>
                      void handleQuickAction(
                        { kind: "container", container_name: c.name },
                        "stop",
                        c.name
                      )
                    }
                  >
                    {busyKey === `c:${c.name}:stop` ? (
                      <Spinner data-icon="inline-start" />
                    ) : (
                      <SquareIcon data-icon="inline-start" />
                    )}
                    Stop
                  </Button>
                </>
              ) : (
                <Button
                  size="xs"
                  variant="outline"
                  disabled={isBusy}
                  onClick={() =>
                    void handleQuickAction(
                      { kind: "container", container_name: c.name },
                      "start",
                      c.name
                    )
                  }
                >
                  {busyKey === `c:${c.name}:start` ? (
                    <Spinner data-icon="inline-start" />
                  ) : (
                    <PlayIcon data-icon="inline-start" />
                  )}
                  Start
                </Button>
              )}
              <Button
                size="xs"
                variant="destructive"
                disabled={isBusy}
                onClick={() =>
                  promptRemove(
                    { kind: "container", container_name: c.name },
                    c.name,
                    [c]
                  )
                }
              >
                <Trash2Icon data-icon="inline-start" />
                Remove
              </Button>
            </>
          )}
        </div>
      </div>
    )
  }

  if (!nodeOnline) {
    return (
      <Empty className="border">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <BoxIcon />
          </EmptyMedia>
          <EmptyTitle>Node is offline — cannot inspect Docker containers</EmptyTitle>
        </EmptyHeader>
      </Empty>
    )
  }

  if (loadState === "loading") {
    return (
      <TableCardSkeleton
        headers={["Container", "Status", "Ports / Mounts", "Actions"]}
        columns={["text", "badge", "mono", "action"]}
        rows={4}
        label="Loading host containers"
      />
    )
  }

  const showUnmanaged = filter === "all" || filter === "unmanaged"
  const showManaged = filter === "all" || filter === "managed"
  const showCore = filter === "all" || filter === "core"

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          {(
            [
              ["all", `All (${containers.length})`],
              ["unmanaged", `Unmanaged (${unmanaged.length})`],
              ["managed", `Managed (${managed.length})`],
              ["core", `Core (${core.length})`],
            ] as const
          ).map(([value, label]) => (
            <Button
              key={value}
              size="xs"
              variant={filter === value ? "default" : "outline"}
              onClick={() => setFilter(value)}
            >
              {label}
            </Button>
          ))}
        </div>

        <Button
          size="sm"
          variant="outline"
          disabled={refreshing}
          onClick={() => void loadContainers()}
        >
          {refreshing ? (
            <Spinner data-icon="inline-start" />
          ) : (
            <RefreshCwIcon data-icon="inline-start" />
          )}
          Refresh
        </Button>
      </div>

      {loadError && (
        <Alert variant="destructive">
          <AlertTriangleIcon />
          <AlertTitle>Failed to load host containers</AlertTitle>
          <AlertDescription>{loadError}</AlertDescription>
        </Alert>
      )}

      {conflicts.length > 0 && (
        <Alert className="border-amber-500/40 bg-amber-500/5">
          <AlertTriangleIcon className="text-amber-600 dark:text-amber-400" />
          <AlertTitle>Host mount or port conflict detected</AlertTitle>
          <AlertDescription>
            <ul className="mt-1 space-y-1 text-xs">
              {conflicts.map((conf) => (
                <li key={`${conf.kind}:${conf.value}`}>
                  <span className="font-mono font-medium">{conf.value}</span>{" "}
                  ({conf.kind === "bind_mount" ? "bind mount" : "host port"})
                  shared by{" "}
                  <span className="font-mono">
                    {conf.containers.join(", ")}
                  </span>
                </li>
              ))}
            </ul>
          </AlertDescription>
        </Alert>
      )}

      {showUnmanaged && (
        <div className="flex flex-col gap-3">
          <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            Unmanaged / Orphaned ({unmanaged.length})
          </h3>
          {unmanaged.length === 0 ? (
            <Card size="sm">
              <CardContent className="py-4 text-sm text-muted-foreground">
                No unmanaged or orphaned containers found on this node.
              </CardContent>
            </Card>
          ) : (
            <>
              {unmanagedStacks.stacks.map(([project, stackItems]) => {
                const allOrphaned = stackItems.every(
                  (c) => c.category === "orphaned"
                )
                const stackBusy = busyKey?.startsWith(`p:${project}:`) ?? false
                return (
                  <Card key={project} size="sm">
                    <CardHeader className="flex-row flex-wrap items-center justify-between gap-2 pb-2">
                      <div className="flex flex-wrap items-center gap-2">
                        <LayersIcon className="size-4 text-muted-foreground" />
                        <CardTitle className="font-mono text-sm">
                          {project}
                        </CardTitle>
                        <Badge variant="secondary">
                          {stackItems.length} container
                          {stackItems.length === 1 ? "" : "s"}
                        </Badge>
                        {allOrphaned && (
                          <Badge
                            variant="outline"
                            className="border-amber-500/40 text-amber-600 dark:text-amber-400"
                          >
                            Orphaned Stack
                          </Badge>
                        )}
                      </div>
                      {canManage && (
                        <CardAction className="flex items-center gap-1.5">
                          <Button
                            size="xs"
                            variant="outline"
                            disabled={stackBusy}
                            onClick={() =>
                              void handleQuickAction(
                                {
                                  kind: "compose_project",
                                  project_name: project,
                                },
                                "stop",
                                project
                              )
                            }
                          >
                            {busyKey === `p:${project}:stop` ? (
                              <Spinner data-icon="inline-start" />
                            ) : (
                              <SquareIcon data-icon="inline-start" />
                            )}
                            Stop all
                          </Button>
                          <Button
                            size="xs"
                            variant="destructive"
                            disabled={stackBusy}
                            onClick={() =>
                              promptRemove(
                                {
                                  kind: "compose_project",
                                  project_name: project,
                                },
                                `Compose stack ${project}`,
                                stackItems
                              )
                            }
                          >
                            <Trash2Icon data-icon="inline-start" />
                            Remove stack
                          </Button>
                        </CardAction>
                      )}
                    </CardHeader>
                    <CardContent className="p-0">
                      {stackItems.map((c) => renderContainerRow(c, true))}
                    </CardContent>
                  </Card>
                )
              })}

              {unmanagedStacks.standalone.length > 0 && (
                <Card size="sm">
                  <CardHeader className="pb-2">
                    <CardTitle className="text-sm">
                      Standalone containers
                    </CardTitle>
                    <CardDescription>
                      Containers not belonging to a Compose project
                    </CardDescription>
                  </CardHeader>
                  <CardContent className="p-0">
                    {unmanagedStacks.standalone.map((c) =>
                      renderContainerRow(c, true)
                    )}
                  </CardContent>
                </Card>
              )}
            </>
          )}
        </div>
      )}

      {showManaged && (
        <div className="flex flex-col gap-3">
          <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            Managed ({managed.length})
          </h3>
          {managedGroups.length === 0 ? (
            <Card size="sm">
              <CardContent className="py-4 text-sm text-muted-foreground">
                No active Upberth-managed containers on this node.
              </CardContent>
            </Card>
          ) : (
            managedGroups.map((group) => {
              const href =
                group.ownerType === "application" && group.ownerId
                  ? appsProjectMap?.[group.ownerId]
                    ? `/applications/${appsProjectMap[group.ownerId]}/${group.ownerId}`
                    : "/deployments"
                  : group.ownerType === "service" && group.ownerId
                    ? `/services/${group.ownerId}`
                    : null
              return (
                <Card
                  key={`${group.ownerType}-${group.ownerId ?? group.ownerName}`}
                  size="sm"
                >
                  <CardHeader className="flex-row flex-wrap items-center justify-between gap-2 pb-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <FolderGit2Icon className="size-4 text-muted-foreground" />
                      <CardTitle className="text-sm">
                        {group.ownerName}
                      </CardTitle>
                      <Badge variant="secondary">
                        {group.ownerType === "service" ? "Service" : "App"}
                      </Badge>
                    </div>
                    {href && (
                      <Link
                        href={href}
                        className="inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline"
                      >
                        Open {group.ownerType === "service" ? "service" : "app"}
                        <ExternalLinkIcon className="size-3" />
                      </Link>
                    )}
                  </CardHeader>
                  <CardContent className="p-0">
                    {group.items.map((c) => renderContainerRow(c, false))}
                  </CardContent>
                </Card>
              )
            })
          )}
        </div>
      )}

      {filter === "all" && otherWorkspace.length > 0 && (
        <div className="flex flex-col gap-3">
          <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            Other Workspace ({otherWorkspace.length})
          </h3>
          <Card size="sm">
            <CardContent className="p-0">
              {otherWorkspace.map((c) => (
                <div
                  key={c.id}
                  className="flex items-center justify-between border-t px-4 py-3 first:border-t-0"
                >
                  <div className="flex items-center gap-2">
                    <LockIcon className="size-3.5 text-muted-foreground" />
                    <span className="font-mono text-sm">{c.name}</span>
                    <StatusIndicator
                      status={containerStatusKind(c)}
                      label={c.status}
                    />
                  </div>
                  <Badge variant="outline">Protected (Other Workspace)</Badge>
                </div>
              ))}
            </CardContent>
          </Card>
        </div>
      )}

      {showCore && core.length > 0 && (
        <div className="flex flex-col gap-3">
          <button
            type="button"
            onClick={() => setCoreExpanded((v) => !v)}
            className={cn(
              "flex w-fit items-center gap-1.5 text-xs font-semibold tracking-wider text-muted-foreground uppercase hover:text-foreground"
            )}
          >
            {coreExpanded || filter === "core" ? (
              <ChevronDownIcon className="size-3.5" />
            ) : (
              <ChevronRightIcon className="size-3.5" />
            )}
            Upberth Core ({core.length} · protected)
          </button>
          {(coreExpanded || filter === "core") && (
            <Card size="sm">
              <CardContent className="p-0">
                {core.map((c) => renderContainerRow(c, false))}
              </CardContent>
            </Card>
          )}
        </div>
      )}

      <Dialog open={logsOpen} onOpenChange={setLogsOpen}>
        <DialogContent className="sm:max-w-3xl">
          <DialogHeader>
            <DialogTitle className="font-mono text-sm">
              Logs · {logsContainer}
            </DialogTitle>
            <DialogDescription>
              Last 200 lines ordered chronologically (UTC).
            </DialogDescription>
          </DialogHeader>
          <ScrollArea className="max-h-[60vh] rounded-md border bg-muted/40 p-3">
            {logsLoading ? (
              <div className="flex items-center gap-2 text-sm text-muted-foreground">
                <Spinner />
                Loading logs…
              </div>
            ) : logsError ? (
              <p className="text-sm text-destructive">{logsError}</p>
            ) : (
              <pre className="font-mono text-xs leading-relaxed whitespace-pre-wrap break-all">
                {logsOutput}
              </pre>
            )}
          </ScrollArea>
          <DialogFooter>
            <Button
              variant="outline"
              size="sm"
              disabled={!logsContainer || logsLoading}
              onClick={() => logsContainer && void openLogs(logsContainer)}
            >
              <RefreshCwIcon data-icon="inline-start" />
              Refresh
            </Button>
            <Button
              variant="outline"
              size="sm"
              disabled={!logsOutput}
              onClick={() => {
                void navigator.clipboard.writeText(logsOutput)
                toast.add({ type: "success", title: "Logs copied" })
              }}
            >
              <CopyIcon data-icon="inline-start" />
              Copy
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <AlertDialog
        open={Boolean(removeDialog)}
        onOpenChange={(open) => {
          if (!open && !removing) setRemoveDialog(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove {removeDialog?.label}?</AlertDialogTitle>
            <AlertDialogDescription>
              The following container(s) will be forcefully stopped and removed:
            </AlertDialogDescription>
          </AlertDialogHeader>

          {removeDialog && (
            <div className="flex flex-col gap-3 text-sm">
              <ul className="max-h-36 space-y-1 overflow-y-auto rounded-md border bg-muted/40 p-2.5 font-mono text-xs">
                {removeDialog.containers.map((c) => (
                  <li key={c.id}>{c.name}</li>
                ))}
              </ul>

              {removeDialog.bindMounts.length > 0 && (
                <div className="rounded-md border border-emerald-500/30 bg-emerald-500/5 p-2.5 text-xs">
                  <p className="font-medium text-emerald-700 dark:text-emerald-400">
                    Host bind mounts (will NOT be deleted):
                  </p>
                  <ul className="mt-1 space-y-0.5 font-mono text-muted-foreground">
                    {removeDialog.bindMounts.map((path) => (
                      <li key={path}>{path}</li>
                    ))}
                  </ul>
                </div>
              )}

              {removeDialog.candidateVolumes.length > 0 && (
                <div className="flex flex-col gap-2 rounded-md border p-2.5 text-xs">
                  <div className="flex items-start gap-2">
                    <Checkbox
                      id="remove-named-volumes"
                      checked={removeVolumes}
                      onCheckedChange={(checked) =>
                        setRemoveVolumes(Boolean(checked))
                      }
                    />
                    <Label
                      htmlFor="remove-named-volumes"
                      className="cursor-pointer leading-snug font-medium"
                    >
                      Also delete unused named Docker volumes (
                      {removeDialog.candidateVolumes.length})
                    </Label>
                  </div>
                  <ul className="space-y-0.5 pl-6 font-mono text-muted-foreground">
                    {removeDialog.candidateVolumes.map((v) => (
                      <li key={v}>{v}</li>
                    ))}
                  </ul>
                </div>
              )}

              {removeDialog.sharedVolumes.length > 0 && (
                <p className="text-xs text-muted-foreground">
                  Shared volume(s) still used by other containers will be
                  skipped:{" "}
                  <span className="font-mono">
                    {removeDialog.sharedVolumes.join(", ")}
                  </span>
                </p>
              )}
            </div>
          )}

          <AlertDialogFooter>
            <Button
              variant="outline"
              disabled={removing}
              onClick={() => setRemoveDialog(null)}
            >
              Cancel
            </Button>
            <Button
              variant="destructive"
              disabled={removing}
              onClick={() => void confirmRemove()}
            >
              {removing && <Spinner data-icon="inline-start" />}
              {removing ? "Removing…" : "Remove"}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
