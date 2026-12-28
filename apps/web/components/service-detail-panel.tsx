"use client"

import * as React from "react"
import Link from "next/link"
import {
  ArrowLeftIcon,
  BoxIcon,
  CopyIcon,
  EyeIcon,
  EyeOffIcon,
  HardDriveIcon,
  MoreHorizontalIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  RotateCcwIcon,
  SaveIcon,
  ServerIcon,
  SquareIcon,
  Trash2Icon,
} from "lucide-react"

import { AppTemplateLogo } from "@/components/app-template-logo"
import { ContainerLogsConsole } from "@/components/container-logs-console"
import { formatServiceEngineLabel } from "@/lib/managed-service-engines"
import { StatusIndicator } from "@/components/status-indicator"
import { PortConflictAlert } from "@/components/port-conflict-alert"
import {
  checkNodePorts,
  type NodePortCheckResponse,
  type PortConflictErrorPayload,
} from "@/lib/ports"
import { useLiveInvalidation } from "@/components/live-events"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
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
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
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
  BackupPolicyRecord,
  BackupRunRecord,
  ContainerActionResponse,
  ManagedServiceRecord,
  ServiceConnectionResponse,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

import { ServiceDomainsPanel } from "@/components/service-domains-panel"

export type ServiceDetailSection = "config" | "domains" | "logs" | "credentials" | "backups"

export const SERVICE_SECTION_LABELS: Record<ServiceDetailSection, string> = {
  config: "Configuration",
  domains: "Domains",
  logs: "Runtime Logs",
  credentials: "Credentials",
  backups: "Backups",
}

