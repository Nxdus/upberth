"use client"

import * as React from "react"
import Link from "next/link"
import {
  AlertTriangleIcon,
  ArrowUpCircleIcon,
  CheckIcon,
  CopyIcon,
  CpuIcon,
  DownloadIcon,
  ExternalLinkIcon,
  HistoryIcon,
  NetworkIcon,
  RefreshCwIcon,
  ScaleIcon,
  ServerIcon,
  ShieldCheckIcon,
} from "lucide-react"

import { TableCardSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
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
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Empty,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Field, FieldDescription, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Skeleton } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
import { Switch } from "@/components/ui/switch"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { toast } from "@/components/ui/toast"
import type {
  SystemUpdateSettings,
  SystemUpdatesResponse,
} from "@/lib/api-types"

const SIDECAR_COMPOSE_SNIPPET = `  updater:
    image: ghcr.io/nxdus/upberth-updater:latest
    restart: unless-stopped
    depends_on:
      postgres:
        condition: service_healthy
    environment:
      UPBERTH_UPDATER_BIND_ADDR: 0.0.0.0:8090
      UPBERTH_UPDATER_TOKEN: \${UPBERTH_UPDATER_TOKEN}
      UPBERTH_COMPOSE_DIR: /opt/upberth
      UPBERTH_COMPOSE_FILE: docker-compose.yml
      UPBERTH_HEAD_HEALTH_URL: http://server:8080/health
      UPBERTH_BACKUP_DIR: /backups
    volumes:
      - /var/run/docker.sock:/var/run/docker.sock
      - .:/opt/upberth
      - upberth_update_backups:/backups`

function formatRelative(iso?: string | null): string {
  if (!iso) return "Never"
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return date.toLocaleString()
}

function runStatusVariant(
  status: string
): "default" | "secondary" | "destructive" | "outline" {
  switch (status) {
    case "succeeded":
      return "default"
    case "running":
    case "queued":
      return "secondary"
    case "failed":
    case "rolled_back":
      return "destructive"
    default:
      return "outline"
  }
}

