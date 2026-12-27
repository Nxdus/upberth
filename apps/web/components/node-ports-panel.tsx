"use client"

import * as React from "react"
import Link from "next/link"
import {
  ActivityIcon,
  AlertTriangleIcon,
  ArrowRightIcon,
  BoxIcon,
  CheckCircle2Icon,
  CheckIcon,
  CopyIcon,
  CpuIcon,
  DatabaseIcon,
  ExternalLinkIcon,
  GlobeIcon,
  LayersIcon,
  NetworkIcon,
  RefreshCwIcon,
  SearchIcon,
  ShieldIcon,
  SparklesIcon,
  SquareIcon,
  WifiOffIcon,
  XIcon,
} from "lucide-react"

import { TableCardSkeleton } from "@/components/loading-states"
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
  CardDescription,
  CardHeader,
} from "@/components/ui/card"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Input } from "@/components/ui/input"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/components/ui/input-group"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Spinner } from "@/components/ui/spinner"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import {
  fetchNodePorts,
  PORT_SOURCE_LABELS,
  PORT_STATE_LABELS,
  suggestNodePorts,
  type NodePortEntry,
  type NodePortsResponse,
  type PortSource,
  type SuggestPortsResponse,
} from "@/lib/ports"
import { cn } from "@/lib/utils"

type PortFilter =
  | "all"
  | "conflicts"
  | "app_stack"
  | "containers"
  | "core"
  | "os"

function SourceIcon({ source }: { source: PortSource }) {
  const cls = "size-3.5 shrink-0 text-muted-foreground"
  switch (source) {
    case "managed_service":
      return <DatabaseIcon className={cls} />
    case "compose_app":
      return <LayersIcon className={cls} />
    case "route_lan":
    case "route_tailscale":
    case "tailscale_sidecar":
      return <GlobeIcon className={cls} />
    case "core_proxy":
      return <ShieldIcon className={cls} />
    case "docker_container":
      return <BoxIcon className={cls} />
    case "os_process":
      return <CpuIcon className={cls} />
    default:
      return <NetworkIcon className={cls} />
  }
}

function isManagedSource(source: PortSource) {
  return (
    source === "managed_service" ||
    source === "compose_app" ||
    source === "route_lan" ||
    source === "route_tailscale" ||
    source === "tailscale_sidecar"
  )
}

function CopyEndpointButton({ value }: { value: string }) {
  const [copied, setCopied] = React.useState(false)
  return (
    <button
      type="button"
      title={`Copy ${value}`}
      aria-label={`Copy ${value}`}
      className="inline-flex size-5 items-center justify-center rounded text-muted-foreground/60 opacity-0 transition-opacity group-hover/row:opacity-100 hover:bg-muted hover:text-foreground focus-visible:opacity-100"
      onClick={() => {
        void navigator.clipboard?.writeText(value)
        setCopied(true)
        window.setTimeout(() => setCopied(false), 1200)
      }}
    >
      {copied ? (
        <CheckIcon className="size-3 text-status-success" />
      ) : (
        <CopyIcon className="size-3" />
      )}
    </button>
  )
}

function getIndicatorStatus(
  entry: NodePortEntry
): "active" | "offline" | "warning" | "error" {
  if (entry.is_conflict) return "error"
  if (
    entry.state === "running" ||
    entry.state === "listening" ||
    entry.state === "core"
  ) {
    return "active"
  }
  if (entry.state === "stopped" || entry.state === "reserved") return "warning"
  return "offline"
}

