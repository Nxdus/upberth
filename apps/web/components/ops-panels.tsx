"use client"

import * as React from "react"
import Link from "next/link"
import { useSearchParams } from "next/navigation"
import {
  ActivityIcon,
  AlertTriangleIcon,
  ClockIcon,
  DatabaseIcon,
  HardDriveIcon,
  HistoryIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  RotateCcwIcon,
  SendIcon,
  ShieldAlertIcon,
  Trash2Icon,
  WebhookIcon,
} from "lucide-react"

import { AlertIncidentsPanel } from "@/components/alert-incidents-panel"
import { PageHeader } from "@/components/layout/page-header"
import {
  KpiStripSkeleton,
  MetricsGridSkeleton,
  TableCardSkeleton,
} from "@/components/loading-states"
import { NodeMetricsGrid } from "@/components/node-metrics-chart"
import { StatusIndicator } from "@/components/status-indicator"
import { UptimeChecksPanel } from "@/components/uptime-checks-panel"
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert"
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
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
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
import type {
  AlertEventRecord,
  AlertRuleRecord,
  BackupPolicyRecord,
  BackupRunRecord,
  ManagedServiceRecord,
  MetricSampleRecord,
  NotificationChannelPublic,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"

export { ServicesPanel } from "@/components/services-panel"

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

function formatShortTime(iso: string | null): string {
  if (!iso) return "Never"
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return "—"
  return d.toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  })
}

const BACKUP_CRON_PRESETS = [
  { value: "0 * * * *", label: "Hourly (UTC)" },
  { value: "0 */6 * * *", label: "Every 6 hours (UTC)" },
  { value: "0 2 * * *", label: "Daily at 02:00 UTC" },
  { value: "0 2 * * 0", label: "Weekly · Sun 02:00 UTC" },
] as const

const BACKUP_PRESET_SET = new Set<string>(
  BACKUP_CRON_PRESETS.map((p) => p.value)
)

const METRIC_LABELS: Record<string, string> = {
  cpu_percent: "CPU %",
  memory_percent: "Memory %",
  temperature_celsius: "Temperature (°C)",
}

const CHANNEL_LABELS: Record<string, string> = {
  discord: "Discord",
  slack: "Slack",
  webhook: "Signed Webhook",
}

