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
  MoreHorizontalIcon,
  PlayIcon,
  RefreshCwIcon,
  RotateCcwIcon,
  ScrollTextIcon,
  SearchIcon,
  SquareIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react"

import { TableCardSkeleton } from "@/components/loading-states"
import { PortConflictAlert } from "@/components/port-conflict-alert"
import { StatusIndicator } from "@/components/status-indicator"
import type { NodePortConflict } from "@/lib/ports"
import { useLiveInvalidation } from "@/components/live-events"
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
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/components/ui/input-group"
import { Label } from "@/components/ui/label"
import { ScrollArea } from "@/components/ui/scroll-area"
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet"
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

function formatCompactPorts(c: NodeContainerItem): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const p of c.ports) {
    if (p.host_port == null) continue
    const isWildcard =
      !p.host_ip ||
      p.host_ip === "0.0.0.0" ||
      p.host_ip === "::" ||
      p.host_ip === "[::]"
    const hostPrefix = isWildcard ? ":" : `${p.host_ip}:`
    const protoSuffix = p.protocol === "tcp" ? "" : `/${p.protocol}`
    const label = `${hostPrefix}${p.host_port}${protoSuffix}`
    if (!seen.has(label)) {
      seen.add(label)
      out.push(label)
    }
  }
  return out
}

function formatDetailedPorts(c: NodeContainerItem): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const p of c.ports) {
    if (p.host_port == null) continue
    const ip =
      p.host_ip === "::"
        ? "[::]:"
        : p.host_ip && p.host_ip !== "0.0.0.0"
          ? `${p.host_ip}:`
          : ""
    const label = `${ip}${p.host_port} → ${p.container_port}/${p.protocol}`
    if (!seen.has(label)) {
      seen.add(label)
      out.push(label)
    }
  }
  return out
}

function formatMountSummary(c: NodeContainerItem): string {
  let volumes = 0
  let binds = 0
  let others = 0
  for (const m of c.mounts) {
    if (m.mount_type === "volume") volumes++
    else if (m.mount_type === "bind") binds++
    else others++
  }
  const parts: string[] = []
  if (volumes > 0) parts.push(`${volumes} vol${volumes === 1 ? "" : "s"}`)
  if (binds > 0) parts.push(`${binds} bind${binds === 1 ? "" : "s"}`)
  if (others > 0) parts.push(`${others} mount${others === 1 ? "" : "s"}`)
  return parts.join(", ")
}

function containerStatusKind(c: NodeContainerItem): string {
  if (c.health === "healthy") return "healthy"
  if (c.health === "unhealthy") return "failed"
  if (c.state === "running") return "running"
  if (c.state === "restarting") return "building"
  return "offline"
}