export function NodePortsPanel({
  nodeId,
  isOnline,
}: {
  nodeId: string
  isOnline: boolean
}) {
  const [data, setData] = React.useState<NodePortsResponse | null>(null)
  const [loading, setLoading] = React.useState(true)
  const [error, setError] = React.useState<string | null>(null)
  const [filter, setFilter] = React.useState<PortFilter>("all")
  const [query, setQuery] = React.useState("")
  const [hideEphemeralOs, setHideEphemeralOs] = React.useState(true)

  const [checkPortInput, setCheckPortInput] = React.useState("8080")
  const [checkProto, setCheckProto] = React.useState<"tcp" | "udp">("tcp")
  const [checking, setChecking] = React.useState(false)
  const [checkResult, setCheckResult] =
    React.useState<SuggestPortsResponse | null>(null)

  const loadPorts = React.useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      const resp = await fetchNodePorts(nodeId)
      setData(resp)
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load node ports")
    } finally {
      setLoading(false)
    }
  }, [nodeId])

  React.useEffect(() => {
    let active = true
    void fetchNodePorts(nodeId)
      .then((resp) => {
        if (!active) return
        setData(resp)
        setError(null)
      })
      .catch((err) => {
        if (!active) return
        setError(
          err instanceof Error ? err.message : "Failed to load node ports"
        )
      })
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [nodeId, isOnline])

  async function runQuickCheck(e: React.FormEvent) {
    e.preventDefault()
    const num = Number(checkPortInput)
    if (!Number.isInteger(num) || num < 1 || num > 65535) return
    setChecking(true)
    try {
      const res = await suggestNodePorts(nodeId, {
        port: num,
        protocol: checkProto,
        host_ip: "0.0.0.0",
        count: 5,
      })
      setCheckResult(res)
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to check port")
    } finally {
      setChecking(false)
    }
  }

  const entries = React.useMemo(() => data?.entries ?? [], [data?.entries])

  const counts = React.useMemo(() => {
    let reserved = 0
    let active = 0
    let stopped = 0
    let managed = 0
    let containers = 0
    let os = 0
    let core = 0
    let ephemeralOs = 0
    for (const e of entries) {
      if (e.reserves_host_port) reserved += 1
      if (
        e.reserves_host_port &&
        (e.state === "running" ||
          e.state === "listening" ||
          e.state === "core")
      ) {
        active += 1
      }
      if (e.reserves_host_port && e.state === "stopped") stopped += 1
      if (isManagedSource(e.source)) managed += 1
      else if (e.source === "docker_container") containers += 1
      else if (e.source === "core_proxy") core += 1
      else if (e.source === "os_process") {
        os += 1
        if (e.port >= 49152 && !e.is_conflict) ephemeralOs += 1
      }
    }
    return {
      all: entries.length,
      reserved,
      active,
      stopped,
      conflicts: data?.conflicts.length ?? 0,
      managed,
      containers,
      os,
      core,
      ephemeralOs,
    }
  }, [entries, data?.conflicts.length])

  const filtered = React.useMemo(() => {
    const q = query.trim().toLowerCase()
    return entries.filter((e) => {
      if (filter === "conflicts" && !e.is_conflict) return false
      if (filter === "app_stack" && !isManagedSource(e.source)) return false
      if (filter === "containers" && e.source !== "docker_container") {
        return false
      }
      if (filter === "os" && e.source !== "os_process") return false
      if (filter === "core" && e.source !== "core_proxy") return false

      if (
        hideEphemeralOs &&
        filter !== "conflicts" &&
        !q &&
        !e.is_conflict &&
        e.source === "os_process" &&
        e.port >= 49152
      ) {
        return false
      }

      if (!q) return true
      return (
        String(e.port).includes(q) ||
        e.owner_name.toLowerCase().includes(q) ||
        (e.container_name ?? "").toLowerCase().includes(q) ||
        (e.process_name ?? "").toLowerCase().includes(q) ||
        e.host_ip.toLowerCase().includes(q) ||
        e.protocol.toLowerCase().includes(q) ||
        PORT_SOURCE_LABELS[e.source].toLowerCase().includes(q)
      )
    })
  }, [entries, filter, query, hideEphemeralOs])

  const filterTabs: { id: PortFilter; label: string; count: number }[] = [
    { id: "all", label: "All", count: counts.all },
    { id: "conflicts", label: "Conflicts", count: counts.conflicts },
    { id: "app_stack", label: "Upberth", count: counts.managed },
    { id: "containers", label: "Containers", count: counts.containers },
    { id: "core", label: "Core", count: counts.core },
    { id: "os", label: "OS", count: counts.os },
  ]

  if (loading && !data) {
    return (
      <TableCardSkeleton
        headers={["Endpoint", "Source", "Owner / Process", "Target", "State"]}
        columns={["text", "badge", "text", "text", "badge"]}
        rows={7}
      />
    )
  }

  const hasActiveFilter =
    filter !== "all" || query.trim() !== "" || !hideEphemeralOs

  return (
    <div className="flex flex-col gap-5">
      {/* KPI cards matching General & Proxy tabs */}
      <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
        <Card size="sm">
          <CardHeader className="items-center">
            <CardDescription>Fixed Ports</CardDescription>
            <CardAction className="row-span-1 self-center">
              <NetworkIcon className="size-4 text-muted-foreground" />
            </CardAction>
          </CardHeader>
          <CardContent className="flex-1">
            <span className="text-xl font-semibold tabular-nums">
              {counts.reserved}
            </span>
          </CardContent>
        </Card>

        <Card size="sm">
          <CardHeader className="items-center">
            <CardDescription>Active / Listening</CardDescription>
            <CardAction className="row-span-1 self-center">
              <ActivityIcon className="size-4 text-muted-foreground" />
            </CardAction>
          </CardHeader>
          <CardContent className="flex-1">
            <span className="text-xl font-semibold text-status-success tabular-nums">
              {counts.active}
            </span>
          </CardContent>
        </Card>

        <Card size="sm">
          <CardHeader className="items-center">
            <CardDescription>Stopped (Reserved)</CardDescription>
            <CardAction className="row-span-1 self-center">
              <SquareIcon className="size-4 text-muted-foreground" />
            </CardAction>
          </CardHeader>
          <CardContent className="flex-1">
            <span
              className={cn(
                "text-xl font-semibold tabular-nums",
                counts.stopped > 0 && "text-status-warning"
              )}
            >
              {counts.stopped}
            </span>
          </CardContent>
        </Card>

        <Card
          size="sm"
          className={cn(counts.conflicts > 0 && "border-destructive/40")}
        >
          <CardHeader className="items-center">
            <CardDescription
              className={cn(counts.conflicts > 0 && "text-destructive")}
            >
              Conflicts
            </CardDescription>
            <CardAction className="row-span-1 self-center">
              <AlertTriangleIcon
                className={cn(
                  "size-4",
                  counts.conflicts > 0
                    ? "text-destructive"
                    : "text-muted-foreground"
                )}
              />
            </CardAction>
          </CardHeader>
          <CardContent className="flex-1">
            <span
              className={cn(
                "text-xl font-semibold tabular-nums",
                counts.conflicts > 0 && "text-destructive"
              )}
            >
              {counts.conflicts}
            </span>
          </CardContent>
        </Card>
      </div>

      {/* Standard shadcn Alerts matching sibling tabs */}
      {data?.scan_warning && (
        <Alert className="border-amber-500/40 bg-amber-500/5">
          <WifiOffIcon className="size-4 text-amber-600 dark:text-amber-400" />
          <AlertTitle className="text-amber-700 dark:text-amber-300">
            Partial port visibility
          </AlertTitle>
          <AlertDescription className="text-xs">
            {data.scan_warning}
          </AlertDescription>
        </Alert>
      )}

      {error && (
        <Alert variant="destructive">
          <AlertTriangleIcon className="size-4" />
          <AlertTitle>Failed to load node ports</AlertTitle>
          <AlertDescription className="text-xs">{error}</AlertDescription>
          <AlertAction>
            <Button
              size="xs"
              variant="outline"
              onClick={() => void loadPorts()}
            >
              Retry
            </Button>
          </AlertAction>
        </Alert>
      )}

      {counts.conflicts > 0 && (
        <Alert variant="destructive">
          <AlertTriangleIcon className="size-4" />
          <AlertTitle>
            Detected {counts.conflicts} port conflict
            {counts.conflicts === 1 ? "" : "s"}
          </AlertTitle>
          <AlertDescription className="text-xs">
            <ul className="space-y-0.5">
              {data!.conflicts.slice(0, 4).map((c, idx) => (
                <li key={`${c.port}-${c.protocol}-${idx}`}>{c.message}</li>
              ))}
              {counts.conflicts > 4 && (
                <li>+{counts.conflicts - 4} more conflicts</li>
              )}
            </ul>
          </AlertDescription>
          <AlertAction>
            <Button
              type="button"
              size="xs"
              variant="outline"
              onClick={() => setFilter("conflicts")}
            >
              Review conflicts
            </Button>
          </AlertAction>
        </Alert>
      )}

      {/* Check / Find Free Port card placed above toolbar */}
      <Card size="sm">
        <CardContent className="py-3">
          <form
            onSubmit={(e) => void runQuickCheck(e)}
            className="flex flex-wrap items-center gap-2"
          >
            <span className="mr-1 inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
              <SparklesIcon className="size-3.5 text-foreground" />
              Check port
            </span>
            <Input
              type="number"
              min={1}
              max={65535}
              value={checkPortInput}
              onChange={(e) => {
                setCheckPortInput(e.target.value)
                setCheckResult(null)
              }}
              aria-label="Port number to check"
              placeholder="8080"
              className="h-8 w-24 font-mono text-xs tabular-nums"
            />
            <Select
              value={checkProto}
              onValueChange={(v) => {
                setCheckProto(v === "udp" ? "udp" : "tcp")
                setCheckResult(null)
              }}
            >
              <SelectTrigger className="h-8 w-20 text-xs">
                <SelectValue>{checkProto.toUpperCase()}</SelectValue>
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="tcp">TCP</SelectItem>
                <SelectItem value="udp">UDP</SelectItem>
              </SelectContent>
            </Select>
            <Button
              type="submit"
              size="sm"
              variant="outline"
              disabled={checking}
              className="h-8"
            >
              {checking ? (
                <Spinner data-icon="inline-start" />
              ) : (
                <SearchIcon data-icon="inline-start" />
              )}
              Check
            </Button>

            {checkResult && (
              <div className="flex flex-wrap items-center gap-2 pl-1 text-xs">
                {checkResult.available ? (
                  <span className="inline-flex items-center gap-1 font-medium text-status-success">
                    <CheckCircle2Icon className="size-3.5" />:
                    {checkResult.requested_port}/
                    {checkResult.protocol.toUpperCase()} is free
                  </span>
                ) : (
                  <span className="inline-flex items-center gap-1 font-medium text-destructive">
                    <AlertTriangleIcon className="size-3.5" />:
                    {checkResult.requested_port}/
                    {checkResult.protocol.toUpperCase()} is in use
                  </span>
                )}
                {checkResult.suggested_ports.length > 0 && (
                  <div className="flex flex-wrap items-center gap-1">
                    <span className="text-muted-foreground">Try:</span>
                    {checkResult.suggested_ports.slice(0, 4).map((p) => (
                      <Button
                        key={p}
                        type="button"
                        size="xs"
                        variant="outline"
                        className="h-6 px-2 font-mono text-[11px] tabular-nums"
                        onClick={() => setCheckPortInput(String(p))}
                      >
                        :{p}
                      </Button>
                    ))}
                  </div>
                )}
              </div>
            )}
          </form>
        </CardContent>
      </Card>

      {/* External filter bar & search matching Containers tab */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          {filterTabs.map((t) => {
            const active = filter === t.id
            const isConflict = t.id === "conflicts" && t.count > 0
            return (
              <Button
                key={t.id}
                type="button"
                size="xs"
                variant={
                  active
                    ? isConflict
                      ? "destructive"
                      : "secondary"
                    : "outline"
                }
                onClick={() => setFilter(t.id)}
                className={cn(
                  "h-7 shrink-0 gap-1 px-2 text-xs",
                  !active &&
                    isConflict &&
                    "border-destructive/40 text-destructive"
                )}
              >
                <span>{t.label}</span>
                <span className="font-mono text-[11px] opacity-70 tabular-nums">
                  {t.count}
                </span>
              </Button>
            )
          })}
        </div>

        <div className="flex items-center gap-2">
          {counts.ephemeralOs > 0 && (
            <Button
              type="button"
              size="xs"
              variant={hideEphemeralOs ? "outline" : "secondary"}
              className="h-7 shrink-0 px-2 text-xs"
              title="Toggle OS ephemeral ports (>= 49152)"
              onClick={() => setHideEphemeralOs((v) => !v)}
            >
              {hideEphemeralOs
                ? `+${counts.ephemeralOs} ephemeral`
                : "Hide ephemeral"}
            </Button>
          )}

          <InputGroup className="h-8 w-44 sm:w-48">
            <InputGroupAddon>
              <SearchIcon className="size-3.5" />
            </InputGroupAddon>
            <InputGroupInput
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              aria-label="Search ports"
              placeholder="Search port, process…"
              className="text-xs"
            />
            {query && (
              <InputGroupAddon align="inline-end">
                <InputGroupButton
                  aria-label="Clear search"
                  size="icon-xs"
                  onClick={() => setQuery("")}
                >
                  <XIcon />
                </InputGroupButton>
              </InputGroupAddon>
            )}
          </InputGroup>

          <Button
            size="sm"
            variant="outline"
            disabled={loading}
            className="h-8 shrink-0"
            onClick={() => void loadPorts()}
          >
            {loading ? (
              <Spinner data-icon="inline-start" />
            ) : (
              <RefreshCwIcon data-icon="inline-start" />
            )}
            Refresh
          </Button>
        </div>
      </div>

      {/* Table card with sticky header + improved column UX */}
      {filtered.length === 0 ? (
        <Empty className="border">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <NetworkIcon />
            </EmptyMedia>
            <EmptyTitle>No matching port bindings</EmptyTitle>
            <EmptyDescription>
              {hasActiveFilter
                ? "No entries match your active filters or search query."
                : "No fixed host ports or listening sockets were detected on this node."}
            </EmptyDescription>
          </EmptyHeader>
          {hasActiveFilter && (
            <EmptyContent>
              <Button
                size="sm"
                variant="outline"
                onClick={() => {
                  setFilter("all")
                  setQuery("")
                  setHideEphemeralOs(true)
                }}
              >
                Clear filters
              </Button>
            </EmptyContent>
          )}
        </Empty>
      ) : (
        <div className="overflow-hidden rounded-lg border bg-card">
          <div className="max-h-[62vh] overflow-auto">
            <Table>
              <TableHeader className="sticky top-0 z-10 bg-card/95 backdrop-blur-sm">
                <TableRow className="hover:bg-transparent">
                  <TableHead className="w-[230px]">Endpoint</TableHead>
                  <TableHead className="w-[130px]">Source</TableHead>
                  <TableHead>Owner / Process</TableHead>
                  <TableHead className="w-[100px]">Target</TableHead>
                  <TableHead className="w-[140px] text-right">State</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {filtered.map((entry, idx) => {
                  const endpoint = `${entry.host_ip}:${entry.port}`
                  return (
                    <TableRow
                      key={`${entry.source}-${entry.port}-${entry.protocol}-${entry.host_ip}-${entry.owner_name}-${idx}`}
                      className={cn(
                        "group/row",
                        entry.is_conflict &&
                          "bg-destructive/5 hover:bg-destructive/10"
                      )}
                    >
                      <TableCell className="py-2.5">
                        <div className="flex items-center gap-2">
                          <span className="font-mono text-sm font-semibold tabular-nums">
                            :{entry.port}
                          </span>
                          <Badge
                            variant="outline"
                            className="h-4 px-1 font-mono text-[10px] text-muted-foreground uppercase"
                          >
                            {entry.protocol}
                          </Badge>
                          <span className="truncate font-mono text-xs text-muted-foreground">
                            {entry.host_ip}
                          </span>
                          <CopyEndpointButton value={endpoint} />
                        </div>
                      </TableCell>

                      <TableCell className="py-2.5">
                        <div className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
                          <SourceIcon source={entry.source} />
                          <span>{PORT_SOURCE_LABELS[entry.source]}</span>
                        </div>
                      </TableCell>

                      <TableCell className="py-2.5">
                        <div className="flex flex-col gap-0.5">
                          <div className="flex flex-wrap items-center gap-2">
                            {entry.link_href ? (
                              <Link
                                href={entry.link_href}
                                className="inline-flex items-center gap-1 text-sm font-medium hover:underline"
                              >
                                <span>{entry.owner_name}</span>
                                <ExternalLinkIcon className="size-3 text-muted-foreground" />
                              </Link>
                            ) : (
                              <span className="text-sm font-medium">
                                {entry.owner_name}
                              </span>
                            )}
                            {entry.pid && (
                              <span className="rounded bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground tabular-nums">
                                PID {entry.pid}
                              </span>
                            )}
                          </div>
                          {entry.is_conflict &&
                            entry.conflicting_with.length > 0 && (
                              <span className="text-[11px] font-medium text-destructive">
                                Conflicts with{" "}
                                {entry.conflicting_with.join(", ")}
                              </span>
                            )}
                        </div>
                      </TableCell>

                      <TableCell className="py-2.5 font-mono text-xs text-muted-foreground tabular-nums">
                        {entry.container_port ? (
                          <span className="inline-flex items-center gap-1">
                            <ArrowRightIcon className="size-3 opacity-50" />:
                            {entry.container_port}
                          </span>
                        ) : (
                          <span className="opacity-40">—</span>
                        )}
                      </TableCell>

                      <TableCell className="py-2.5 text-right">
                        <div className="inline-flex justify-end">
                          <StatusIndicator
                            status={getIndicatorStatus(entry)}
                            label={
                              entry.is_conflict
                                ? "Conflict"
                                : PORT_STATE_LABELS[entry.state]
                            }
                          />
                        </div>
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2 border-t px-4 py-2 text-[11px] text-muted-foreground">
            <span className="tabular-nums">
              Showing {filtered.length} of {entries.length} entries
              {hideEphemeralOs &&
                filter !== "conflicts" &&
                !query.trim() &&
                counts.ephemeralOs > 0 &&
                ` (${counts.ephemeralOs} OS ephemeral hidden)`}
            </span>
            {data?.scanned_at && (
              <span className="font-mono tabular-nums">
                Scanned {new Date(data.scanned_at).toLocaleTimeString()}
              </span>
            )}
          </div>
        </div>
      )}
    </div>
  )
}