export function BackupsPanel({
  services,
  servicesStatus,
  refreshing,
  onRetryServices,
  canManage,
}: {
  services: ManagedServiceRecord[]
  servicesStatus: "loading" | "ready" | "error"
  refreshing: boolean
  onRetryServices: () => void
  canManage: boolean
}) {
  const search = useSearchParams()
  const activeTab = search.get("tab") === "history" ? "history" : "policies"
  function updateView(key: string, value: string | null) {
    const url = new URL(window.location.href)
    if (value) url.searchParams.set(key, value)
    else url.searchParams.delete(key)
    window.history.replaceState(null, "", url)
  }
  const [policies, setPolicies] = React.useState<BackupPolicyRecord[]>([])
  const [runs, setRuns] = React.useState<BackupRunRecord[]>([])
  const [dataStatus, setDataStatus] = React.useState<
    "loading" | "ready" | "error"
  >("loading")

  const [createOpen, setCreateOpen] = React.useState(false)
  const [serviceId, setServiceId] = React.useState("")
  const [name, setName] = React.useState("")
  const [bucket, setBucket] = React.useState("upberth-backups")
  const [prefix, setPrefix] = React.useState("upberth-backups/")
  const [endpoint, setEndpoint] = React.useState("")
  const [s3Region, setS3Region] = React.useState("us-east-1")
  const [s3AccessKey, setS3AccessKey] = React.useState("")
  const [s3SecretKey, setS3SecretKey] = React.useState("")
  const [cron, setCron] = React.useState("0 2 * * *")
  const [retention, setRetention] = React.useState("7")
  const [creating, setCreating] = React.useState(false)

  const [deletePolicyTarget, setDeletePolicyTarget] =
    React.useState<BackupPolicyRecord | null>(null)
  const restoreTarget = canManage
    ? runs.find(
        (run) => run.id === search.get("restore") && run.status === "succeeded"
      )
    : undefined
  const [restoring, setRestoring] = React.useState(false)
  const restoreRequest = React.useRef(false)

  const serviceById = React.useMemo(
    () => new Map(services.map((s) => [s.id, s])),
    [services]
  )

  const loadData = React.useCallback(async () => {
    try {
      const [polRes, runRes] = await Promise.all([
        fetch("/api/upberth/backups/policies", { cache: "no-store" }),
        fetch("/api/upberth/backups/runs", { cache: "no-store" }),
      ])
      if (!polRes.ok || !runRes.ok) {
        setDataStatus((prev) => (prev === "ready" ? prev : "error"))
        return
      }
      const [p, r] = await Promise.all([
        polRes.json() as Promise<{ policies?: BackupPolicyRecord[] }>,
        runRes.json() as Promise<{ runs?: BackupRunRecord[] }>,
      ])
      setPolicies(Array.isArray(p?.policies) ? p.policies : [])
      setRuns(Array.isArray(r?.runs) ? r.runs : [])
      setDataStatus("ready")
    } catch {
      setDataStatus((prev) => (prev === "ready" ? prev : "error"))
    }
  }, [])

  React.useEffect(() => {
    let active = true
    let inFlight = false
    const tick = async () => {
      if (!active || inFlight || document.hidden) return
      inFlight = true
      try {
        await loadData()
      } finally {
        inFlight = false
      }
    }
    void tick()
    const timer = window.setInterval(() => {
      void tick()
    }, 5_000)
    return () => {
      active = false
      window.clearInterval(timer)
    }
  }, [loadData])

  function openCreateModal() {
    if (!canManage) return
    setServiceId((prev) =>
      services.some((service) => service.id === prev)
        ? prev
        : (services[0]?.id ?? "")
    )
    setName("")
    setCreateOpen(true)
  }

  async function createPolicy(e: React.FormEvent) {
    e.preventDefault()
    if (!canManage) return
    setCreating(true)
    try {
      const res = await fetch("/api/upberth/backups/policies", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          service_id: serviceId,
          name: name.trim(),
          s3_bucket: bucket.trim(),
          s3_prefix: prefix.trim() || null,
          s3_endpoint: endpoint.trim() || null,
          s3_region: s3Region.trim() || null,
          s3_access_key: s3AccessKey.trim() || null,
          s3_secret_key: s3SecretKey.trim() || null,
          schedule_cron: cron.trim(),
          retention_count: Number(retention) || 7,
        }),
      })
      if (res.ok) {
        setCreateOpen(false)
        setName("")
        setS3AccessKey("")
        setS3SecretKey("")
        toast.add({ type: "success", title: "Backup policy created" })
        await loadData()
      } else {
        const data = (await res.json().catch(() => ({}))) as { error?: string }
        toast.add({
          type: "error",
          title: "Failed to create backup policy",
          description: data.error,
        })
      }
    } finally {
      setCreating(false)
    }
  }

  async function deletePolicy() {
    if (!deletePolicyTarget) return
    const res = await fetch(
      `/api/upberth/backups/policies/${deletePolicyTarget.id}`,
      { method: "DELETE" }
    )
    if (res.ok) {
      const deletedName = deletePolicyTarget.name
      setDeletePolicyTarget(null)
      toast.add({
        type: "success",
        title: "Backup policy deleted",
        description: deletedName,
      })
      await loadData()
    } else {
      toast.add({ type: "error", title: "Failed to delete backup policy" })
    }
  }

  async function runNow(policyId: string) {
    if (!canManage) return
    const res = await fetch(`/api/upberth/backups/policies/${policyId}/run`, {
      method: "POST",
    })
    if (res.ok) {
      toast.add({
        type: "success",
        title: "Backup run dispatched",
        description: "Sent to target node.",
      })
      await loadData()
    } else {
      toast.add({ type: "error", title: "Failed to dispatch backup" })
    }
  }

  async function confirmRestore() {
    if (!restoreTarget || restoreRequest.current) return
    const target = restoreTarget
    restoreRequest.current = true
    setRestoring(true)
    try {
      const res = await fetch(
        `/api/upberth/backups/runs/${target.id}/restore`,
        { method: "POST" }
      )
      const data = (await res.json().catch(() => ({}))) as { error?: string }
      if (!res.ok)
        throw new Error(data.error ?? "The restore request was rejected")
      updateView("restore", null)
      toast.add({
        type: "success",
        title: "Restore dispatched",
        description: `Run ${target.id.slice(0, 8)}`,
      })
    } catch (error) {
      toast.add({
        type: "error",
        title: "Restore could not be confirmed",
        description: error instanceof Error ? error.message : undefined,
      })
    } finally {
      restoreRequest.current = false
      setRestoring(false)
    }
  }

  const succeededRuns = runs.filter((r) => r.status === "succeeded").length
  const latestRun = runs[0] ?? null
  const selectedService = serviceById.get(serviceId)
  const cronPreset = BACKUP_PRESET_SET.has(cron.trim()) ? cron.trim() : "custom"
  const cronPresetLabel =
    BACKUP_CRON_PRESETS.find((p) => p.value === cronPreset)?.label ??
    "Custom cron"

  return (
    <div className="flex flex-1 flex-col gap-6">
      <PageHeader
        title="Backups"
        description="Schedules and restore history for managed services."
        actions={
          canManage &&
          policies.length > 0 && (
            <Button
              disabled={servicesStatus !== "ready" || services.length === 0}
              onClick={openCreateModal}
            >
              <PlusIcon data-icon="inline-start" />
              New Policy
            </Button>
          )
        }
      />

      {servicesStatus === "error" ? (
        <Alert variant="destructive">
          <AlertTitle>Unable to load managed services</AlertTitle>
          <AlertDescription>
            Backup policies need a target service.
          </AlertDescription>
          <AlertAction>
            <Button
              size="sm"
              variant="outline"
              disabled={refreshing}
              onClick={onRetryServices}
            >
              {refreshing && <Spinner data-icon="inline-start" />}
              Retry loading services
            </Button>
          </AlertAction>
        </Alert>
      ) : servicesStatus === "ready" && services.length === 0 ? (
        <Alert>
          <AlertTitle>Managed service required</AlertTitle>
          <AlertDescription>
            A managed service is required to create a backup policy.
          </AlertDescription>
        </Alert>
      ) : null}

      {/* 3-column summary cards */}
      {dataStatus === "loading" ? (
        <KpiStripSkeleton count={3} />
      ) : (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
          <Card size="sm">
            <CardHeader>
              <CardDescription>Backup Policies</CardDescription>
              <CardAction>
                <HardDriveIcon className="size-4 text-muted-foreground" />
              </CardAction>
            </CardHeader>
            <CardContent className="gap-0.5">
              <span className="text-xl font-semibold tabular-nums">
                {policies.length}
              </span>
              {servicesStatus === "ready" && (
                <span className="font-mono text-xs text-muted-foreground tabular-nums">
                  across {services.length} service
                  {services.length === 1 ? "" : "s"}
                </span>
              )}
            </CardContent>
          </Card>

          <Card size="sm">
            <CardHeader>
              <CardDescription>Backup Runs</CardDescription>
              <CardAction>
                <HistoryIcon className="size-4 text-muted-foreground" />
              </CardAction>
            </CardHeader>
            <CardContent className="gap-0.5">
              <span className="text-xl font-semibold tabular-nums">
                {runs.length}
              </span>
              <span className="text-xs text-muted-foreground tabular-nums">
                {succeededRuns} succeeded
              </span>
            </CardContent>
          </Card>

          <Card size="sm">
            <CardHeader>
              <CardDescription>Last Backup</CardDescription>
              <CardAction>
                <ClockIcon className="size-4 text-muted-foreground" />
              </CardAction>
            </CardHeader>
            <CardContent className="gap-1.5">
              <div>
                <StatusIndicator
                  status={latestRun?.status ?? "idle"}
                  label={latestRun?.status ?? "Never run"}
                />
              </div>
              <span className="text-xs text-muted-foreground tabular-nums">
                {latestRun
                  ? formatShortTime(latestRun.started_at ?? null)
                  : "No backups scheduled"}
              </span>
            </CardContent>
          </Card>
        </div>
      )}

      <Tabs
        value={activeTab}
        onValueChange={(tab) =>
          updateView("tab", tab === "history" ? "history" : null)
        }
        className="flex flex-1 flex-col gap-5"
      >
        <div className="border-b">
          <TabsList variant="line" className="h-auto flex-wrap">
            <TabsTrigger value="policies">Policies</TabsTrigger>
            <TabsTrigger value="history">History</TabsTrigger>
          </TabsList>
        </div>

        <TabsContent value="policies" className="flex flex-1 flex-col">
          {dataStatus === "loading" ? (
            <TableCardSkeleton
              headers={[
                "Policy",
                "Service",
                "Schedule",
                "Destination",
                "Retention",
                "",
              ]}
              columns={["text", "text", "mono", "mono", "short", "action"]}
              rows={3}
              label="Loading backup policies…"
            />
          ) : dataStatus === "error" ? (
            <Empty className="min-h-80 border md:max-h-[600px]">
              <EmptyHeader>
                <EmptyTitle>Unable to load backup policies</EmptyTitle>
              </EmptyHeader>
              <EmptyContent>
                <Button variant="outline" onClick={() => void loadData()}>
                  Retry
                </Button>
              </EmptyContent>
            </Empty>
          ) : policies.length === 0 ? (
            <Empty className="min-h-80 border md:max-h-[600px]">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <HardDriveIcon />
                </EmptyMedia>
                <EmptyTitle>No backup policies yet</EmptyTitle>
                <EmptyDescription>
                  {servicesStatus !== "ready"
                    ? "Choose a managed service once the service list is available."
                    : services.length === 0
                      ? "Provision a managed service first, then attach an S3 backup schedule."
                      : "Schedule automated encrypted dumps to S3-compatible storage."}
                </EmptyDescription>
              </EmptyHeader>
              <EmptyContent>
                {servicesStatus !== "ready" ? null : services.length === 0 ? (
                  <Button variant="outline" render={<Link href="/services" />}>
                    <DatabaseIcon data-icon="inline-start" />
                    Provision a service
                  </Button>
                ) : (
                  <Button disabled={!canManage} onClick={openCreateModal}>
                    <PlusIcon data-icon="inline-start" />
                    New Policy
                  </Button>
                )}
              </EmptyContent>
            </Empty>
          ) : (
            <Card>
              <CardContent>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Policy</TableHead>
                      <TableHead>Service</TableHead>
                      <TableHead>Schedule</TableHead>
                      <TableHead>Destination</TableHead>
                      <TableHead>Retention</TableHead>
                      <TableHead className="w-28" />
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {policies.map((p) => {
                      const svc = serviceById.get(p.service_id)
                      return (
                        <TableRow key={p.id}>
                          <TableCell className="font-medium">
                            {p.name}
                          </TableCell>
                          <TableCell>
                            {svc ? (
                              <Link
                                href={`/services/${svc.id}`}
                                className="hover:underline"
                              >
                                {svc.name}
                              </Link>
                            ) : (
                              <span className="font-mono text-xs text-muted-foreground">
                                {p.service_id.slice(0, 8)}
                              </span>
                            )}
                          </TableCell>
                          <TableCell className="font-mono text-xs text-muted-foreground">
                            {p.schedule_cron}
                          </TableCell>
                          <TableCell className="max-w-xs truncate font-mono text-xs text-muted-foreground">
                            s3://{p.s3_bucket}/{p.s3_prefix}
                          </TableCell>
                          <TableCell className="text-xs text-muted-foreground tabular-nums">
                            {p.retention_count} copies
                          </TableCell>
                          <TableCell className="text-right">
                            <div className="flex items-center justify-end gap-1">
                              <Button
                                size="sm"
                                variant="outline"
                                disabled={!canManage}
                                onClick={() => void runNow(p.id)}
                              >
                                <PlayIcon data-icon="inline-start" />
                                Run
                              </Button>
                              <Button
                                size="icon-sm"
                                variant="ghost"
                                aria-label={`Delete ${p.name}`}
                                disabled={!canManage}
                                onClick={() => setDeletePolicyTarget(p)}
                              >
                                <Trash2Icon />
                              </Button>
                            </div>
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

        <TabsContent value="history" className="flex flex-1 flex-col">
          {dataStatus === "loading" ? (
            <TableCardSkeleton
              headers={["Service", "Archive", "Size", "Status", "Started", ""]}
              columns={["text", "mono", "short", "status", "mono", "action"]}
              rows={3}
              label="Loading backup history…"
            />
          ) : dataStatus === "error" ? (
            <Empty className="min-h-80 border md:max-h-[600px]">
              <EmptyHeader>
                <EmptyTitle>Unable to load backup history</EmptyTitle>
              </EmptyHeader>
              <EmptyContent>
                <Button variant="outline" onClick={() => void loadData()}>
                  Retry
                </Button>
              </EmptyContent>
            </Empty>
          ) : runs.length === 0 ? (
            <Empty className="min-h-80 border md:max-h-[600px]">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <HistoryIcon />
                </EmptyMedia>
                <EmptyTitle>No backup runs yet</EmptyTitle>
                <EmptyDescription>
                  Trigger a backup from a policy to create a restorable archive.
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <Card>
              <CardContent>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Service</TableHead>
                      <TableHead>Archive</TableHead>
                      <TableHead>Size</TableHead>
                      <TableHead>Status</TableHead>
                      <TableHead>Started</TableHead>
                      <TableHead className="w-24" />
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {runs.map((r) => {
                      const svc = serviceById.get(r.service_id)
                      return (
                        <TableRow key={r.id}>
                          <TableCell className="font-medium">
                            {svc ? (
                              <Link
                                href={`/services/${svc.id}`}
                                className="hover:underline"
                              >
                                {svc.name}
                              </Link>
                            ) : (
                              <span className="font-mono text-xs text-muted-foreground">
                                {r.service_id.slice(0, 8)}
                              </span>
                            )}
                          </TableCell>
                          <TableCell className="max-w-xs truncate font-mono text-xs text-muted-foreground">
                            {r.object_key}
                          </TableCell>
                          <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                            {formatBytes(r.size_bytes)}
                          </TableCell>
                          <TableCell>
                            <StatusIndicator status={r.status} />
                          </TableCell>
                          <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                            {formatShortTime(r.started_at)}
                          </TableCell>
                          <TableCell className="text-right">
                            <Button
                              size="sm"
                              variant="outline"
                              disabled={!canManage || r.status !== "succeeded"}
                              onClick={() => updateView("restore", r.id)}
                            >
                              <RotateCcwIcon data-icon="inline-start" />
                              Restore
                            </Button>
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
      </Tabs>

      {/* Create Policy Modal */}
      <Dialog open={createOpen} onOpenChange={setCreateOpen}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>New S3 Backup Policy</DialogTitle>
            <DialogDescription>
              Schedule automated encrypted database dumps to S3-compatible
              storage.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={createPolicy} className="flex flex-col gap-4">
            <FieldGroup>
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Field>
                  <FieldLabel>Managed Service</FieldLabel>
                  <Select
                    value={serviceId}
                    onValueChange={(v) => setServiceId(v ?? "")}
                  >
                    <SelectTrigger className="w-full">
                      <SelectValue>
                        {selectedService
                          ? `${selectedService.name} (${selectedService.kind})`
                          : "Select service"}
                      </SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        {services.map((s) => (
                          <SelectItem key={s.id} value={s.id}>
                            {s.name} ({s.kind})
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </Field>

                <Field>
                  <FieldLabel htmlFor="bp-name">Policy Name</FieldLabel>
                  <Input
                    id="bp-name"
                    required
                    placeholder="Nightly Postgres"
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                  />
                </Field>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                <Field>
                  <FieldLabel>Frequency</FieldLabel>
                  <Select
                    value={cronPreset}
                    onValueChange={(v) => {
                      if (v && v !== "custom") setCron(v)
                    }}
                  >
                    <SelectTrigger className="w-full">
                      <SelectValue>{cronPresetLabel}</SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        {BACKUP_CRON_PRESETS.map((p) => (
                          <SelectItem key={p.value} value={p.value}>
                            {p.label}
                          </SelectItem>
                        ))}
                        <SelectItem value="custom">Custom cron</SelectItem>
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </Field>

                <Field>
                  <FieldLabel htmlFor="bp-cron">Cron (UTC)</FieldLabel>
                  <Input
                    id="bp-cron"
                    required
                    className="font-mono"
                    value={cron}
                    onChange={(e) => setCron(e.target.value)}
                  />
                </Field>

                <Field>
                  <FieldLabel htmlFor="bp-ret">Retention</FieldLabel>
                  <Input
                    id="bp-ret"
                    type="number"
                    min={1}
                    max={365}
                    className="font-mono tabular-nums"
                    value={retention}
                    onChange={(e) => setRetention(e.target.value)}
                  />
                </Field>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="bp-bucket">S3 Bucket</FieldLabel>
                  <Input
                    id="bp-bucket"
                    required
                    placeholder="upberth-backups"
                    className="font-mono"
                    value={bucket}
                    onChange={(e) => setBucket(e.target.value)}
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="bp-endpoint">
                    S3 Endpoint (optional)
                  </FieldLabel>
                  <Input
                    id="bp-endpoint"
                    placeholder="http://127.0.0.1:18333"
                    className="font-mono"
                    value={endpoint}
                    onChange={(e) => setEndpoint(e.target.value)}
                  />
                </Field>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="bp-prefix">S3 Prefix</FieldLabel>
                  <Input
                    id="bp-prefix"
                    placeholder="upberth-backups/"
                    className="font-mono"
                    value={prefix}
                    onChange={(e) => setPrefix(e.target.value)}
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="bp-region">S3 Region</FieldLabel>
                  <Input
                    id="bp-region"
                    placeholder="us-east-1"
                    className="font-mono"
                    value={s3Region}
                    onChange={(e) => setS3Region(e.target.value)}
                  />
                </Field>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="bp-ak">
                    S3 Access Key ID (optional)
                  </FieldLabel>
                  <Input
                    id="bp-ak"
                    placeholder="AKIA..."
                    className="font-mono"
                    autoComplete="off"
                    value={s3AccessKey}
                    onChange={(e) => setS3AccessKey(e.target.value)}
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="bp-sk">
                    S3 Secret Access Key (optional)
                  </FieldLabel>
                  <Input
                    id="bp-sk"
                    type="password"
                    placeholder="••••••••"
                    className="font-mono"
                    autoComplete="new-password"
                    value={s3SecretKey}
                    onChange={(e) => setS3SecretKey(e.target.value)}
                  />
                </Field>
              </div>
            </FieldGroup>

            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => setCreateOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={creating || !serviceId}>
                {creating ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <PlusIcon data-icon="inline-start" />
                )}
                {creating ? "Saving…" : "Save Policy"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* Delete Policy Confirmation */}
      <AlertDialog
        open={Boolean(deletePolicyTarget)}
        onOpenChange={(open) => {
          if (!open) setDeletePolicyTarget(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Delete policy &ldquo;{deletePolicyTarget?.name}&rdquo;?
            </AlertDialogTitle>
            <AlertDialogDescription>
              Scheduled backups for this policy will stop. Previously stored
              archives in S3 will not be removed.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => void deletePolicy()}
            >
              Delete Policy
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      {/* Restore Confirmation */}
      <AlertDialog
        open={Boolean(restoreTarget)}
        onOpenChange={(open) => {
          if (!open && !restoreRequest.current) updateView("restore", null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Restore from backup archive?</AlertDialogTitle>
            <AlertDialogDescription>
              This operation may overwrite existing data for the target service.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {restoreTarget && (
            <dl className="grid grid-cols-[max-content_1fr] gap-2 text-sm [&_dd]:min-w-0 [&_dd]:break-words [&_dt]:text-muted-foreground">
              <dt>Service</dt>
              <dd className="font-medium">
                {serviceById.get(restoreTarget.service_id)?.name ??
                  restoreTarget.service_id}
              </dd>
              <dt>Archive</dt>
              <dd className="font-mono text-xs">{restoreTarget.object_key}</dd>
              <dt>Backup started</dt>
              <dd>{formatShortTime(restoreTarget.started_at)}</dd>
            </dl>
          )}
          <AlertDialogFooter>
            <AlertDialogCancel disabled={restoring}>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={restoring}
              onClick={(event) => {
                event.preventDefault()
                void confirmRestore()
              }}
            >
              {restoring ? "Dispatching restore" : "Restore Now"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

export function ObservabilityPanel({
  nodes,
  alerts = false,
}: {
  nodes: NodeSnapshot[]
  alerts?: boolean
}) {
  const search = useSearchParams()
  const tab = search.get("tab") ?? ""
  const allowedTabs = alerts
    ? ["active", "resolved", "rules", "events", "channels"]
    : ["metrics", "uptime"]
  const activeTab = allowedTabs.includes(tab)
    ? tab
    : alerts
      ? "active"
      : "metrics"
  const selectedNodeId = search.get("node")
  const metricLimit = search.get("samples") === "120" ? 120 : 30
  function setView(key: string, value: string) {
    const url = new URL(window.location.href)
    if (value) url.searchParams.set(key, value)
    else url.searchParams.delete(key)
    window.history.pushState(null, "", url)
  }
  const setActiveTab = (value: string) => setView("tab", value)

  const [samples, setSamples] = React.useState<MetricSampleRecord[]>([])
  const [metricsStatus, setMetricsStatus] = React.useState<
    "loading" | "ready" | "error"
  >("loading")
  const [rules, setRules] = React.useState<AlertRuleRecord[]>([])
  const [events, setEvents] = React.useState<AlertEventRecord[]>([])
  const [alertStatus, setAlertStatus] = React.useState<
    "loading" | "ready" | "error"
  >("loading")
  const [channels, setChannels] = React.useState<NotificationChannelPublic[]>(
    []
  )
  const [channelsStatus, setChannelsStatus] = React.useState<
    "loading" | "ready" | "error"
  >("loading")
  const [refreshing, setRefreshing] = React.useState(false)

  const [ruleModalOpen, setRuleModalOpen] = React.useState(false)
  const [ruleName, setRuleName] = React.useState("")
  const [ruleMetric, setRuleMetric] = React.useState("cpu_percent")
  const [ruleThreshold, setRuleThreshold] = React.useState("85")
  const [savingRule, setSavingRule] = React.useState(false)

  const [channelModalOpen, setChannelModalOpen] = React.useState(false)
  const [chName, setChName] = React.useState("")
  const [chKind, setChKind] = React.useState("discord")
  const [chUrl, setChUrl] = React.useState("")
  const [chSecret, setChSecret] = React.useState("")
  const [savingChannel, setSavingChannel] = React.useState(false)

  const [deleteRuleTarget, setDeleteRuleTarget] =
    React.useState<AlertRuleRecord | null>(null)
  const [deleteChannelTarget, setDeleteChannelTarget] =
    React.useState<NotificationChannelPublic | null>(null)

  const effectiveNodeId =
    selectedNodeId && nodes.some((n) => n.node_id === selectedNodeId)
      ? selectedNodeId
      : (nodes[0]?.node_id ?? "")

  const selectedNode = nodes.find((n) => n.node_id === effectiveNodeId) ?? null

  const [loadedMetricsScope, setLoadedMetricsScope] = React.useState("")
  const metricsScope = `${effectiveNodeId}:${metricLimit}`
  const effectiveMetricsStatus = !effectiveNodeId
    ? "ready"
    : loadedMetricsScope === metricsScope
      ? metricsStatus
      : "loading"
  const requestVersion = React.useRef(0)

  const loadData = React.useCallback(
    async (manual = false) => {
      const version = ++requestVersion.current
      if (manual) setRefreshing(true)
      try {
        if (alerts) {
          const [ruleResult, eventResult, channelResult] =
            await Promise.allSettled([
              fetch("/api/upberth/alerts/rules", { cache: "no-store" }),
              fetch("/api/upberth/alerts/events", { cache: "no-store" }),
              fetch("/api/upberth/notifications/channels", {
                cache: "no-store",
              }),
            ])
          if (version !== requestVersion.current) return
          const ruleRes =
            ruleResult.status === "fulfilled" ? ruleResult.value : null
          const evRes =
            eventResult.status === "fulfilled" ? eventResult.value : null
          const chRes =
            channelResult.status === "fulfilled" ? channelResult.value : null
          try {
            if (!ruleRes?.ok || !evRes?.ok)
              throw new Error("Unable to load alerts")
            const [ruleData, eventData] = await Promise.all([
              ruleRes.json() as Promise<{ rules?: AlertRuleRecord[] }>,
              evRes.json() as Promise<{ events?: AlertEventRecord[] }>,
            ])
            setRules(Array.isArray(ruleData?.rules) ? ruleData.rules : [])
            setEvents(Array.isArray(eventData?.events) ? eventData.events : [])
            setAlertStatus("ready")
          } catch {
            setAlertStatus((prev) => (prev === "ready" ? prev : "error"))
          }
          if (chRes?.ok) {
            const chData = (await chRes.json()) as {
              channels?: NotificationChannelPublic[]
            }
            setChannels(Array.isArray(chData?.channels) ? chData.channels : [])
            setChannelsStatus("ready")
          } else {
            setChannelsStatus((prev) => (prev === "ready" ? prev : "error"))
          }
          return
        }

        if (!effectiveNodeId) {
          setMetricsStatus("ready")
          return
        }
        const metRes = await fetch(
          `/api/upberth/nodes/${effectiveNodeId}/metrics?limit=${metricLimit}`,
          { cache: "no-store" }
        ).catch(() => null)
        if (version !== requestVersion.current) return
        if (metRes?.ok) {
          const metData = (await metRes.json()) as {
            samples?: MetricSampleRecord[]
          }
          setSamples(Array.isArray(metData?.samples) ? metData.samples : [])
          setLoadedMetricsScope(metricsScope)
          setMetricsStatus("ready")
        } else {
          setLoadedMetricsScope(metricsScope)
          setMetricsStatus("error")
        }
      } finally {
        if (manual) setRefreshing(false)
      }
    },
    [alerts, effectiveNodeId, metricLimit, metricsScope]
  )

  React.useEffect(() => {
    let active = true
    let inFlight = false
    const tick = async () => {
      if (!active || inFlight || document.hidden) return
      inFlight = true
      try {
        await loadData()
      } finally {
        inFlight = false
      }
    }
    void tick()
    const timer = window.setInterval(() => {
      void tick()
    }, 5_000)
    return () => {
      active = false
      window.clearInterval(timer)
    }
  }, [loadData])

  async function addRule(e: React.FormEvent) {
    e.preventDefault()
    setSavingRule(true)
    try {
      const res = await fetch("/api/upberth/alerts/rules", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: ruleName.trim(),
          metric: ruleMetric,
          threshold: Number(ruleThreshold) || 85,
        }),
      })
      if (res.ok) {
        setRuleModalOpen(false)
        setRuleName("")
        toast.add({ type: "success", title: "Alert rule created" })
        await loadData()
      } else {
        toast.add({ type: "error", title: "Failed to create alert rule" })
      }
    } finally {
      setSavingRule(false)
    }
  }

  async function confirmDeleteRule() {
    if (!deleteRuleTarget) return
    const target = deleteRuleTarget
    setDeleteRuleTarget(null)
    const res = await fetch(`/api/upberth/alerts/rules/${target.id}`, {
      method: "DELETE",
    })
    if (res.ok) {
      toast.add({
        type: "success",
        title: "Alert rule deleted",
        description: target.name,
      })
      await loadData()
    } else {
      toast.add({ type: "error", title: "Failed to delete alert rule" })
    }
  }

  async function addChannel(e: React.FormEvent) {
    e.preventDefault()
    setSavingChannel(true)
    try {
      const res = await fetch("/api/upberth/notifications/channels", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: chName.trim(),
          kind: chKind,
          target_url: chUrl.trim(),
          signing_secret: chSecret.trim() || null,
        }),
      })
      if (res.ok) {
        setChannelModalOpen(false)
        setChName("")
        setChUrl("")
        setChSecret("")
        toast.add({ type: "success", title: "Notification channel added" })
        await loadData()
      } else {
        toast.add({ type: "error", title: "Failed to add channel" })
      }
    } finally {
      setSavingChannel(false)
    }
  }

  async function confirmDeleteChannel() {
    if (!deleteChannelTarget) return
    const target = deleteChannelTarget
    setDeleteChannelTarget(null)
    const res = await fetch(
      `/api/upberth/notifications/channels/${target.id}`,
      { method: "DELETE" }
    )
    if (res.ok) {
      toast.add({
        type: "success",
        title: "Channel removed",
        description: target.name,
      })
      await loadData()
    } else {
      toast.add({ type: "error", title: "Failed to remove channel" })
    }
  }

  async function sendTest(channelId: string) {
    const res = await fetch(
      `/api/upberth/notifications/channels/${channelId}/test`,
      { method: "POST" }
    )
    const data = (await res.json().catch(() => ({}))) as { error?: string }
    if (res.ok) {
      toast.add({ type: "success", title: "Test notification sent" })
    } else {
      toast.add({
        type: "error",
        title: "Test delivery failed",
        description: data.error,
      })
    }
  }

  const headerActions = alerts ? (
    <>
      {activeTab === "rules" && (
        <Button onClick={() => setRuleModalOpen(true)}>
          <PlusIcon data-icon="inline-start" />
          New Rule
        </Button>
      )}
      {activeTab === "channels" && (
        <Button onClick={() => setChannelModalOpen(true)}>
          <PlusIcon data-icon="inline-start" />
          Add Channel
        </Button>
      )}
    </>
  ) : activeTab === "metrics" && nodes.length > 0 ? (
    <>
      <Select
        value={effectiveNodeId}
        onValueChange={(v) => setView("node", v ?? "")}
      >
        <SelectTrigger size="sm" className="w-44">
          <SelectValue>{selectedNode?.node_name ?? "Select node"}</SelectValue>
        </SelectTrigger>
        <SelectContent>
          <SelectGroup>
            {nodes.map((n) => (
              <SelectItem key={n.node_id} value={n.node_id}>
                {n.node_name}
              </SelectItem>
            ))}
          </SelectGroup>
        </SelectContent>
      </Select>
      <Select
        value={String(metricLimit)}
        onValueChange={(value) => setView("samples", value ?? "30")}
      >
        <SelectTrigger aria-label="Metric samples" size="sm">
          <SelectValue>{metricLimit} samples</SelectValue>
        </SelectTrigger>
        <SelectContent>
          <SelectGroup>
            <SelectItem value="30">30 samples</SelectItem>
            <SelectItem value="120">120 samples</SelectItem>
          </SelectGroup>
        </SelectContent>
      </Select>
      <Button
        size="sm"
        variant="outline"
        disabled={refreshing}
        onClick={() => void loadData(true)}
      >
        {refreshing ? (
          <Spinner data-icon="inline-start" />
        ) : (
          <RefreshCwIcon data-icon="inline-start" />
        )}
        Refresh
      </Button>
    </>
  ) : null

  return (
    <div className="flex flex-1 flex-col gap-6">
      <PageHeader
        title={alerts ? "Alerts" : "Observability"}
        description={
          alerts
            ? "Active incidents, threshold rules, event history, and notification channels."
            : "Real-time host telemetry and HTTP uptime monitoring."
        }
        actions={headerActions}
      />

      <Tabs
        value={activeTab}
        onValueChange={(v) => setActiveTab(String(v))}
        className="flex flex-1 flex-col gap-5"
      >
        <div className="border-b">
          <TabsList variant="line" className="h-auto flex-wrap">
            {alerts ? (
              <>
                <TabsTrigger value="active">Active</TabsTrigger>
                <TabsTrigger value="resolved">Resolved</TabsTrigger>
                <TabsTrigger value="rules">Rules</TabsTrigger>
                <TabsTrigger value="events">Events</TabsTrigger>
                <TabsTrigger value="channels">Channels</TabsTrigger>
              </>
            ) : (
              <>
                <TabsTrigger value="metrics">Metrics</TabsTrigger>
                <TabsTrigger value="uptime">Uptime</TabsTrigger>
              </>
            )}
          </TabsList>
        </div>

        {alerts ? (
          <>
            <TabsContent value="active" className="flex flex-1 flex-col">
              <AlertIncidentsPanel key="active" nodes={nodes} view="active" />
            </TabsContent>

            <TabsContent value="resolved" className="flex flex-1 flex-col">
              <AlertIncidentsPanel
                key="resolved"
                nodes={nodes}
                view="resolved"
              />
            </TabsContent>

            <TabsContent value="rules" className="flex flex-1 flex-col">
              {alertStatus === "loading" ? (
                <TableCardSkeleton
                  headers={["Rule", "Metric", "Condition", "Status", ""]}
                  columns={["text", "badge", "mono", "status", "action"]}
                  rows={3}
                  label="Loading alert rules…"
                />
              ) : alertStatus === "error" ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyTitle>Unable to load alert rules</EmptyTitle>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      variant="outline"
                      onClick={() => void loadData(true)}
                    >
                      Retry
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : rules.length === 0 ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <ShieldAlertIcon />
                    </EmptyMedia>
                    <EmptyTitle>No alert rules configured</EmptyTitle>
                    <EmptyDescription>
                      Trigger alerts automatically when node CPU or memory
                      crosses a threshold.
                    </EmptyDescription>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      variant="outline"
                      onClick={() => setRuleModalOpen(true)}
                    >
                      <PlusIcon data-icon="inline-start" />
                      New Rule
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : (
                <Card>
                  <CardContent>
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Rule</TableHead>
                          <TableHead>Metric</TableHead>
                          <TableHead>Condition</TableHead>
                          <TableHead>Status</TableHead>
                          <TableHead className="w-12" />
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {rules.map((r) => (
                          <TableRow key={r.id}>
                            <TableCell className="font-medium">
                              {r.name}
                            </TableCell>
                            <TableCell>
                              <Badge variant="outline">
                                {METRIC_LABELS[r.metric] ?? r.metric}
                              </Badge>
                            </TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                              &ge; {r.threshold}
                              {r.metric === "temperature_celsius" ? "°C" : "%"}
                            </TableCell>
                            <TableCell>
                              <StatusIndicator
                                status={r.enabled ? "active" : "offline"}
                                label={r.enabled ? "Enabled" : "Disabled"}
                              />
                            </TableCell>
                            <TableCell className="text-right">
                              <Button
                                size="icon-sm"
                                variant="ghost"
                                aria-label={`Delete ${r.name}`}
                                onClick={() => setDeleteRuleTarget(r)}
                              >
                                <Trash2Icon />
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

            <TabsContent value="events" className="flex flex-1 flex-col">
              {alertStatus === "loading" ? (
                <TableCardSkeleton
                  headers={["Time", "Node", "Metric", "Reading", "Message"]}
                  columns={["mono", "text", "badge", "mono", "text"]}
                  rows={3}
                  label="Loading alert events…"
                />
              ) : alertStatus === "error" ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyTitle>Unable to load alert events</EmptyTitle>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      variant="outline"
                      onClick={() => void loadData(true)}
                    >
                      Retry
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : events.length === 0 ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <AlertTriangleIcon />
                    </EmptyMedia>
                    <EmptyTitle>No alert events triggered</EmptyTitle>
                    <EmptyDescription>
                      {rules.length === 0
                        ? "Set up an alert rule to start monitoring thresholds."
                        : "Events appear here when an alert rule triggers."}
                    </EmptyDescription>
                  </EmptyHeader>
                  {rules.length === 0 && (
                    <EmptyContent>
                      <Button
                        variant="outline"
                        onClick={() => setActiveTab("rules")}
                      >
                        Go to Rules
                      </Button>
                    </EmptyContent>
                  )}
                </Empty>
              ) : (
                <Card>
                  <CardContent>
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Time</TableHead>
                          <TableHead>Node</TableHead>
                          <TableHead>Metric</TableHead>
                          <TableHead>Reading</TableHead>
                          <TableHead>Message</TableHead>
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {events.map((ev) => (
                          <TableRow key={ev.id}>
                            <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                              {formatShortTime(ev.created_at)}
                            </TableCell>
                            <TableCell className="font-medium">
                              <Link
                                href={`/alerts/${ev.id}`}
                                className="hover:underline"
                              >
                                {ev.node_name}
                              </Link>
                            </TableCell>
                            <TableCell>
                              <Badge variant="outline">
                                {METRIC_LABELS[ev.metric] ?? ev.metric}
                              </Badge>
                            </TableCell>
                            <TableCell className="font-mono text-xs text-destructive tabular-nums">
                              {ev.value.toFixed(1)}
                              {ev.metric === "temperature_celsius"
                                ? "°C"
                                : "%"}{" "}
                              / {ev.threshold}
                              {ev.metric === "temperature_celsius" ? "°C" : "%"}
                            </TableCell>
                            <TableCell className="max-w-md truncate text-xs text-muted-foreground">
                              {ev.message}
                            </TableCell>
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  </CardContent>
                </Card>
              )}
            </TabsContent>

            <TabsContent value="channels" className="flex flex-1 flex-col">
              {channelsStatus === "loading" ? (
                <TableCardSkeleton
                  headers={["Channel", "Type", "Signing", "Status", ""]}
                  columns={["text", "badge", "mono", "status", "action"]}
                  rows={3}
                  label="Loading notification channels…"
                />
              ) : channelsStatus === "error" ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyTitle>
                      Unable to load notification channels
                    </EmptyTitle>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      variant="outline"
                      onClick={() => void loadData(true)}
                    >
                      Retry
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : channels.length === 0 ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <WebhookIcon />
                    </EmptyMedia>
                    <EmptyTitle>No notification channels yet</EmptyTitle>
                    <EmptyDescription>
                      Connect Discord, Slack, or a signed webhook to receive
                      alert deliveries.
                    </EmptyDescription>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      variant="outline"
                      onClick={() => setChannelModalOpen(true)}
                    >
                      <PlusIcon data-icon="inline-start" />
                      Add Channel
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : (
                <Card>
                  <CardContent>
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Channel</TableHead>
                          <TableHead>Type</TableHead>
                          <TableHead>Signing</TableHead>
                          <TableHead>Status</TableHead>
                          <TableHead className="w-28" />
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {channels.map((ch) => (
                          <TableRow key={ch.id}>
                            <TableCell className="font-medium">
                              {ch.name}
                            </TableCell>
                            <TableCell>
                              <Badge variant="outline">
                                {CHANNEL_LABELS[ch.kind] ?? ch.kind}
                              </Badge>
                            </TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground">
                              {ch.has_signing_secret ? "HMAC-SHA256" : "None"}
                            </TableCell>
                            <TableCell>
                              <StatusIndicator
                                status={ch.enabled ? "active" : "offline"}
                                label={ch.enabled ? "Enabled" : "Disabled"}
                              />
                            </TableCell>
                            <TableCell className="text-right">
                              <div className="flex items-center justify-end gap-1">
                                <Button
                                  size="sm"
                                  variant="outline"
                                  onClick={() => void sendTest(ch.id)}
                                >
                                  <SendIcon data-icon="inline-start" />
                                  Test
                                </Button>
                                <Button
                                  size="icon-sm"
                                  variant="ghost"
                                  aria-label={`Remove ${ch.name}`}
                                  onClick={() => setDeleteChannelTarget(ch)}
                                >
                                  <Trash2Icon />
                                </Button>
                              </div>
                            </TableCell>
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  </CardContent>
                </Card>
              )}
            </TabsContent>
          </>
        ) : (
          <>
            <TabsContent value="metrics" className="flex flex-1 flex-col">
              {effectiveMetricsStatus === "loading" ? (
                <MetricsGridSkeleton
                  count={6}
                  label="Loading telemetry samples…"
                />
              ) : effectiveMetricsStatus === "error" ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyTitle>Unable to load telemetry samples</EmptyTitle>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      variant="outline"
                      disabled={refreshing}
                      onClick={() => void loadData(true)}
                    >
                      {refreshing && <Spinner data-icon="inline-start" />}
                      Retry
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : samples.length === 0 ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <ActivityIcon />
                    </EmptyMedia>
                    <EmptyTitle>No telemetry samples yet</EmptyTitle>
                    <EmptyDescription>
                      Connect a node agent to collect CPU, Memory, Network,
                      Load, and Disk metrics.
                    </EmptyDescription>
                  </EmptyHeader>
                </Empty>
              ) : (
                <NodeMetricsGrid samples={samples} />
              )}
            </TabsContent>

            <TabsContent value="uptime">
              <UptimeChecksPanel />
            </TabsContent>
          </>
        )}
      </Tabs>

      {/* New Alert Rule Modal */}
      {alerts && (
        <>
          <Dialog open={ruleModalOpen} onOpenChange={setRuleModalOpen}>
            <DialogContent className="sm:max-w-md">
              <DialogHeader>
                <DialogTitle>New Alert Rule</DialogTitle>
                <DialogDescription>
                  Fire an alert event when a node metric exceeds the threshold.
                </DialogDescription>
              </DialogHeader>
              <form onSubmit={addRule} className="flex flex-col gap-4">
                <FieldGroup>
                  <Field>
                    <FieldLabel htmlFor="rule-name">Rule Name</FieldLabel>
                    <Input
                      id="rule-name"
                      required
                      placeholder="High CPU"
                      value={ruleName}
                      onChange={(e) => setRuleName(e.target.value)}
                    />
                  </Field>
                  <div className="grid grid-cols-2 gap-3">
                    <Field>
                      <FieldLabel>Metric</FieldLabel>
                      <Select
                        value={ruleMetric}
                        onValueChange={(v) => setRuleMetric(v ?? "cpu_percent")}
                      >
                        <SelectTrigger className="w-full">
                          <SelectValue>
                            {METRIC_LABELS[ruleMetric] ?? ruleMetric}
                          </SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                          <SelectGroup>
                            <SelectItem value="cpu_percent">CPU %</SelectItem>
                            <SelectItem value="memory_percent">
                              Memory %
                            </SelectItem>
                            <SelectItem value="temperature_celsius">
                              Temperature (°C)
                            </SelectItem>
                          </SelectGroup>
                        </SelectContent>
                      </Select>
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="rule-threshold">
                        Threshold (
                        {ruleMetric === "temperature_celsius" ? "°C" : "%"})
                      </FieldLabel>
                      <Input
                        id="rule-threshold"
                        type="number"
                        min={1}
                        max={ruleMetric === "temperature_celsius" ? 150 : 100}
                        required
                        className="font-mono tabular-nums"
                        value={ruleThreshold}
                        onChange={(e) => setRuleThreshold(e.target.value)}
                      />
                    </Field>
                  </div>
                </FieldGroup>
                <DialogFooter>
                  <Button
                    type="button"
                    variant="outline"
                    onClick={() => setRuleModalOpen(false)}
                  >
                    Cancel
                  </Button>
                  <Button type="submit" disabled={savingRule}>
                    {savingRule ? (
                      <Spinner data-icon="inline-start" />
                    ) : (
                      <PlusIcon data-icon="inline-start" />
                    )}
                    {savingRule ? "Saving…" : "Create Rule"}
                  </Button>
                </DialogFooter>
              </form>
            </DialogContent>
          </Dialog>

          {/* Add Notification Channel Modal */}
          <Dialog open={channelModalOpen} onOpenChange={setChannelModalOpen}>
            <DialogContent className="sm:max-w-lg">
              <DialogHeader>
                <DialogTitle>Add Notification Channel</DialogTitle>
                <DialogDescription>
                  Deliver real-time alerts to Discord, Slack, or a custom
                  webhook.
                </DialogDescription>
              </DialogHeader>
              <form onSubmit={addChannel} className="flex flex-col gap-4">
                <FieldGroup>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="ch-name">Channel Name</FieldLabel>
                      <Input
                        id="ch-name"
                        required
                        placeholder="Ops Alerts"
                        value={chName}
                        onChange={(e) => setChName(e.target.value)}
                      />
                    </Field>
                    <Field>
                      <FieldLabel>Provider</FieldLabel>
                      <Select
                        value={chKind}
                        onValueChange={(v) => setChKind(v ?? "discord")}
                      >
                        <SelectTrigger className="w-full">
                          <SelectValue>
                            {CHANNEL_LABELS[chKind] ?? chKind}
                          </SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                          <SelectGroup>
                            <SelectItem value="discord">Discord</SelectItem>
                            <SelectItem value="slack">Slack</SelectItem>
                            <SelectItem value="webhook">
                              Signed Webhook
                            </SelectItem>
                          </SelectGroup>
                        </SelectContent>
                      </Select>
                    </Field>
                  </div>

                  <Field>
                    <FieldLabel htmlFor="ch-url">Webhook URL</FieldLabel>
                    <Input
                      id="ch-url"
                      type="url"
                      required
                      placeholder="https://discord.com/api/webhooks/..."
                      className="font-mono"
                      value={chUrl}
                      onChange={(e) => setChUrl(e.target.value)}
                    />
                  </Field>

                  <Field>
                    <FieldLabel htmlFor="ch-secret">
                      HMAC Signing Secret (optional)
                    </FieldLabel>
                    <Input
                      id="ch-secret"
                      type="password"
                      placeholder="Used to sign X-Upberth-Signature"
                      className="font-mono"
                      value={chSecret}
                      onChange={(e) => setChSecret(e.target.value)}
                    />
                  </Field>
                </FieldGroup>
                <DialogFooter>
                  <Button
                    type="button"
                    variant="outline"
                    onClick={() => setChannelModalOpen(false)}
                  >
                    Cancel
                  </Button>
                  <Button type="submit" disabled={savingChannel}>
                    {savingChannel ? (
                      <Spinner data-icon="inline-start" />
                    ) : (
                      <PlusIcon data-icon="inline-start" />
                    )}
                    {savingChannel ? "Adding…" : "Add Channel"}
                  </Button>
                </DialogFooter>
              </form>
            </DialogContent>
          </Dialog>

          {/* Delete Rule Confirmation */}
          <AlertDialog
            open={Boolean(deleteRuleTarget)}
            onOpenChange={(open) => {
              if (!open) setDeleteRuleTarget(null)
            }}
          >
            <AlertDialogContent>
              <AlertDialogHeader>
                <AlertDialogTitle>
                  Delete alert rule &ldquo;{deleteRuleTarget?.name}&rdquo;?
                </AlertDialogTitle>
                <AlertDialogDescription>
                  This rule will stop evaluating incoming node metrics.
                </AlertDialogDescription>
              </AlertDialogHeader>
              <AlertDialogFooter>
                <AlertDialogCancel>Cancel</AlertDialogCancel>
                <AlertDialogAction
                  variant="destructive"
                  onClick={() => void confirmDeleteRule()}
                >
                  Delete Rule
                </AlertDialogAction>
              </AlertDialogFooter>
            </AlertDialogContent>
          </AlertDialog>

          {/* Delete Channel Confirmation */}
          <AlertDialog
            open={Boolean(deleteChannelTarget)}
            onOpenChange={(open) => {
              if (!open) setDeleteChannelTarget(null)
            }}
          >
            <AlertDialogContent>
              <AlertDialogHeader>
                <AlertDialogTitle>
                  Remove channel &ldquo;{deleteChannelTarget?.name}&rdquo;?
                </AlertDialogTitle>
                <AlertDialogDescription>
                  Alerts will no longer be delivered to this destination.
                </AlertDialogDescription>
              </AlertDialogHeader>
              <AlertDialogFooter>
                <AlertDialogCancel>Cancel</AlertDialogCancel>
                <AlertDialogAction
                  variant="destructive"
                  onClick={() => void confirmDeleteChannel()}
                >
                  Remove Channel
                </AlertDialogAction>
              </AlertDialogFooter>
            </AlertDialogContent>
          </AlertDialog>
        </>
      )}
    </div>
  )
}