function matchesQuery(c: NodeContainerItem, query: string): boolean {
  if (!query) return true
  const needle = query.toLowerCase()
  const fields = [
    c.name,
    c.image,
    c.compose_project ?? "",
    c.compose_service ?? "",
    c.owner_name ?? "",
    c.category,
    ...c.ports.map((p) => `${p.host_port ?? ""}:${p.container_port}`),
  ]
  return fields.some((value) => value.toLowerCase().includes(needle))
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
  const [search, setSearch] = React.useState("")
  const [busyKey, setBusyKey] = React.useState<string | null>(null)
  const [coreExpanded, setCoreExpanded] = React.useState(false)
  const [selectedId, setSelectedId] = React.useState<string | null>(null)

  const [logsOpen, setLogsOpen] = React.useState(false)
  const [logsContainer, setLogsContainer] = React.useState<string | null>(null)
  const [logsLoading, setLogsLoading] = React.useState(false)
  const [logsOutput, setLogsOutput] = React.useState("")
  const [logsError, setLogsError] = React.useState<string | null>(null)

  const [removeDialog, setRemoveDialog] =
    React.useState<RemoveDialogState | null>(null)
  const [removeVolumes, setRemoveVolumes] = React.useState(false)
  const [removing, setRemoving] = React.useState(false)

  const [startConflictDialog, setStartConflictDialog] = React.useState<{
    target: HostContainerControlTarget
    label: string
    conflicts: NodePortConflict[]
    canOverride: boolean
    scanWarning?: string | null
  } | null>(null)
  const [overrideChecked, setOverrideChecked] = React.useState(false)
  const [overrideReason, setOverrideReason] = React.useState("")
  const [retryingStart, setRetryingStart] = React.useState(false)

  const selectedContainer = React.useMemo(
    () => containers.find((c) => c.id === selectedId) ?? null,
    [containers, selectedId]
  )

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

  useLiveInvalidation(
    ["containers", "nodes"],
    () => {
      if (!nodeOnline || document.hidden) return
      void fetchNodeContainers(nodeId)
        .then((data) => {
          setContainers(data.containers)
          setConflicts(data.conflicts)
          setLoadError(null)
          setLoadState("ready")
        })
        .catch(() => {
          // Keep current list on transient background refresh error
        })
    },
    { enabled: nodeOnline, fallbackIntervalMs: 20_000 }
  )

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
      const typedErr = err as Error & {
        status?: number
        payload?: {
          code?: string
          can_override?: boolean
          scan_warning?: string | null
          conflicts?: NodePortConflict[]
        }
      }
      if (
        action === "start" &&
        typedErr.status === 409 &&
        typedErr.payload?.conflicts?.length
      ) {
        setOverrideChecked(false)
        setOverrideReason("")
        setStartConflictDialog({
          target,
          label,
          conflicts: typedErr.payload.conflicts,
          canOverride: Boolean(typedErr.payload.can_override),
          scanWarning: typedErr.payload.scan_warning,
        })
        return
      }
      toast.add({
        type: "error",
        title: `Failed to ${action} ${label}`,
        description: typedErr instanceof Error ? typedErr.message : undefined,
      })
    } finally {
      setBusyKey(null)
    }
  }

  async function confirmForceStart() {
    if (!startConflictDialog) return
    setRetryingStart(true)
    try {
      const resp = await runNodeContainerAction(nodeId, {
        target: startConflictDialog.target,
        action: "start",
        force_override: true,
        override_reason: overrideReason.trim(),
      })
      if (!resp.success) {
        toast.add({
          type: "error",
          title: `Failed to start ${startConflictDialog.label}`,
          description: resp.error,
        })
      } else {
        toast.add({
          type: "success",
          title: `Started ${startConflictDialog.label}`,
        })
      }
      setStartConflictDialog(null)
      await loadContainers()
    } catch (err) {
      toast.add({
        type: "error",
        title: `Failed to start ${startConflictDialog.label}`,
        description: err instanceof Error ? err.message : undefined,
      })
    } finally {
      setRetryingStart(false)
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
        if (
          selectedId &&
          removeDialog.containers.some((c) => c.id === selectedId)
        ) {
          setSelectedId(null)
        }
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

  const trimmedQuery = search.trim()
  const filteredContainers = React.useMemo(
    () => containers.filter((c) => matchesQuery(c, trimmedQuery)),
    [containers, trimmedQuery]
  )

  const unmanaged = filteredContainers.filter(
    (c) => c.category === "orphaned" || c.category === "external"
  )
  const managed = filteredContainers.filter((c) => c.category === "managed")
  const otherWorkspace = filteredContainers.filter(
    (c) => c.category === "other_workspace"
  )
  const core = filteredContainers.filter((c) => c.category === "upberth_core")

  // Only show a stack group header when a Compose project has >= 2 containers.
  const unmanagedLayout = React.useMemo(() => {
    const groups = new Map<string, NodeContainerItem[]>()
    const singles: NodeContainerItem[] = []
    for (const c of unmanaged) {
      if (c.compose_project) {
        const arr = groups.get(c.compose_project) ?? []
        arr.push(c)
        groups.set(c.compose_project, arr)
      } else {
        singles.push(c)
      }
    }
    const multiStacks: Array<[string, NodeContainerItem[]]> = []
    for (const [project, items] of groups.entries()) {
      if (items.length >= 2) {
        multiStacks.push([project, items])
      } else {
        singles.push(...items)
      }
    }
    multiStacks.sort(([a], [b]) => a.localeCompare(b))
    singles.sort((a, b) => a.name.localeCompare(b.name))
    return { multiStacks, singles }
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

  function getOwnerHref(c: NodeContainerItem): string | null {
    if (c.owner_type === "application" && c.owner_id) {
      return appsProjectMap?.[c.owner_id]
        ? `/applications/${appsProjectMap[c.owner_id]}/${c.owner_id}`
        : "/deployments"
    }
    if (c.owner_type === "service" && c.owner_id) {
      return `/services/${c.owner_id}`
    }
    return null
  }

  function renderCategoryBadge(c: NodeContainerItem) {
    if (c.category === "orphaned") {
      return (
        <Badge
          variant="outline"
          className="border-amber-500/40 px-1.5 py-0 text-[10px] font-medium text-amber-600 dark:text-amber-400"
        >
          Orphaned
        </Badge>
      )
    }
    if (c.category === "external") {
      return (
        <Badge
          variant="secondary"
          className="px-1.5 py-0 text-[10px] font-medium"
        >
          External
        </Badge>
      )
    }
    if (c.category === "upberth_core") {
      return (
        <Badge
          variant="outline"
          className="px-1.5 py-0 text-[10px] font-medium text-muted-foreground"
        >
          Core
        </Badge>
      )
    }
    if (c.category === "other_workspace") {
      return (
        <Badge
          variant="outline"
          className="gap-1 px-1.5 py-0 text-[10px] font-medium text-muted-foreground"
        >
          <LockIcon className="size-2.5" />
          Other WS
        </Badge>
      )
    }
    return null
  }

  function renderTableRow(c: NodeContainerItem, allowMutations: boolean) {
    const ports = formatCompactPorts(c)
    const mountSummary = formatMountSummary(c)
    const isRunning = c.state === "running"
    const isBusy = busyKey?.startsWith(`c:${c.name}:`) ?? false
    const hasConflict = c.conflicts.length > 0

    return (
      <TableRow key={c.id} className="group">
        <TableCell className="min-w-0 max-w-[260px]">
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setSelectedId(c.id)}
              className="truncate text-left font-mono text-[13px] font-medium text-foreground underline-offset-4 outline-none hover:underline focus-visible:underline"
            >
              {c.name}
            </button>
            {renderCategoryBadge(c)}
            {hasConflict && (
              <span
                title={`Conflict: ${c.conflicts.map((x) => x.value).join(", ")}`}
                className="inline-flex shrink-0 items-center text-amber-500"
              >
                <AlertTriangleIcon className="size-3.5" />
              </span>
            )}
          </div>
          {c.compose_project && (
            <p className="truncate text-[11px] text-muted-foreground">
              {c.compose_project}
              {c.compose_service ? ` / ${c.compose_service}` : ""}
            </p>
          )}
        </TableCell>

        <TableCell className="whitespace-nowrap">
          <StatusIndicator status={containerStatusKind(c)} label={c.status} />
        </TableCell>

        <TableCell className="max-w-[200px] truncate font-mono text-xs text-muted-foreground">
          {c.image}
        </TableCell>

        <TableCell className="whitespace-nowrap">
          {ports.length > 0 ? (
            <button
              type="button"
              onClick={() => setSelectedId(c.id)}
              className="inline-flex items-center gap-1 rounded px-1 py-0.5 font-mono text-xs text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
            >
              <span>{ports[0]}</span>
              {ports.length > 1 && (
                <span className="text-[10px] opacity-70">
                  +{ports.length - 1}
                </span>
              )}
            </button>
          ) : (
            <span className="text-xs text-muted-foreground/60">—</span>
          )}
        </TableCell>

        <TableCell className="whitespace-nowrap">
          {mountSummary ? (
            <button
              type="button"
              onClick={() => setSelectedId(c.id)}
              className="inline-flex items-center gap-1 rounded px-1 py-0.5 text-xs text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
            >
              <HardDriveIcon className="size-3 shrink-0 opacity-70" />
              <span>{mountSummary}</span>
            </button>
          ) : (
            <span className="text-xs text-muted-foreground/60">—</span>
          )}
        </TableCell>

        <TableCell className="text-right whitespace-nowrap">
          <div className="inline-flex items-center justify-end gap-1">
            {c.category !== "other_workspace" && (
              <Button
                size="xs"
                variant="ghost"
                disabled={isBusy}
                onClick={() => void openLogs(c.name)}
                className="text-muted-foreground hover:text-foreground"
              >
                <ScrollTextIcon data-icon="inline-start" />
                Logs
              </Button>
            )}
            {allowMutations && canManage && (
              <DropdownMenu>
                <DropdownMenuTrigger
                  render={
                    <Button
                      size="icon-xs"
                      variant="ghost"
                      disabled={isBusy}
                      aria-label={`Actions for ${c.name}`}
                    />
                  }
                >
                  {isBusy ? (
                    <Spinner className="size-3.5" />
                  ) : (
                    <MoreHorizontalIcon className="size-3.5" />
                  )}
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <DropdownMenuGroup>
                    <DropdownMenuItem onClick={() => setSelectedId(c.id)}>
                      <BoxIcon />
                      Inspect details
                    </DropdownMenuItem>
                    {isRunning ? (
                      <>
                        <DropdownMenuItem
                          onClick={() =>
                            void handleQuickAction(
                              { kind: "container", container_name: c.name },
                              "restart",
                              c.name
                            )
                          }
                        >
                          <RotateCcwIcon />
                          Restart
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          onClick={() =>
                            void handleQuickAction(
                              { kind: "container", container_name: c.name },
                              "stop",
                              c.name
                            )
                          }
                        >
                          <SquareIcon />
                          Stop
                        </DropdownMenuItem>
                      </>
                    ) : (
                      <DropdownMenuItem
                        onClick={() =>
                          void handleQuickAction(
                            { kind: "container", container_name: c.name },
                            "start",
                            c.name
                          )
                        }
                      >
                        <PlayIcon />
                        Start
                      </DropdownMenuItem>
                    )}
                  </DropdownMenuGroup>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem
                    variant="destructive"
                    onClick={() =>
                      promptRemove(
                        { kind: "container", container_name: c.name },
                        c.name,
                        [c]
                      )
                    }
                  >
                    <Trash2Icon />
                    Remove
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            )}
          </div>
        </TableCell>
      </TableRow>
    )
  }

  function renderContainerTable(
    items: NodeContainerItem[],
    allowMutations: boolean
  ) {
    return (
      <div className="overflow-hidden rounded-lg border bg-card">
        <Table>
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead>Container</TableHead>
              <TableHead>Status</TableHead>
              <TableHead>Image</TableHead>
              <TableHead>Ports</TableHead>
              <TableHead>Mounts</TableHead>
              <TableHead className="text-right">Actions</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {items.map((c) => renderTableRow(c, allowMutations))}
          </TableBody>
        </Table>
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
          <EmptyTitle>
            Node is offline — cannot inspect Docker containers
          </EmptyTitle>
        </EmptyHeader>
      </Empty>
    )
  }

  if (loadState === "loading") {
    return (
      <TableCardSkeleton
        headers={["Container", "Status", "Image", "Ports", "Mounts", "Actions"]}
        columns={["text", "status", "mono", "mono", "short", "action"]}
        rows={4}
        label="Loading host containers"
      />
    )
  }

  const showUnmanaged = filter === "all" || filter === "unmanaged"
  const showManaged = filter === "all" || filter === "managed"
  const showCore = filter === "all" || filter === "core"

  const visibleCount =
    (showUnmanaged ? unmanaged.length : 0) +
    (showManaged ? managed.length : 0) +
    (filter === "all" ? otherWorkspace.length : 0) +
    (showCore ? core.length : 0)

  const filterTabs: Array<[FilterTab, string, number]> = [
    ["all", "All", filteredContainers.length],
    ["unmanaged", "Unmanaged", unmanaged.length],
    ["managed", "Managed", managed.length],
    ["core", "Core", core.length],
  ]

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <div
          role="group"
          aria-label="Container categories"
          className="flex flex-wrap items-center gap-1"
        >
          {filterTabs.map(([id, label, count], index) => {
            const active = filter === id
            return (
              <React.Fragment key={id}>
                <button
                  type="button"
                  aria-pressed={active}
                  onClick={() => setFilter(id)}
                  className={
                    active
                      ? "inline-flex h-7 shrink-0 items-center gap-1.5 rounded-md bg-foreground px-2.5 text-xs font-medium text-background shadow-xs transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-background"
                      : "inline-flex h-7 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium text-muted-foreground transition-colors outline-none hover:bg-muted/80 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                  }
                >
                  <span>{label}</span>
                  <span
                    className={
                      active
                        ? "rounded-sm bg-background/15 px-1 py-px text-[10px] leading-none font-medium tabular-nums text-background/85"
                        : "text-[11px] leading-none tabular-nums text-muted-foreground/65"
                    }
                  >
                    {count}
                  </span>
                </button>
                {index === 0 && (
                  <span
                    aria-hidden="true"
                    className="mx-1 h-4 w-px shrink-0 bg-border"
                  />
                )}
              </React.Fragment>
            )
          })}
        </div>

        <div className="flex items-center gap-2">
          <InputGroup className="h-8 w-full sm:w-56">
            <InputGroupAddon>
              <SearchIcon className="size-3.5" />
            </InputGroupAddon>
            <InputGroupInput
              type="text"
              aria-label="Search containers"
              placeholder="Search containers…"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              className="text-xs"
            />
            {search && (
              <InputGroupAddon align="inline-end">
                <InputGroupButton
                  size="icon-xs"
                  aria-label="Clear search"
                  onClick={() => setSearch("")}
                >
                  <XIcon />
                </InputGroupButton>
              </InputGroupAddon>
            )}
          </InputGroup>

          <Button
            size="sm"
            variant="outline"
            disabled={refreshing}
            onClick={() => void loadContainers()}
            className="h-8 shrink-0"
          >
            {refreshing ? (
              <Spinner data-icon="inline-start" />
            ) : (
              <RefreshCwIcon data-icon="inline-start" />
            )}
            Refresh
          </Button>
        </div>
      </div>

      {loadError && (
        <Alert variant="destructive">
          <AlertTriangleIcon className="size-4" />
          <AlertTitle>Failed to load host containers</AlertTitle>
          <AlertDescription>{loadError}</AlertDescription>
        </Alert>
      )}

      {conflicts.length > 0 && (
        <Alert className="border-amber-500/40 bg-amber-500/5">
          <AlertTriangleIcon className="size-4 text-amber-600 dark:text-amber-400" />
          <AlertTitle className="text-amber-700 dark:text-amber-300">
            Detected {conflicts.length} host conflict
            {conflicts.length === 1 ? "" : "s"}
          </AlertTitle>
          <AlertDescription className="text-xs">
            <ul className="mt-1 space-y-0.5">
              {conflicts.map((conf) => (
                <li key={`${conf.kind}:${conf.value}`}>
                  <span className="font-mono font-medium">{conf.value}</span> (
                  {conf.kind === "bind_mount" ? "bind mount" : "host port"})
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

      {!loadError && visibleCount === 0 && (
        <Empty className="border">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <BoxIcon />
            </EmptyMedia>
            <EmptyTitle>No containers found</EmptyTitle>
            <EmptyDescription>
              {trimmedQuery
                ? "Try another search query or clear filters."
                : filter === "managed"
                  ? "No active Upberth-managed containers on this node."
                  : filter === "unmanaged"
                    ? "No unmanaged or orphaned containers on this node."
                    : "No Docker containers detected on this node."}
            </EmptyDescription>
          </EmptyHeader>
          {(trimmedQuery || filter !== "all") && (
            <EmptyContent>
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  setSearch("")
                  setFilter("all")
                }}
              >
                Clear filters
              </Button>
            </EmptyContent>
          )}
        </Empty>
      )}

      {showUnmanaged && unmanaged.length > 0 && (
        <div className="flex flex-col gap-3">
          <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            Unmanaged / Orphaned ({unmanaged.length})
          </h3>

          {unmanagedLayout.multiStacks.map(([project, stackItems]) => {
            const allOrphaned = stackItems.every(
              (c) => c.category === "orphaned"
            )
            const stackBusy = busyKey?.startsWith(`p:${project}:`) ?? false
            return (
              <div key={project} className="flex flex-col gap-1.5">
                <div className="flex flex-wrap items-center justify-between gap-2 px-1">
                  <div className="flex items-center gap-2">
                    <LayersIcon className="size-3.5 text-muted-foreground" />
                    <span className="font-mono text-xs font-semibold">
                      {project}
                    </span>
                    <span className="text-xs text-muted-foreground tabular-nums">
                      {stackItems.length} containers
                    </span>
                    {allOrphaned && (
                      <Badge
                        variant="outline"
                        className="border-amber-500/40 px-1.5 py-0 text-[10px] text-amber-600 dark:text-amber-400"
                      >
                        Orphaned Stack
                      </Badge>
                    )}
                  </div>
                  {canManage && (
                    <div className="flex items-center gap-1.5">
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
                        variant="ghost"
                        disabled={stackBusy}
                        className="text-destructive hover:bg-destructive/10 hover:text-destructive"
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
                    </div>
                  )}
                </div>
                {renderContainerTable(stackItems, true)}
              </div>
            )
          })}

          {unmanagedLayout.singles.length > 0 &&
            renderContainerTable(unmanagedLayout.singles, true)}
        </div>
      )}

      {showManaged && managedGroups.length > 0 && (
        <div className="flex flex-col gap-3">
          <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            Managed ({managed.length})
          </h3>
          {managedGroups.map((group) => {
            const href =
              group.ownerType === "application" && group.ownerId
                ? appsProjectMap?.[group.ownerId]
                  ? `/applications/${appsProjectMap[group.ownerId]}/${group.ownerId}`
                  : "/deployments"
                : group.ownerType === "service" && group.ownerId
                  ? `/services/${group.ownerId}`
                  : null
            return (
              <div
                key={`${group.ownerType}-${group.ownerId ?? group.ownerName}`}
                className="flex flex-col gap-1.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2 px-1">
                  <div className="flex items-center gap-2">
                    <FolderGit2Icon className="size-3.5 text-muted-foreground" />
                    <span className="text-xs font-semibold">
                      {group.ownerName}
                    </span>
                    <Badge
                      variant="secondary"
                      className="px-1.5 py-0 text-[10px]"
                    >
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
                </div>
                {renderContainerTable(group.items, false)}
              </div>
            )
          })}
        </div>
      )}

      {filter === "all" && otherWorkspace.length > 0 && (
        <div className="flex flex-col gap-2">
          <h3 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
            Other Workspace ({otherWorkspace.length})
          </h3>
          {renderContainerTable(otherWorkspace, false)}
        </div>
      )}

      {showCore && core.length > 0 && (
        <div className="flex flex-col gap-2">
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
          {(coreExpanded || filter === "core") &&
            renderContainerTable(core, false)}
        </div>
      )}

      <Sheet
        open={Boolean(selectedContainer)}
        onOpenChange={(open) => {
          if (!open) setSelectedId(null)
        }}
      >
        <SheetContent side="right" className="sm:max-w-md">
          {selectedContainer && (
            <>
              <SheetHeader className="border-b pb-4">
                <div className="flex flex-wrap items-center gap-2 pr-6">
                  <SheetTitle className="font-mono text-sm">
                    {selectedContainer.name}
                  </SheetTitle>
                  {renderCategoryBadge(selectedContainer)}
                </div>
                <SheetDescription className="flex items-center gap-2">
                  <StatusIndicator
                    status={containerStatusKind(selectedContainer)}
                    label={selectedContainer.status}
                  />
                </SheetDescription>
              </SheetHeader>

              <ScrollArea className="flex-1 px-4">
                <dl className="flex flex-col gap-4 py-4 text-xs">
                  <div className="flex flex-col gap-1">
                    <dt className="font-medium text-muted-foreground">
                      Container ID
                    </dt>
                    <dd className="flex items-center justify-between gap-2 rounded-md border bg-muted/40 px-2.5 py-1.5 font-mono">
                      <span className="truncate">{selectedContainer.id}</span>
                      <Button
                        size="icon-xs"
                        variant="ghost"
                        aria-label="Copy container ID"
                        onClick={() => {
                          void navigator.clipboard.writeText(
                            selectedContainer.id
                          )
                          toast.add({
                            type: "success",
                            title: "Container ID copied",
                          })
                        }}
                      >
                        <CopyIcon className="size-3" />
                      </Button>
                    </dd>
                  </div>

                  <div className="flex flex-col gap-1">
                    <dt className="font-medium text-muted-foreground">Image</dt>
                    <dd className="font-mono break-all">
                      {selectedContainer.image}
                    </dd>
                  </div>

                  {(selectedContainer.compose_project ||
                    selectedContainer.compose_service) && (
                    <div className="flex flex-col gap-1">
                      <dt className="font-medium text-muted-foreground">
                        Compose
                      </dt>
                      <dd className="font-mono">
                        {selectedContainer.compose_project ?? "—"}
                        {selectedContainer.compose_service
                          ? ` / ${selectedContainer.compose_service}`
                          : ""}
                      </dd>
                    </div>
                  )}

                  {selectedContainer.owner_name && (
                    <div className="flex items-center justify-between gap-2">
                      <div>
                        <dt className="font-medium text-muted-foreground">
                          Owner
                        </dt>
                        <dd className="mt-0.5 font-medium">
                          {selectedContainer.owner_name}
                        </dd>
                      </div>
                      {getOwnerHref(selectedContainer) && (
                        <Link
                          href={getOwnerHref(selectedContainer)!}
                          className="inline-flex items-center gap-1 font-medium text-primary hover:underline"
                        >
                          Open
                          <ExternalLinkIcon className="size-3" />
                        </Link>
                      )}
                    </div>
                  )}

                  <div className="flex flex-col gap-1.5 border-t pt-3">
                    <dt className="font-medium text-muted-foreground">Ports</dt>
                    {formatDetailedPorts(selectedContainer).length > 0 ? (
                      <dd className="flex flex-col gap-1">
                        {formatDetailedPorts(selectedContainer).map((port) => (
                          <span
                            key={port}
                            className="rounded-md border bg-muted/30 px-2 py-1 font-mono"
                          >
                            {port}
                          </span>
                        ))}
                      </dd>
                    ) : (
                      <dd className="text-muted-foreground">
                        No published host ports
                      </dd>
                    )}
                  </div>

                  <div className="flex flex-col gap-1.5 border-t pt-3">
                    <dt className="font-medium text-muted-foreground">
                      Mounts ({selectedContainer.mounts.length})
                    </dt>
                    {selectedContainer.mounts.length > 0 ? (
                      <dd className="flex flex-col gap-1.5">
                        {selectedContainer.mounts.map((m, idx) => {
                          const conflictKey =
                            m.mount_type === "bind" ? m.source : m.name
                          const isConflicting = Boolean(
                            conflictKey &&
                              selectedContainer.conflicts.some(
                                (x) => x.value === conflictKey
                              )
                          )
                          return (
                            <div
                              key={`${m.destination}-${idx}`}
                              className={cn(
                                "flex flex-col gap-0.5 rounded-md border px-2.5 py-2 font-mono",
                                isConflicting
                                  ? "border-amber-500/40 bg-amber-500/5"
                                  : "bg-muted/30"
                              )}
                            >
                              <div className="flex items-center justify-between gap-2">
                                <span className="truncate font-medium">
                                  {m.mount_type === "volume"
                                    ? m.name || m.source
                                    : m.source}
                                </span>
                                <Badge
                                  variant="outline"
                                  className="shrink-0 px-1 py-0 text-[9px] uppercase"
                                >
                                  {m.mount_type} · {m.rw ? "rw" : "ro"}
                                </Badge>
                              </div>
                              <span className="truncate text-muted-foreground">
                                → {m.destination}
                              </span>
                            </div>
                          )
                        })}
                      </dd>
                    ) : (
                      <dd className="text-muted-foreground">No mounts</dd>
                    )}
                  </div>

                  {selectedContainer.conflicts.length > 0 && (
                    <div className="flex flex-col gap-1.5 rounded-md border border-amber-500/40 bg-amber-500/5 p-2.5">
                      <dt className="flex items-center gap-1.5 font-medium text-amber-700 dark:text-amber-300">
                        <AlertTriangleIcon className="size-3.5" />
                        Conflicts
                      </dt>
                      <dd className="space-y-1 text-muted-foreground">
                        {selectedContainer.conflicts.map((conf) => (
                          <p key={`${conf.kind}:${conf.value}`}>
                            <span className="font-mono text-foreground">
                              {conf.value}
                            </span>{" "}
                            shared with {conf.other_containers.join(", ")}
                          </p>
                        ))}
                      </dd>
                    </div>
                  )}
                </dl>
              </ScrollArea>

              <SheetFooter className="flex-row flex-wrap gap-2 border-t pt-3">
                {selectedContainer.category !== "other_workspace" && (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => void openLogs(selectedContainer.name)}
                  >
                    <ScrollTextIcon data-icon="inline-start" />
                    Logs
                  </Button>
                )}
                {canManage &&
                  (selectedContainer.category === "orphaned" ||
                    selectedContainer.category === "external") && (
                    <>
                      {selectedContainer.state === "running" ? (
                        <>
                          <Button
                            size="sm"
                            variant="outline"
                            disabled={
                              busyKey?.startsWith(
                                `c:${selectedContainer.name}:`
                              ) ?? false
                            }
                            onClick={() =>
                              void handleQuickAction(
                                {
                                  kind: "container",
                                  container_name: selectedContainer.name,
                                },
                                "restart",
                                selectedContainer.name
                              )
                            }
                          >
                            <RotateCcwIcon data-icon="inline-start" />
                            Restart
                          </Button>
                          <Button
                            size="sm"
                            variant="outline"
                            disabled={
                              busyKey?.startsWith(
                                `c:${selectedContainer.name}:`
                              ) ?? false
                            }
                            onClick={() =>
                              void handleQuickAction(
                                {
                                  kind: "container",
                                  container_name: selectedContainer.name,
                                },
                                "stop",
                                selectedContainer.name
                              )
                            }
                          >
                            <SquareIcon data-icon="inline-start" />
                            Stop
                          </Button>
                        </>
                      ) : (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={
                            busyKey?.startsWith(
                              `c:${selectedContainer.name}:`
                            ) ?? false
                          }
                          onClick={() =>
                            void handleQuickAction(
                              {
                                kind: "container",
                                container_name: selectedContainer.name,
                              },
                              "start",
                              selectedContainer.name
                            )
                          }
                        >
                          <PlayIcon data-icon="inline-start" />
                          Start
                        </Button>
                      )}
                      <Button
                        size="sm"
                        variant="destructive"
                        onClick={() =>
                          promptRemove(
                            {
                              kind: "container",
                              container_name: selectedContainer.name,
                            },
                            selectedContainer.name,
                            [selectedContainer]
                          )
                        }
                      >
                        <Trash2Icon data-icon="inline-start" />
                        Remove
                      </Button>
                    </>
                  )}
              </SheetFooter>
            </>
          )}
        </SheetContent>
      </Sheet>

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
              <pre className="font-mono text-xs leading-relaxed break-all whitespace-pre-wrap">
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

      <AlertDialog
        open={Boolean(startConflictDialog)}
        onOpenChange={(open) => {
          if (!open && !retryingStart) setStartConflictDialog(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Cannot start {startConflictDialog?.label} — port conflict
            </AlertDialogTitle>
            <AlertDialogDescription>
              Starting this container would collide with an already-reserved or
              listening port on this node.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {startConflictDialog && (
            <PortConflictAlert
              conflicts={startConflictDialog.conflicts}
              scanWarning={startConflictDialog.scanWarning}
              canOverride={startConflictDialog.canOverride}
              forceOverride={overrideChecked}
              overrideReason={overrideReason}
              onForceOverrideChange={setOverrideChecked}
              onOverrideReasonChange={setOverrideReason}
            />
          )}
          <AlertDialogFooter>
            <Button
              variant="outline"
              disabled={retryingStart}
              onClick={() => setStartConflictDialog(null)}
            >
              Close
            </Button>
            {startConflictDialog?.canOverride && (
              <Button
                variant="destructive"
                disabled={
                  retryingStart ||
                  !overrideChecked ||
                  overrideReason.trim().length < 3
                }
                onClick={() => void confirmForceStart()}
              >
                {retryingStart && <Spinner data-icon="inline-start" />}
                {retryingStart ? "Starting…" : "Force Start"}
              </Button>
            )}
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