export function SystemUpdatesSection({
  license,
  onUpdateAvailableChange,
}: {
  license?: string
  onUpdateAvailableChange?: (hasUpdate: boolean) => void
}) {
  const [data, setData] = React.useState<SystemUpdatesResponse | null>(null)
  const [loading, setLoading] = React.useState(true)
  const [checking, setChecking] = React.useState(false)
  const [savingPolicy, setSavingPolicy] = React.useState(false)
  const [updatingHead, setUpdatingHead] = React.useState(false)
  const [updatingAgents, setUpdatingAgents] = React.useState(false)
  const [updatingNodeId, setUpdatingNodeId] = React.useState<string | null>(null)
  const [confirmHeadOpen, setConfirmHeadOpen] = React.useState(false)
  const [policyDraft, setPolicyDraft] =
    React.useState<SystemUpdateSettings | null>(null)

  const load = React.useCallback(
    async (silent = false) => {
      if (!silent) setLoading(true)
      try {
        const res = await fetch("/api/upberth/system/updates", {
          cache: "no-store",
        })
        if (!res.ok) return
        const payload = (await res.json()) as SystemUpdatesResponse
        setData(payload)
        onUpdateAvailableChange?.(
          Boolean(payload.update_available || payload.outdated_agents > 0)
        )
        if (payload.settings) {
          setPolicyDraft((prev) => prev ?? payload.settings ?? null)
        }
      } finally {
        if (!silent) setLoading(false)
      }
    },
    [onUpdateAvailableChange]
  )

  React.useEffect(() => {
    let active = true
    void (async () => {
      try {
        const res = await fetch("/api/upberth/system/updates", {
          cache: "no-store",
        })
        if (!res.ok || !active) return
        const payload = (await res.json()) as SystemUpdatesResponse
        if (!active) return
        setData(payload)
        onUpdateAvailableChange?.(
          Boolean(payload.update_available || payload.outdated_agents > 0)
        )
        if (payload.settings) {
          setPolicyDraft((prev) => prev ?? payload.settings ?? null)
        }
      } finally {
        if (active) setLoading(false)
      }
    })()
    return () => {
      active = false
    }
  }, [onUpdateAvailableChange])

  // Poll while Head updater sidecar or any run is actively running.
  React.useEffect(() => {
    const busy =
      Boolean(data?.updater?.busy) ||
      Boolean(data?.history?.some((r) => r.status === "running"))
    if (!busy) return
    const id = window.setInterval(() => {
      void load(true)
    }, 3000)
    return () => window.clearInterval(id)
  }, [data, load])

  async function handleCheckNow() {
    setChecking(true)
    try {
      const res = await fetch("/api/upberth/system/updates/check", {
        method: "POST",
      })
      const body = (await res.json().catch(() => ({}))) as {
        error?: string
        latest_version?: string
        update_available?: boolean
      }
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Release check failed",
          description: body.error,
        })
        return
      }
      toast.add({
        type: body.update_available ? "info" : "success",
        title: body.update_available
          ? `Update available: v${body.latest_version}`
          : "You are up to date",
        description: body.latest_version
          ? `Latest release: v${body.latest_version}`
          : undefined,
      })
      await load(true)
    } finally {
      setChecking(false)
    }
  }

  async function handleUpdateHead() {
    if (!data?.latest_version) return
    setConfirmHeadOpen(false)
    setUpdatingHead(true)
    try {
      const res = await fetch("/api/upberth/system/updates/head", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ target_version: data.latest_version }),
      })
      const body = (await res.json().catch(() => ({}))) as { error?: string }
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to start Head update",
          description: body.error,
        })
        return
      }
      toast.add({
        type: "success",
        title: "Head update started",
        description: `Updating to v${data.latest_version} with pre-update backup and health check gate.`,
      })
      await load(true)
    } finally {
      setUpdatingHead(false)
    }
  }

  async function handleUpdateAllAgents() {
    if (!data) return
    setUpdatingAgents(true)
    const targetVersion =
      data.update_available && data.latest_version
        ? data.server_version
        : data.latest_version ?? data.server_version
    try {
      const res = await fetch("/api/upberth/system/updates/agents", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ target_version: targetVersion }),
      })
      const body = (await res.json().catch(() => ({}))) as {
        error?: string
        dispatched?: number
        message?: string
      }
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Rolling agent update failed",
          description: body.error,
        })
        return
      }
      toast.add({
        type: "success",
        title:
          body.dispatched && body.dispatched > 0
            ? `Rolling update dispatched (${body.dispatched} nodes)`
            : "No outdated online agents",
        description: body.message ?? `Target: v${targetVersion}`,
      })
      await load(true)
    } finally {
      setUpdatingAgents(false)
    }
  }

  async function handleUpdateSingleAgent(nodeId: string, nodeName: string) {
    if (!data) return
    setUpdatingNodeId(nodeId)
    const targetVersion = data.server_version
    try {
      const res = await fetch(`/api/upberth/nodes/${nodeId}/update-agent`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ target_version: targetVersion }),
      })
      const body = (await res.json().catch(() => ({}))) as { error?: string }
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Agent update failed",
          description: body.error,
        })
        return
      }
      toast.add({
        type: "success",
        title: "Agent update dispatched",
        description: `${nodeName} -> v${targetVersion}`,
      })
      await load(true)
    } finally {
      setUpdatingNodeId(null)
    }
  }

  async function handleSavePolicy(e: React.FormEvent) {
    e.preventDefault()
    if (!policyDraft) return
    setSavingPolicy(true)
    try {
      const res = await fetch("/api/upberth/system/updates/settings", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(policyDraft),
      })
      const body = (await res.json().catch(() => ({}))) as { error?: string }
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to save update policy",
          description: body.error,
        })
        return
      }
      toast.add({
        type: "success",
        title: "Update policy saved",
      })
      await load(true)
    } finally {
      setSavingPolicy(false)
    }
  }

  async function copySidecarSnippet() {
    try {
      await navigator.clipboard.writeText(SIDECAR_COMPOSE_SNIPPET)
      toast.add({ type: "success", title: "Copied updater compose snippet" })
    } catch {
      toast.add({ type: "error", title: "Clipboard copy failed" })
    }
  }

  const canManage = Boolean(data?.can_manage)
  const updater = data?.updater
  const updaterReady = Boolean(updater?.connected && updater?.compose_file_exists)
  const agents = data?.agents ?? []
  const history = data?.history ?? []

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="font-heading text-sm font-medium">
          System &amp; Versions
        </h2>
        {canManage && (
          <div className="flex flex-wrap items-center gap-2">
            <Button
              size="xs"
              variant="outline"
              disabled={checking}
              onClick={() => void handleCheckNow()}
            >
              {checking ? (
                <Spinner data-icon="inline-start" />
              ) : (
                <RefreshCwIcon data-icon="inline-start" />
              )}
              Check for updates
            </Button>
            {data?.update_available && data.latest_version && (
              <Button
                size="xs"
                disabled={!updaterReady || updater?.busy || updatingHead}
                onClick={() => setConfirmHeadOpen(true)}
              >
                {updatingHead || updater?.busy ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <ArrowUpCircleIcon data-icon="inline-start" />
                )}
                Update Head to v{data.latest_version}
              </Button>
            )}
          </div>
        )}
      </div>

      {/* Summary KPI Grid */}
      <section className="grid grid-cols-1 gap-px border bg-border sm:grid-cols-2 lg:grid-cols-4">
        <div className="flex flex-col justify-between gap-2 bg-card p-4">
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span>Control Plane</span>
            <ServerIcon className="size-3.5" />
          </div>
          <div className="flex flex-col gap-0.5">
            {loading && !data ? (
              <Skeleton className="h-6 w-20" />
            ) : (
              <span className="font-heading text-xl font-semibold tabular-nums">
                v{data?.server_version ?? "0.1.1"}
              </span>
            )}
            <span className="font-mono text-xs text-muted-foreground">
              upberth-server
            </span>
          </div>
        </div>

        <div className="flex flex-col justify-between gap-2 bg-card p-4">
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span>Latest Release</span>
            <ArrowUpCircleIcon className="size-3.5" />
          </div>
          <div className="flex flex-col gap-0.5">
            {loading && !data ? (
              <Skeleton className="h-6 w-20" />
            ) : (
              <div className="flex items-center gap-2">
                <span className="font-heading text-xl font-semibold tabular-nums">
                  {data?.latest_version ? `v${data.latest_version}` : "—"}
                </span>
                {data?.update_available && (
                  <Badge variant="outline" className="text-status-warning">
                    New
                  </Badge>
                )}
              </div>
            )}
            <span className="text-xs text-muted-foreground">
              Checked: {formatRelative(data?.last_checked_at)}
            </span>
          </div>
        </div>

        <div className="flex flex-col justify-between gap-2 bg-card p-4">
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span>Updater Sidecar</span>
            <ShieldCheckIcon className="size-3.5" />
          </div>
          <div className="flex flex-col gap-0.5">
            {loading && !data ? (
              <Skeleton className="h-6 w-24" />
            ) : !canManage ? (
              <span className="font-heading text-base font-medium text-muted-foreground">
                Admin only
              </span>
            ) : updater?.busy ? (
              <div className="flex items-center gap-2">
                <Spinner className="size-4" />
                <span className="font-heading text-base font-semibold">
                  Updating ({updater.last_job?.step ?? "running"})
                </span>
              </div>
            ) : updaterReady ? (
              <span className="font-heading text-base font-semibold text-status-success">
                Connected
              </span>
            ) : (
              <span className="font-heading text-base font-semibold text-status-warning">
                Not connected
              </span>
            )}
            <span className="font-mono text-xs text-muted-foreground">
              {updater?.updater_version
                ? `v${updater.updater_version}`
                : "upberth-updater"}
            </span>
          </div>
        </div>

        <div className="flex flex-col justify-between gap-2 bg-card p-4">
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span>Protocol / License</span>
            <NetworkIcon className="size-3.5" />
          </div>
          <div className="flex flex-col gap-0.5">
            <span className="font-heading text-xl font-semibold tabular-nums">
              v{data?.protocol_version ?? 1}
            </span>
            <span className="inline-flex items-center gap-1 font-mono text-xs text-muted-foreground">
              <ScaleIcon className="size-3" />
              {license ?? "AGPL-3.0-only"}
            </span>
          </div>
        </div>
      </section>

      {/* Sidecar setup notice for existing installs */}
      {canManage && data && !updaterReady && (
        <Alert>
          <AlertTriangleIcon className="size-4" />
          <AlertTitle>Head updater sidecar not configured</AlertTitle>
          <AlertDescription className="flex flex-col gap-2">
            <p>
              {updater?.error ??
                "Add the upberth-updater sidecar service to your Head docker-compose.yml and set UPBERTH_UPDATER_TOKEN to enable 1-click and scheduled Head updates with automatic pg_dump backups and rollback."}
            </p>
            <div className="relative border bg-muted/50 p-3">
              <Button
                size="xs"
                variant="outline"
                className="absolute top-2 right-2"
                onClick={() => void copySidecarSnippet()}
              >
                <CopyIcon data-icon="inline-start" />
                Copy
              </Button>
              <pre className="overflow-x-auto pr-16 font-mono text-[11px] leading-relaxed">
                {SIDECAR_COMPOSE_SNIPPET}
              </pre>
            </div>
          </AlertDescription>
        </Alert>
      )}

      {/* Release notes */}
      {canManage && data?.latest_release_notes && (
        <section className="flex flex-col gap-2 border bg-card p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <h3 className="font-heading text-xs font-medium">
                Release Notes — v{data.latest_version}
              </h3>
              {data.latest_published_at && (
                <span className="text-xs text-muted-foreground">
                  {formatRelative(data.latest_published_at)}
                </span>
              )}
            </div>
            {data.latest_release_url && (
              <a
                href={data.latest_release_url}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground hover:underline"
              >
                View on GitHub
                <ExternalLinkIcon className="size-3" />
              </a>
            )}
          </div>
          <pre className="max-h-56 overflow-y-auto whitespace-pre-wrap border bg-muted/40 p-3 font-mono text-xs leading-relaxed text-foreground">
            {data.latest_release_notes}
          </pre>
        </section>
      )}

      {/* Connected Agents */}
      {canManage && (
        <section className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3 className="font-heading text-xs font-medium text-muted-foreground">
              Connected Agents
            </h3>
            {agents.some((a) => a.update_available && a.status === "online") && (
              <Button
                size="xs"
                variant="outline"
                disabled={updatingAgents}
                onClick={() => void handleUpdateAllAgents()}
              >
                {updatingAgents ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <DownloadIcon data-icon="inline-start" />
                )}
                Rolling update all outdated
              </Button>
            )}
          </div>

          {loading && !data ? (
            <TableCardSkeleton
              headers={["Node", "Version", "Runtime", "Compatibility", "Status"]}
              columns={["text", "mono", "text", "text", "status"]}
              rows={2}
              label="Loading connected agents…"
            />
          ) : agents.length === 0 ? (
            <Empty className="border bg-card py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <CpuIcon />
                </EmptyMedia>
                <EmptyTitle>No agents connected</EmptyTitle>
              </EmptyHeader>
            </Empty>
          ) : (
            <div className="border bg-card">
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Node</TableHead>
                    <TableHead>Agent Version</TableHead>
                    <TableHead>Runtime</TableHead>
                    <TableHead>Compatibility</TableHead>
                    <TableHead>Status</TableHead>
                    <TableHead className="w-28" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {agents.map((a) => {
                    const matchesServer = a.agent_version === data?.server_version
                    return (
                      <TableRow key={a.node_id}>
                        <TableCell className="font-medium">
                          <Link
                            href={`/nodes/${a.node_id}`}
                            className="hover:underline"
                          >
                            {a.node_name}
                          </Link>
                          <div className="font-mono text-[11px] text-muted-foreground">
                            {a.os}/{a.arch}
                          </div>
                        </TableCell>
                        <TableCell className="font-mono text-xs">
                          v{a.agent_version}
                        </TableCell>
                        <TableCell>
                          <Badge variant="secondary" className="font-mono text-[11px]">
                            {a.runtime_mode}
                          </Badge>
                        </TableCell>
                        <TableCell>
                          {matchesServer ? (
                            <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
                              <CheckIcon className="size-3.5 text-status-success" />
                              Up to date
                            </span>
                          ) : (
                            <Badge variant="outline">
                              Update available
                            </Badge>
                          )}
                        </TableCell>
                        <TableCell>
                          <StatusIndicator status={a.status} />
                        </TableCell>
                        <TableCell className="text-right">
                          <Button
                            size="xs"
                            variant="outline"
                            disabled={
                              a.status !== "online" ||
                              updatingNodeId === a.node_id
                            }
                            onClick={() =>
                              void handleUpdateSingleAgent(a.node_id, a.node_name)
                            }
                          >
                            {updatingNodeId === a.node_id ? (
                              <Spinner data-icon="inline-start" />
                            ) : (
                              <DownloadIcon data-icon="inline-start" />
                            )}
                            Update
                          </Button>
                        </TableCell>
                      </TableRow>
                    )
                  })}
                </TableBody>
              </Table>
            </div>
          )}
        </section>
      )}

      {/* Auto Update Policy */}
      {canManage && policyDraft && (
        <section className="border bg-card p-4">
          <form onSubmit={(e) => void handleSavePolicy(e)} className="flex flex-col gap-4">
            <div className="flex flex-col gap-1">
              <h3 className="font-heading text-xs font-medium">
                Auto Update Policy
              </h3>
              <p className="text-xs text-muted-foreground">
                Automatic updates are opt-in and only run inside the configured
                maintenance window. Head is updated and health-checked before
                rolling out Node Agents.
              </p>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <label className="flex items-center justify-between gap-3 border p-3">
                <div className="flex flex-col gap-0.5">
                  <span className="text-xs font-medium">Auto-check releases</span>
                  <span className="text-[11px] text-muted-foreground">
                    Periodically poll GitHub Releases with ETag caching.
                  </span>
                </div>
                <Switch
                  checked={policyDraft.auto_check_enabled}
                  onCheckedChange={(v) =>
                    setPolicyDraft({ ...policyDraft, auto_check_enabled: v })
                  }
                />
              </label>

              <label className="flex items-center justify-between gap-3 border p-3">
                <div className="flex flex-col gap-0.5">
                  <span className="text-xs font-medium">Allow major upgrades</span>
                  <span className="text-[11px] text-muted-foreground">
                    Disabled by default (patch &amp; minor only).
                  </span>
                </div>
                <Switch
                  checked={policyDraft.allow_major_updates}
                  onCheckedChange={(v) =>
                    setPolicyDraft({ ...policyDraft, allow_major_updates: v })
                  }
                />
              </label>

              <label className="flex items-center justify-between gap-3 border p-3">
                <div className="flex flex-col gap-0.5">
                  <span className="text-xs font-medium">Auto-update Head</span>
                  <span className="text-[11px] text-muted-foreground">
                    Runs pg_dump backup, updates server + web, rolls back on failure.
                  </span>
                </div>
                <Switch
                  checked={policyDraft.auto_update_head}
                  onCheckedChange={(v) =>
                    setPolicyDraft({ ...policyDraft, auto_update_head: v })
                  }
                />
              </label>

              <label className="flex items-center justify-between gap-3 border p-3">
                <div className="flex flex-col gap-0.5">
                  <span className="text-xs font-medium">Auto-update Agents</span>
                  <span className="text-[11px] text-muted-foreground">
                    Rolling update one node at a time to match Head version.
                  </span>
                </div>
                <Switch
                  checked={policyDraft.auto_update_agents}
                  onCheckedChange={(v) =>
                    setPolicyDraft({ ...policyDraft, auto_update_agents: v })
                  }
                />
              </label>
            </div>

            <FieldGroup className="grid grid-cols-1 gap-3 sm:grid-cols-4">
              <Field>
                <FieldLabel>Check interval (hours)</FieldLabel>
                <Input
                  type="number"
                  min={1}
                  max={168}
                  value={policyDraft.check_interval_hours}
                  onChange={(e) =>
                    setPolicyDraft({
                      ...policyDraft,
                      check_interval_hours: Math.max(
                        1,
                        Math.min(168, Number(e.target.value) || 6)
                      ),
                    })
                  }
                />
              </Field>

              <Field>
                <FieldLabel>Window start (HH:MM)</FieldLabel>
                <Input
                  placeholder="03:00"
                  value={policyDraft.maintenance_window_start}
                  onChange={(e) =>
                    setPolicyDraft({
                      ...policyDraft,
                      maintenance_window_start: e.target.value,
                    })
                  }
                />
              </Field>

              <Field>
                <FieldLabel>Window end (HH:MM)</FieldLabel>
                <Input
                  placeholder="05:00"
                  value={policyDraft.maintenance_window_end}
                  onChange={(e) =>
                    setPolicyDraft({
                      ...policyDraft,
                      maintenance_window_end: e.target.value,
                    })
                  }
                />
              </Field>

              <Field>
                <FieldLabel>Timezone</FieldLabel>
                <Input
                  placeholder="UTC or Asia/Bangkok"
                  value={policyDraft.maintenance_timezone}
                  onChange={(e) =>
                    setPolicyDraft({
                      ...policyDraft,
                      maintenance_timezone: e.target.value,
                    })
                  }
                />
              </Field>
            </FieldGroup>

            <FieldGroup className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <Field>
                <FieldLabel>Release Repo (optional)</FieldLabel>
                <Input
                  placeholder={data?.effective_release_repo ?? "Nxdus/upberth"}
                  value={policyDraft.release_repo ?? ""}
                  onChange={(e) =>
                    setPolicyDraft({
                      ...policyDraft,
                      release_repo: e.target.value || null,
                    })
                  }
                />
                <FieldDescription>
                  Fork or custom GitHub repository.
                </FieldDescription>
              </Field>

              <Field>
                <FieldLabel>Mirror Base URL (optional)</FieldLabel>
                <Input
                  placeholder="https://mirror.example.com/releases"
                  value={policyDraft.release_base_url ?? ""}
                  onChange={(e) =>
                    setPolicyDraft({
                      ...policyDraft,
                      release_base_url: e.target.value || null,
                    })
                  }
                />
                <FieldDescription>
                  Custom binary/SHA256SUMS mirror URL.
                </FieldDescription>
              </Field>

              <Field>
                <FieldLabel>Container Registry Prefix (optional)</FieldLabel>
                <Input
                  placeholder={data?.effective_image_prefix ?? "ghcr.io/nxdus"}
                  value={policyDraft.image_registry_prefix ?? ""}
                  onChange={(e) =>
                    setPolicyDraft({
                      ...policyDraft,
                      image_registry_prefix: e.target.value || null,
                    })
                  }
                />
                <FieldDescription>
                  Prefix for Head and Docker agent images.
                </FieldDescription>
              </Field>
            </FieldGroup>

            <div className="flex justify-end">
              <Button size="sm" type="submit" disabled={savingPolicy}>
                {savingPolicy && <Spinner data-icon="inline-start" />}
                Save policy
              </Button>
            </div>
          </form>
        </section>
      )}

      {/* Update History */}
      {canManage && (
        <section className="flex flex-col gap-3">
          <div className="flex items-center gap-2 text-xs font-medium text-muted-foreground">
            <HistoryIcon className="size-3.5" />
            <h3 className="font-heading">Update History</h3>
          </div>
          {history.length === 0 ? (
            <div className="border bg-card p-6 text-center text-xs text-muted-foreground">
              No update runs recorded yet.
            </div>
          ) : (
            <div className="border bg-card">
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Target</TableHead>
                    <TableHead>Transition</TableHead>
                    <TableHead>Status</TableHead>
                    <TableHead>Trigger</TableHead>
                    <TableHead>Started</TableHead>
                    <TableHead>Details</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {history.map((run) => (
                    <TableRow key={run.id}>
                      <TableCell className="font-medium">
                        {run.node_name ?? run.target_type}
                        <div className="font-mono text-[11px] text-muted-foreground">
                          {run.target_type}
                        </div>
                      </TableCell>
                      <TableCell className="font-mono text-xs">
                        {run.previous_version ? `v${run.previous_version}` : "?"} → v
                        {run.target_version}
                      </TableCell>
                      <TableCell>
                        <Badge variant={runStatusVariant(run.status)}>
                          {run.status}
                        </Badge>
                      </TableCell>
                      <TableCell className="text-xs text-muted-foreground">
                        {run.triggered_by}
                      </TableCell>
                      <TableCell className="text-xs text-muted-foreground">
                        {formatRelative(run.started_at)}
                      </TableCell>
                      <TableCell className="max-w-xs text-xs text-muted-foreground">
                        {run.error ? (
                          <span className="text-destructive">{run.error}</span>
                        ) : (
                          <span>{run.message ?? "—"}</span>
                        )}
                        {run.backup_path && (
                          <div className="mt-0.5 truncate font-mono text-[10px]">
                            backup: {run.backup_path}
                          </div>
                        )}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </div>
          )}
        </section>
      )}

      {/* Confirmation dialog for Head update */}
      <AlertDialog open={confirmHeadOpen} onOpenChange={setConfirmHeadOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Update Upberth Head to v{data?.latest_version}?
            </AlertDialogTitle>
            <AlertDialogDescription>
              The updater sidecar will create a PostgreSQL backup (`pg_dump`),
              pull the new Control Plane and Dashboard images, recreate the
              containers, and automatically roll back if the health check fails.
              The dashboard will briefly reconnect during restart.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction onClick={() => void handleUpdateHead()}>
              Start update
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