const SERVICE_SECTIONS: ServiceDetailSection[] = [
  "config",
  "domains",
  "logs",
  "credentials",
  "backups",
]

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GiB`
  }
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`
  }
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KiB`
  return `${bytes} B`
}

export function ServiceDetailPanel({
  service,
  nodes,
  canManage,
  activeSection,
  onSelectSection,
  onServiceUpdated,
  onServiceDeleted,
}: {
  service: ManagedServiceRecord
  nodes: NodeSnapshot[]
  canManage: boolean
  activeSection: ServiceDetailSection
  onSelectSection: (section: ServiceDetailSection) => void
  onServiceUpdated: (updated: ManagedServiceRecord) => void
  onServiceDeleted: (serviceId: string) => void
}) {
  const [name, setName] = React.useState(service.name)
  const [image, setImage] = React.useState(service.image)
  const [hostPort, setHostPort] = React.useState(String(service.host_port))
  const [databaseName, setDatabaseName] = React.useState(service.database_name)
  const [nodeId, setNodeId] = React.useState(service.node_id ?? "none")
  const [portCheck, setPortCheck] =
    React.useState<NodePortCheckResponse | null>(null)
  const [forceOverride, setForceOverride] = React.useState(false)
  const [overrideReason, setOverrideReason] = React.useState("")
  const [saving, setSaving] = React.useState(false)
  const [actionBusy, setActionBusy] = React.useState<string | null>(null)

  const [connection, setConnection] =
    React.useState<ServiceConnectionResponse | null>(null)
  const [revealed, setRevealed] = React.useState(false)
  const [restartOpen, setRestartOpen] = React.useState(false)
  const [loadingCreds, setLoadingCreds] = React.useState(false)

  const [policies, setPolicies] = React.useState<BackupPolicyRecord[]>([])
  const [runs, setRuns] = React.useState<BackupRunRecord[]>([])
  const [policyModalOpen, setPolicyModalOpen] = React.useState(false)
  const [policyName, setPolicyName] = React.useState("")
  const [policyCron, setPolicyCron] = React.useState("0 2 * * *")
  const [policyBucket, setPolicyBucket] = React.useState("upberth-backups")
  const [policyEndpoint, setPolicyEndpoint] = React.useState("")
  const [policyRetention, setPolicyRetention] = React.useState("7")
  const [savingPolicy, setSavingPolicy] = React.useState(false)

  const [deleteOpen, setDeleteOpen] = React.useState(false)
  const [deleting, setDeleting] = React.useState(false)

  const nodeNameById = React.useMemo(
    () => new Map(nodes.map((n) => [n.node_id, n.node_name])),
    [nodes]
  )

  const loadBackups = React.useCallback(async () => {
    const [polRes, runRes] = await Promise.all([
      fetch("/api/upberth/backups/policies", { cache: "no-store" }),
      fetch("/api/upberth/backups/runs", { cache: "no-store" }),
    ])
    if (polRes.ok) {
      const data = (await polRes.json()) as { policies: BackupPolicyRecord[] }
      setPolicies(data.policies.filter((p) => p.service_id === service.id))
    }
    if (runRes.ok) {
      const data = (await runRes.json()) as { runs: BackupRunRecord[] }
      setRuns(data.runs.filter((r) => r.service_id === service.id))
    }
  }, [service.id])

  React.useEffect(() => {
    if (activeSection !== "backups") return
    let active = true
    ;(async () => {
      if (active) await loadBackups()
    })()
    return () => {
      active = false
    }
  }, [activeSection, loadBackups])

  useLiveInvalidation(
    ["backups", "services"],
    () => {
      void loadBackups()
    },
    { enabled: activeSection === "backups" }
  )

  async function loadCredentials() {
    if (!canManage || loadingCreds) return
    setLoadingCreds(true)
    try {
      const res = await fetch(
        `/api/upberth/services/${service.id}/connection`,
        {
          cache: "no-store",
        }
      )
      if (!res.ok) {
        toast.add({ type: "error", title: "Failed to load credentials" })
        return
      }
      setConnection((await res.json()) as ServiceConnectionResponse)
      setRevealed(true)
    } catch {
      toast.add({ type: "error", title: "Failed to load credentials" })
    } finally {
      setLoadingCreds(false)
    }
  }

  const parsedCfgPort = Number(hostPort)
  const portOrNodeChanged =
    parsedCfgPort !== service.host_port ||
    (nodeId === "none" ? null : nodeId) !== service.node_id
  const canCheckCfgPort =
    portOrNodeChanged &&
    nodeId !== "none" &&
    Number.isInteger(parsedCfgPort) &&
    parsedCfgPort >= 1 &&
    parsedCfgPort <= 65535
  React.useEffect(() => {
    if (!canCheckCfgPort) return
    let active = true
    const timer = window.setTimeout(() => {
      void checkNodePorts(
        nodeId,
        [{ port: parsedCfgPort, protocol: "tcp", host_ip: "127.0.0.1" }],
        {
          service_id: service.id,
          container_names: [service.container_name],
        }
      )
        .then((res) => {
          if (active) setPortCheck(res)
        })
        .catch(() => {})
    }, 250)
    return () => {
      active = false
      window.clearTimeout(timer)
    }
  }, [nodeId, parsedCfgPort, canCheckCfgPort, service.id, service.container_name])
  const visiblePortCheck =
    canCheckCfgPort && portCheck?.node_id === nodeId ? portCheck : null

  async function saveConfig(redeployAfter: boolean) {
    if (!canManage) return
    setSaving(true)
    try {
      const res = await fetch(`/api/upberth/services/${service.id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: name.trim(),
          image: image.trim(),
          host_port: Number(hostPort) || service.host_port,
          database_name: databaseName.trim() || service.database_name,
          node_id: nodeId === "none" ? null : nodeId,
          force_override: forceOverride,
          override_reason: forceOverride ? overrideReason.trim() : undefined,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        const errPayload = data as PortConflictErrorPayload
        if (res.status === 409 && errPayload.conflicts?.length) {
          setPortCheck({
            node_id: nodeId,
            online: true,
            scan_fresh: true,
            scan_warning: errPayload.scan_warning,
            can_override: Boolean(errPayload.can_override),
            ok: false,
            conflicts: errPayload.conflicts,
            suggestions: errPayload.suggestions ?? {},
          })
        }
        toast.add({
          type: "error",
          title: "Failed to save service configuration",
          description: errPayload.error,
        })
        return
      }
      const updated = data as ManagedServiceRecord
      onServiceUpdated(updated)
      setConnection(null)
      toast.add({
        type: "success",
        title: "Configuration saved",
        description: updated.name,
      })

      if (redeployAfter && updated.node_id) {
        await runContainerAction("redeploy")
      }
    } finally {
      setSaving(false)
    }
  }

  async function runContainerAction(
    action: "start" | "stop" | "restart" | "redeploy"
  ) {
    setActionBusy(action)
    try {
      const res = await fetch(
        `/api/upberth/services/${service.id}/container/${action}`,
        { method: "POST" }
      )
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: `Service ${action} failed`,
          description: (data as { error?: string }).error,
        })
        return
      }
      const result = data as ContainerActionResponse
      if (result.success) {
        const nextStatus =
          action === "stop"
            ? "stopped"
            : action === "redeploy"
              ? "provisioning"
              : "running"
        onServiceUpdated({ ...service, status: nextStatus })
        toast.add({
          type: "success",
          title:
            action === "redeploy"
              ? "Redeploy dispatched"
              : `Service ${action} completed`,
          description: result.output || service.name,
        })
      } else {
        toast.add({
          type: "error",
          title: `Service ${action} failed`,
          description: result.error ?? undefined,
        })
      }
    } finally {
      setActionBusy(null)
    }
  }

  async function handleCreatePolicy(e: React.FormEvent) {
    e.preventDefault()
    setSavingPolicy(true)
    try {
      const res = await fetch("/api/upberth/backups/policies", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          service_id: service.id,
          name: policyName.trim(),
          schedule_cron: policyCron.trim(),
          retention_count: Number(policyRetention) || 7,
          s3_endpoint: policyEndpoint.trim() || null,
          s3_bucket: policyBucket.trim(),
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to create backup policy",
          description: (data as { error?: string }).error,
        })
        return
      }
      setPolicyModalOpen(false)
      setPolicyName("")
      toast.add({ type: "success", title: "Backup policy created" })
      await loadBackups()
    } finally {
      setSavingPolicy(false)
    }
  }

  async function runBackupNow(policyId: string) {
    const res = await fetch(`/api/upberth/backups/policies/${policyId}/run`, {
      method: "POST",
    })
    if (res.ok) {
      toast.add({ type: "success", title: "Backup dispatched" })
      await loadBackups()
    } else {
      toast.add({ type: "error", title: "Failed to trigger backup" })
    }
  }

  async function handleDeleteService() {
    setDeleting(true)
    try {
      const res = await fetch(`/api/upberth/services/${service.id}`, {
        method: "DELETE",
      })
      if (res.ok) {
        setDeleteOpen(false)
        toast.add({
          type: "success",
          title: "Service deleted",
          description: service.name,
        })
        onServiceDeleted(service.id)
      } else {
        toast.add({ type: "error", title: "Failed to delete service" })
      }
    } finally {
      setDeleting(false)
    }
  }

  async function copyValue(value: string, label: string) {
    try {
      await navigator.clipboard.writeText(value)
      toast.add({ type: "success", title: `${label} copied` })
    } catch {
      toast.add({ type: "error", title: "Could not copy to clipboard" })
    }
  }

  const assignedNodeName = service.node_id
    ? (nodeNameById.get(service.node_id) ?? "Assigned")
    : "Unassigned"
  const selectedNodeLabel =
    nodeId === "none" ? "Unassigned" : (nodeNameById.get(nodeId) ?? "Assigned")
  const isRunning = service.status.toLowerCase() === "running"
  const hasNode = Boolean(service.node_id)

  return (
    <div className="flex flex-col gap-6">
      {/* Service Header */}
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-2.5">
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="Back to services"
              render={<Link href="/services" />}
            >
              <ArrowLeftIcon />
            </Button>
            <h1 className="min-w-0 text-2xl font-semibold tracking-tight break-words">
              {service.name}
            </h1>
            <StatusIndicator status={service.status} />
          </div>
          <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 pl-10 font-mono text-xs text-muted-foreground">
            <span>{service.container_name}</span>
            <span className="text-border">·</span>
            <span>{service.image}</span>
            <span className="text-border">·</span>
            <span>{assignedNodeName}</span>
            <span className="text-border">·</span>
            <span className="tabular-nums">:{service.host_port}</span>
          </div>
        </div>

        {canManage && (
          <div className="flex flex-wrap items-center gap-2">
            {isRunning ? (
              <Button
                disabled={!hasNode || Boolean(actionBusy)}
                onClick={() => setRestartOpen(true)}
              >
                <RotateCcwIcon data-icon="inline-start" />
                {actionBusy === "restart" ? "Restarting…" : "Restart Container"}
              </Button>
            ) : (
              <Button
                disabled={!hasNode || Boolean(actionBusy)}
                onClick={() => void runContainerAction("start")}
              >
                <PlayIcon data-icon="inline-start" />
                {actionBusy === "start" ? "Starting…" : "Start"}
              </Button>
            )}

            <DropdownMenu>
              <DropdownMenuTrigger
                render={
                  <Button
                    size="icon"
                    variant="outline"
                    aria-label="Service actions"
                  />
                }
              >
                <MoreHorizontalIcon />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="min-w-44">
                <DropdownMenuGroup>
                  <DropdownMenuItem
                    disabled={!hasNode || Boolean(actionBusy)}
                    onClick={() => void runContainerAction("stop")}
                  >
                    <SquareIcon />
                    <span>Stop Container</span>
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    disabled={!hasNode}
                    onClick={() => void runContainerAction("redeploy")}
                  >
                    <RefreshCwIcon />
                    <span>Recreate Container from Configuration</span>
                  </DropdownMenuItem>
                </DropdownMenuGroup>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                  <DropdownMenuItem
                    variant="destructive"
                    onClick={() => setDeleteOpen(true)}
                  >
                    <Trash2Icon />
                    <span>Delete Service</span>
                  </DropdownMenuItem>
                </DropdownMenuGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          </div>
        )}
      </div>

      {/* Horizontal Section Tabs */}
      <Tabs
        value={activeSection}
        onValueChange={(value) => {
          const next = value as ServiceDetailSection
          if (next !== "credentials") {
            setRevealed(false)
            setConnection(null)
          }
          onSelectSection(next)
        }}
        className="gap-6"
      >
        <div className="border-b">
          <TabsList variant="line" className="h-auto flex-wrap">
            {SERVICE_SECTIONS.map((section) => (
              <TabsTrigger key={section} value={section}>
                {SERVICE_SECTION_LABELS[section]}
              </TabsTrigger>
            ))}
          </TabsList>
        </div>

        <TabsContent value="domains">
          <ServiceDomainsPanel service={service} canManage={canManage} />
        </TabsContent>

        {/* CONFIGURATION */}
        <TabsContent value="config" className="flex flex-col gap-5">
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
            <Card size="sm">
              <CardHeader>
                <CardDescription>Engine</CardDescription>
                <CardAction>
                  <AppTemplateLogo templateId={service.kind} size="compact" />
                </CardAction>
              </CardHeader>
              <CardContent className="gap-0.5">
                <span className="text-base font-semibold">
                  {formatServiceEngineLabel(service.kind, service.image)}
                </span>
                <span className="truncate font-mono text-xs text-muted-foreground">
                  {service.image}
                </span>
              </CardContent>
            </Card>

            <Card size="sm">
              <CardHeader>
                <CardDescription>Target Node</CardDescription>
                <CardAction>
                  <ServerIcon className="size-4 text-muted-foreground" />
                </CardAction>
              </CardHeader>
              <CardContent className="gap-0.5">
                {service.node_id ? (
                  <Link
                    href={`/nodes/${service.node_id}`}
                    className="text-base font-semibold hover:underline"
                  >
                    {assignedNodeName}
                  </Link>
                ) : (
                  <span className="text-base font-semibold text-muted-foreground">
                    Unassigned
                  </span>
                )}
                <span className="font-mono text-xs text-muted-foreground tabular-nums">
                  port :{service.host_port}
                </span>
              </CardContent>
            </Card>

            <Card size="sm">
              <CardHeader>
                <CardDescription>Container</CardDescription>
                <CardAction>
                  <BoxIcon className="size-4 text-muted-foreground" />
                </CardAction>
              </CardHeader>
              <CardContent className="gap-1.5">
                <div>
                  <StatusIndicator status={service.status} />
                </div>
                <span className="truncate font-mono text-xs text-muted-foreground">
                  {service.container_name}
                </span>
              </CardContent>
            </Card>
          </div>

          <form
            onSubmit={(e) => {
              e.preventDefault()
              void saveConfig(false)
            }}
          >
            <Card>
              <CardHeader>
                <CardTitle>Service Configuration</CardTitle>
                <CardDescription>
                  Update runtime settings or redeploy this service container.
                </CardDescription>
              </CardHeader>
              <CardContent>
                <FieldGroup>
                  <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="svc-cfg-name">
                        Service Name
                      </FieldLabel>
                      <Input
                        id="svc-cfg-name"
                        required
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="svc-cfg-image">
                        Container Image
                      </FieldLabel>
                      <Input
                        id="svc-cfg-image"
                        required
                        className="font-mono"
                        value={image}
                        onChange={(e) => setImage(e.target.value)}
                      />
                    </Field>
                  </div>

                  <div
                    className={cn(
                      "grid grid-cols-1 gap-4",
                      service.kind === "postgres"
                        ? "sm:grid-cols-3"
                        : "sm:grid-cols-2"
                    )}
                  >
                    <Field>
                      <FieldLabel>Target Node</FieldLabel>
                      <Select
                        value={nodeId}
                        onValueChange={(v) => setNodeId(v ?? "none")}
                      >
                        <SelectTrigger className="w-full">
                          <SelectValue>{selectedNodeLabel}</SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                          <SelectGroup>
                            <SelectItem value="none">Unassigned</SelectItem>
                            {nodes.map((n) => (
                              <SelectItem key={n.node_id} value={n.node_id}>
                                {n.node_name}
                              </SelectItem>
                            ))}
                          </SelectGroup>
                        </SelectContent>
                      </Select>
                    </Field>

                    <Field>
                      <FieldLabel htmlFor="svc-cfg-port">Host Port</FieldLabel>
                      <Input
                        id="svc-cfg-port"
                        type="number"
                        min={1}
                        max={65535}
                        required
                        className="font-mono tabular-nums"
                        value={hostPort}
                        onChange={(e) => {
                          setHostPort(e.target.value)
                          setForceOverride(false)
                        }}
                      />
                    </Field>

                    {service.kind === "postgres" && (
                      <Field>
                        <FieldLabel htmlFor="svc-cfg-db">
                          Database Name
                        </FieldLabel>
                        <Input
                          id="svc-cfg-db"
                          required
                          className="font-mono"
                          value={databaseName}
                          onChange={(e) => setDatabaseName(e.target.value)}
                        />
                      </Field>
                    )}
                  </div>
                  {visiblePortCheck && (
                    <PortConflictAlert
                      conflicts={visiblePortCheck.conflicts}
                      scanWarning={visiblePortCheck.scan_warning}
                      canOverride={visiblePortCheck.can_override}
                      forceOverride={forceOverride}
                      overrideReason={overrideReason}
                      onForceOverrideChange={setForceOverride}
                      onOverrideReasonChange={setOverrideReason}
                      onPickPort={(p) => {
                        setHostPort(String(p))
                        setForceOverride(false)
                      }}
                    />
                  )}
                </FieldGroup>
              </CardContent>
              <CardFooter className="justify-end gap-2">
                <Button
                  type="submit"
                  variant={nodeId !== "none" ? "outline" : "default"}
                  disabled={!canManage || saving}
                >
                  <SaveIcon data-icon="inline-start" />
                  {saving ? "Saving…" : "Save Changes"}
                </Button>
                {nodeId !== "none" && (
                  <Button
                    type="button"
                    disabled={!canManage || saving || Boolean(actionBusy)}
                    onClick={() => void saveConfig(true)}
                  >
                    <RefreshCwIcon data-icon="inline-start" />
                    Save &amp; Redeploy
                  </Button>
                )}
              </CardFooter>
            </Card>
          </form>
        </TabsContent>

        {/* RUNTIME LOGS */}
        <TabsContent value="logs" className="flex flex-col gap-5">
          <ContainerLogsConsole
            fetchUrl={`/api/upberth/services/${service.id}/container/logs`}
            containerLabel={service.container_name}
            disabled={!hasNode}
            disabledMessage="Assign this service to a node and deploy it to stream runtime container logs."
          />
        </TabsContent>

        {/* CREDENTIALS */}
        <TabsContent value="credentials" className="flex flex-col gap-5">
          {!canManage ? (
            <Alert>
              <AlertTitle>Credentials are restricted</AlertTitle>
              <AlertDescription>
                A developer role or higher is required to reveal credentials.
              </AlertDescription>
            </Alert>
          ) : (
            <Card>
              <CardHeader>
                <CardTitle>Connection Credentials</CardTitle>
                <CardDescription>
                  Reveal encrypted connection URIs and secrets when needed.
                </CardDescription>
                <CardAction>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={loadingCreds}
                    onClick={() => {
                      if (revealed) {
                        setRevealed(false)
                        setConnection(null)
                      } else void loadCredentials()
                    }}
                  >
                    {revealed ? (
                      <EyeOffIcon data-icon="inline-start" />
                    ) : (
                      <EyeIcon data-icon="inline-start" />
                    )}
                    {revealed ? "Hide Secrets" : "Reveal Secrets"}
                  </Button>
                </CardAction>
              </CardHeader>
              <CardContent className="gap-0 divide-y text-xs">
                {[
                  {
                    label: "External URI",
                    value: connection?.connection_uri ?? "",
                    secret: true,
                  },
                  {
                    label: "Internal Docker URI",
                    value: connection?.internal_uri ?? "",
                    secret: true,
                  },
                  {
                    label: "Host",
                    value: "127.0.0.1",
                    secret: false,
                  },
                  {
                    label: "Port",
                    value: String(service.host_port),
                    secret: false,
                  },
                  ...(service.kind === "postgres"
                    ? [
                        {
                          label: "Database",
                          value: service.database_name,
                          secret: false,
                        },
                        {
                          label: "Username",
                          value: service.username,
                          secret: false,
                        },
                      ]
                    : []),
                  ...(service.kind !== "seaweedfs"
                    ? [
                        {
                          label: "Password",
                          value: connection?.password ?? "",
                          secret: true,
                        },
                      ]
                    : []),
                ].map((row) => (
                  <div
                    key={row.label}
                    className="flex flex-wrap items-center justify-between gap-3 py-3 first:pt-0 last:pb-0"
                  >
                    <span className="w-36 shrink-0 text-muted-foreground">
                      {row.label}
                    </span>
                    <span className="min-w-0 flex-1 truncate font-mono">
                      {row.secret && !revealed
                        ? "••••••••••••••••••••••••"
                        : row.value || "—"}
                    </span>
                    <Tooltip>
                      <TooltipTrigger
                        render={
                          <Button
                            aria-label={`Copy ${row.label}`}
                            size="icon-sm"
                            variant="ghost"
                            disabled={!row.value || (row.secret && !revealed)}
                            onClick={() => copyValue(row.value, row.label)}
                          >
                            <CopyIcon aria-hidden="true" />
                          </Button>
                        }
                      />
                      <TooltipContent>Copy {row.label}</TooltipContent>
                    </Tooltip>
                  </div>
                ))}
              </CardContent>
            </Card>
          )}
        </TabsContent>

        {/* BACKUPS */}
        <TabsContent value="backups" className="flex flex-col gap-5">
          <Card>
            <CardHeader>
              <CardTitle>Backup Policies</CardTitle>
              <CardDescription>
                Scheduled dumps configured for {service.name}.
              </CardDescription>
              <CardAction>
                <Button
                  size="sm"
                  disabled={!canManage}
                  onClick={() => setPolicyModalOpen(true)}
                >
                  <PlusIcon data-icon="inline-start" />
                  New Policy
                </Button>
              </CardAction>
            </CardHeader>
            <CardContent>
              {policies.length === 0 ? (
                <Empty>
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <HardDriveIcon />
                    </EmptyMedia>
                    <EmptyTitle>
                      No backup policies for {service.name}
                    </EmptyTitle>
                    <EmptyDescription>
                      Schedule automated encrypted dumps to S3-compatible
                      storage.
                    </EmptyDescription>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      variant="outline"
                      disabled={!canManage}
                      onClick={() => setPolicyModalOpen(true)}
                    >
                      <PlusIcon data-icon="inline-start" />
                      New Policy
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : (
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Policy</TableHead>
                      <TableHead>Schedule</TableHead>
                      <TableHead>Bucket</TableHead>
                      <TableHead>Retention</TableHead>
                      <TableHead className="w-24" />
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {policies.map((p) => (
                      <TableRow key={p.id}>
                        <TableCell className="font-medium">{p.name}</TableCell>
                        <TableCell className="font-mono text-xs text-muted-foreground">
                          {p.schedule_cron}
                        </TableCell>
                        <TableCell className="font-mono text-xs text-muted-foreground">
                          s3://{p.s3_bucket}/{p.s3_prefix}
                        </TableCell>
                        <TableCell className="text-xs tabular-nums">
                          {p.retention_count} copies
                        </TableCell>
                        <TableCell className="text-right">
                          <Button
                            size="sm"
                            variant="outline"
                            disabled={!canManage}
                            onClick={() => void runBackupNow(p.id)}
                          >
                            <PlayIcon data-icon="inline-start" />
                            Run
                          </Button>
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              )}
            </CardContent>
          </Card>

          {runs.length > 0 && (
            <Card>
              <CardHeader>
                <CardTitle>Recent Runs</CardTitle>
              </CardHeader>
              <CardContent>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Status</TableHead>
                      <TableHead>Archive</TableHead>
                      <TableHead>Size</TableHead>
                      <TableHead>Started</TableHead>
                      <TableHead className="w-24" />
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {runs.map((r) => (
                      <TableRow key={r.id}>
                        <TableCell>
                          <StatusIndicator status={r.status} />
                        </TableCell>
                        <TableCell className="max-w-xs truncate font-mono text-xs text-muted-foreground">
                          {r.object_key}
                        </TableCell>
                        <TableCell className="font-mono text-xs tabular-nums">
                          {formatBytes(r.size_bytes)}
                        </TableCell>
                        <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                          {new Date(r.started_at).toLocaleString()}
                        </TableCell>
                        <TableCell className="text-right">
                          <Button
                            size="sm"
                            variant="ghost"
                            disabled={!canManage || r.status !== "succeeded"}
                            render={
                              <Link
                                href={`/backups?tab=history&restore=${encodeURIComponent(r.id)}`}
                              />
                            }
                          >
                            <RotateCcwIcon data-icon="inline-start" />
                            Restore
                          </Button>
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </CardContent>
            </Card>
          )}
        </TabsContent>
      </Tabs>

      {/* Create Backup Policy Modal */}
      <Dialog open={policyModalOpen} onOpenChange={setPolicyModalOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>New Backup Policy · {service.name}</DialogTitle>
            <DialogDescription>
              Schedule automated encrypted dumps to S3-compatible storage.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleCreatePolicy} className="flex flex-col gap-4">
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="svc-pol-name">Policy Name</FieldLabel>
                <Input
                  id="svc-pol-name"
                  required
                  placeholder="Nightly backup"
                  value={policyName}
                  onChange={(e) => setPolicyName(e.target.value)}
                />
              </Field>
              <div className="grid grid-cols-2 gap-3">
                <Field>
                  <FieldLabel htmlFor="svc-pol-cron">Cron (UTC)</FieldLabel>
                  <Input
                    id="svc-pol-cron"
                    required
                    className="font-mono"
                    value={policyCron}
                    onChange={(e) => setPolicyCron(e.target.value)}
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="svc-pol-ret">Retention</FieldLabel>
                  <Input
                    id="svc-pol-ret"
                    type="number"
                    min={1}
                    max={365}
                    className="font-mono tabular-nums"
                    value={policyRetention}
                    onChange={(e) => setPolicyRetention(e.target.value)}
                  />
                </Field>
              </div>
              <Field>
                <FieldLabel htmlFor="svc-pol-bucket">S3 Bucket</FieldLabel>
                <Input
                  id="svc-pol-bucket"
                  required
                  className="font-mono"
                  value={policyBucket}
                  onChange={(e) => setPolicyBucket(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="svc-pol-endpoint">
                  S3 Endpoint (optional)
                </FieldLabel>
                <Input
                  id="svc-pol-endpoint"
                  placeholder="http://127.0.0.1:18333"
                  className="font-mono"
                  value={policyEndpoint}
                  onChange={(e) => setPolicyEndpoint(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => setPolicyModalOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={savingPolicy}>
                <PlusIcon data-icon="inline-start" />
                {savingPolicy ? "Creating…" : "Create Policy"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* Restart Confirmation */}
      <AlertDialog open={restartOpen} onOpenChange={setRestartOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Restart {service.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              The service on {assignedNodeName} may be briefly unavailable.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => void runContainerAction("restart")}
            >
              Restart service
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      {/* Delete Confirmation */}
      <AlertDialog open={deleteOpen} onOpenChange={setDeleteOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Delete service &ldquo;{service.name}&rdquo;?
            </AlertDialogTitle>
            <AlertDialogDescription>
              This removes the managed service record and encrypted credentials.
              Make sure you have a recent backup before deleting.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={deleting}>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deleting}
              onClick={() => void handleDeleteService()}
            >
              {deleting ? "Deleting…" : "Delete Service"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
