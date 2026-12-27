"use client"

import * as React from "react"
import {
  ArchiveIcon,
  ArrowRightLeftIcon,
  ClockIcon,
  CpuIcon,
  PlayIcon,
  PlusIcon,
  Trash2Icon,
} from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { useLiveInvalidation } from "@/components/live-events"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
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
import { Switch } from "@/components/ui/switch"
import { toast } from "@/components/ui/toast"
import type {
  ApplicationRecord,
  ApplicationVolumeRecord,
  CronJobRecord,
  CronJobRunRecord,
  VolumeBackupPolicyRecord,
  VolumeBackupRunRecord,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"

export function AppOpsPanel({
  app,
  nodes,
  onRefreshApps,
}: {
  app: ApplicationRecord
  nodes: NodeSnapshot[]
  onRefreshApps?: () => void
}) {
  // Cron jobs state
  const [jobs, setJobs] = React.useState<CronJobRecord[]>([])
  const [runs, setRuns] = React.useState<CronJobRunRecord[]>([])
  const [jobName, setJobName] = React.useState("")
  const [jobCron, setJobCron] = React.useState("0 3 * * *")
  const [jobCommand, setJobCommand] = React.useState("")
  const [savingJob, setSavingJob] = React.useState(false)

  // Volume backups state
  const [volumes, setVolumes] = React.useState<ApplicationVolumeRecord[]>([])
  const [volPolicies, setVolPolicies] = React.useState<VolumeBackupPolicyRecord[]>([])
  const [volRuns, setVolRuns] = React.useState<VolumeBackupRunRecord[]>([])
  const [bpVolumeId, setBpVolumeId] = React.useState("")
  const [bpName, setBpName] = React.useState("")
  const [bpBucket, setBpBucket] = React.useState("")
  const [savingBp, setSavingBp] = React.useState(false)

  // GPU passthrough state
  const [gpuEnabled, setGpuEnabled] = React.useState(Boolean(app.gpu_passthrough))
  const [gpuDevicePath, setGpuDevicePath] = React.useState(app.gpu_device_path ?? "")
  const [savingGpu, setSavingGpu] = React.useState(false)

  // Node migration state
  const [targetNodeId, setTargetNodeId] = React.useState("")
  const [migrating, setMigrating] = React.useState(false)

  const refreshAll = React.useCallback(async () => {
    const [cronRes, volRes, bpRes] = await Promise.all([
      fetch(`/api/upberth/applications/${app.id}/cron-jobs`, { cache: "no-store" }),
      fetch(`/api/upberth/applications/${app.id}/volumes`, { cache: "no-store" }),
      fetch(`/api/upberth/applications/${app.id}/volume-backups`, { cache: "no-store" }),
    ])
    if (cronRes.ok) {
      const data = (await cronRes.json()) as { jobs: CronJobRecord[]; runs: CronJobRunRecord[] }
      setJobs(data.jobs ?? [])
      setRuns(data.runs ?? [])
    }
    if (volRes.ok) {
      const data = (await volRes.json()) as { volumes: ApplicationVolumeRecord[] }
      const named = (data.volumes ?? []).filter((v) => v.kind === "volume")
      setVolumes(named)
      setBpVolumeId((prev) => prev || named[0]?.id || "")
    }
    if (bpRes.ok) {
      const data = (await bpRes.json()) as {
        policies: VolumeBackupPolicyRecord[]
        runs: VolumeBackupRunRecord[]
      }
      setVolPolicies(data.policies ?? [])
      setVolRuns(data.runs ?? [])
    }
  }, [app.id])

  useLiveInvalidation(["cron_jobs", "backups"], () => {
    void refreshAll()
  })

  React.useEffect(() => {
    let active = true
    Promise.all([
      fetch(`/api/upberth/applications/${app.id}/cron-jobs`, { cache: "no-store" })
        .then((r) => (r.ok ? r.json() : null))
        .catch(() => null),
      fetch(`/api/upberth/applications/${app.id}/volumes`, { cache: "no-store" })
        .then((r) => (r.ok ? r.json() : null))
        .catch(() => null),
      fetch(`/api/upberth/applications/${app.id}/volume-backups`, { cache: "no-store" })
        .then((r) => (r.ok ? r.json() : null))
        .catch(() => null),
    ]).then(([cronData, volData, bpData]) => {
      if (!active) return
      if (cronData) {
        setJobs(cronData.jobs ?? [])
        setRuns(cronData.runs ?? [])
      }
      if (volData) {
        const named = ((volData.volumes ?? []) as ApplicationVolumeRecord[]).filter(
          (v) => v.kind === "volume"
        )
        setVolumes(named)
        setBpVolumeId(named[0]?.id ?? "")
      }
      if (bpData) {
        setVolPolicies(bpData.policies ?? [])
        setVolRuns(bpData.runs ?? [])
      }
    })
    return () => {
      active = false
    }
  }, [app.id])

  async function handleCreateJob(e: React.FormEvent) {
    e.preventDefault()
    if (!jobName.trim() || !jobCommand.trim()) return
    setSavingJob(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}/cron-jobs`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          name: jobName.trim(),
          schedule_cron: jobCron.trim(),
          command: jobCommand.trim(),
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({ type: "error", title: data.error ?? "Failed to create cron job" })
        return
      }
      toast.add({ type: "success", title: `Created cron job ${data.name}` })
      setJobName("")
      setJobCommand("")
      void refreshAll()
    } finally {
      setSavingJob(false)
    }
  }

  async function handleRunJob(jobId: string) {
    const res = await fetch(`/api/upberth/applications/${app.id}/cron-jobs/${jobId}/run`, {
      method: "POST",
    })
    const data = await res.json().catch(() => ({}))
    if (!res.ok) {
      toast.add({ type: "error", title: data.error ?? "Failed to trigger job" })
      return
    }
    toast.add({ type: "success", title: "Task dispatched to container" })
    void refreshAll()
  }

  async function handleDeleteJob(jobId: string) {
    const res = await fetch(`/api/upberth/applications/${app.id}/cron-jobs/${jobId}`, {
      method: "DELETE",
    })
    if (!res.ok) {
      toast.add({ type: "error", title: "Failed to delete cron job" })
      return
    }
    void refreshAll()
  }

  async function handleCreateVolumePolicy(e: React.FormEvent) {
    e.preventDefault()
    if (!bpVolumeId || !bpName.trim() || !bpBucket.trim()) return
    setSavingBp(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}/volume-backups`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          volume_id: bpVolumeId,
          name: bpName.trim(),
          s3_bucket: bpBucket.trim(),
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({ type: "error", title: data.error ?? "Failed to create backup policy" })
        return
      }
      toast.add({ type: "success", title: "Volume backup policy created" })
      setBpName("")
      void refreshAll()
    } finally {
      setSavingBp(false)
    }
  }

  async function handleRunVolumeBackup(policyId: string) {
    const res = await fetch(
      `/api/upberth/applications/${app.id}/volume-backups/${policyId}/run`,
      { method: "POST" }
    )
    const data = await res.json().catch(() => ({}))
    if (!res.ok) {
      toast.add({ type: "error", title: data.error ?? "Failed to start volume backup" })
      return
    }
    toast.add({ type: "success", title: "Volume backup dispatched" })
    void refreshAll()
  }

  async function handleSaveGpu(e: React.FormEvent) {
    e.preventDefault()
    setSavingGpu(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          gpu_passthrough: gpuEnabled,
          gpu_device_path: gpuDevicePath.trim() || null,
        }),
      })
      if (!res.ok) {
        toast.add({ type: "error", title: "Failed to save GPU settings" })
        return
      }
      toast.add({ type: "success", title: "GPU settings saved (applies on next deploy)" })
      onRefreshApps?.()
    } finally {
      setSavingGpu(false)
    }
  }

  async function handleMigrate(e: React.FormEvent) {
    e.preventDefault()
    if (!targetNodeId) return
    setMigrating(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}/migrate`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ target_node_id: targetNodeId, redeploy: true }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({ type: "error", title: data.error ?? "Migration failed" })
        return
      }
      toast.add({ type: "success", title: "Application migrated and redeploying" })
      onRefreshApps?.()
    } finally {
      setMigrating(false)
    }
  }

  const otherNodes = nodes.filter((n) => n.node_id !== app.node_id)

  return (
    <div className="flex flex-col gap-6 pb-6">
      {/* Scheduled Cron Jobs & One-Off Tasks */}
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <ClockIcon className="size-4 text-muted-foreground" />
            Scheduled Cron Jobs
          </CardTitle>
          <CardDescription>
            Schedule recurring commands or trigger one-off tasks inside the
            running container.
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <form
            onSubmit={handleCreateJob}
            className="grid gap-2 sm:grid-cols-12"
          >
            <Input
              className="sm:col-span-3"
              placeholder="Job name"
              value={jobName}
              onChange={(e) => setJobName(e.target.value)}
            />
            <Input
              className="font-mono sm:col-span-2"
              placeholder="0 3 * * *"
              value={jobCron}
              onChange={(e) => setJobCron(e.target.value)}
            />
            <Input
              className="font-mono sm:col-span-5"
              placeholder="npm run db:migrate"
              value={jobCommand}
              onChange={(e) => setJobCommand(e.target.value)}
            />
            <Button
              type="submit"
              className="sm:col-span-2"
              disabled={savingJob}
            >
              {savingJob ? (
                <Spinner data-icon="inline-start" />
              ) : (
                <PlusIcon data-icon="inline-start" />
              )}
              Add
            </Button>
          </form>
          {jobs.length > 0 && (
            <div className="divide-y rounded-lg border">
              {jobs.map((job) => (
                <div
                  key={job.id}
                  className="flex flex-wrap items-center justify-between gap-2 px-3 py-2.5 text-xs"
                >
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2 font-medium">
                      <span>{job.name}</span>
                      <Badge variant="outline" className="font-mono">
                        {job.schedule_cron}
                      </Badge>
                      {job.last_status && (
                        <Badge
                          variant={
                            job.last_status === "succeeded"
                              ? "secondary"
                              : "destructive"
                          }
                        >
                          {job.last_status}
                        </Badge>
                      )}
                    </div>
                    <div className="truncate font-mono text-xs text-muted-foreground">
                      {job.command}
                    </div>
                  </div>
                  <div className="flex items-center gap-1">
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => void handleRunJob(job.id)}
                    >
                      <PlayIcon data-icon="inline-start" />
                      Run
                    </Button>
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={`Delete ${job.name}`}
                      onClick={() => void handleDeleteJob(job.id)}
                    >
                      <Trash2Icon className="text-destructive" />
                    </Button>
                  </div>
                </div>
              ))}
            </div>
          )}
          {runs.length > 0 && (
            <p className="text-xs text-muted-foreground">
              Recent runs:{" "}
              {runs
                .slice(0, 3)
                .map((r) => `${r.status} (${r.exit_code ?? "…"})`)
                .join(", ")}
            </p>
          )}
        </CardContent>
      </Card>

      {/* Application Volume Backups */}
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <ArchiveIcon className="size-4 text-muted-foreground" />
            Volume Backups
          </CardTitle>
          <CardDescription>
            Snapshot Docker named volumes to tar.gz archives and optional S3
            storage.
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          {volumes.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              Add a named volume under Runtime first to enable backups.
            </p>
          ) : (
            <form
              onSubmit={handleCreateVolumePolicy}
              className="grid gap-2 sm:grid-cols-12"
            >
              <div className="sm:col-span-3">
                <Select
                  value={bpVolumeId}
                  onValueChange={(v) => {
                    if (typeof v === "string") setBpVolumeId(v)
                  }}
                >
                  <SelectTrigger>
                    <SelectValue placeholder="Volume" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      {volumes.map((v) => (
                        <SelectItem key={v.id} value={v.id}>
                          {v.name} ({v.mount_path})
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </div>
              <Input
                className="sm:col-span-3"
                placeholder="Policy name"
                value={bpName}
                onChange={(e) => setBpName(e.target.value)}
              />
              <Input
                className="sm:col-span-4"
                placeholder="S3 bucket"
                value={bpBucket}
                onChange={(e) => setBpBucket(e.target.value)}
              />
              <Button
                type="submit"
                className="sm:col-span-2"
                disabled={savingBp}
              >
                Save
              </Button>
            </form>
          )}
          {volPolicies.length > 0 && (
            <div className="divide-y rounded-lg border">
              {volPolicies.map((p) => (
                <div
                  key={p.id}
                  className="flex items-center justify-between gap-2 px-3 py-2.5 text-xs"
                >
                  <div>
                    <span className="font-medium">{p.name}</span>{" "}
                    <span className="font-mono text-muted-foreground">
                      bucket: {p.s3_bucket}
                    </span>
                  </div>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => void handleRunVolumeBackup(p.id)}
                  >
                    Backup Now
                  </Button>
                </div>
              ))}
            </div>
          )}
          {volRuns.length > 0 && (
            <p className="text-xs text-muted-foreground">
              Latest backup: {volRuns[0].status} (
              {Math.round(volRuns[0].size_bytes / 1024)} KiB)
            </p>
          )}
        </CardContent>
      </Card>

      {/* GPU Passthrough */}
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <CpuIcon className="size-4 text-muted-foreground" />
            GPU Passthrough
          </CardTitle>
          <CardDescription>
            Attach NVIDIA GPUs (--gpus all) or a device path (/dev/dri) for AI
            or transcoding workloads.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form
            onSubmit={handleSaveGpu}
            className="flex flex-wrap items-end gap-4"
          >
            <Field orientation="horizontal" className="w-auto pb-2">
              <Switch
                id="gpu-toggle"
                checked={gpuEnabled}
                onCheckedChange={setGpuEnabled}
              />
              <FieldLabel htmlFor="gpu-toggle">Enable --gpus all</FieldLabel>
            </Field>
            <Field className="min-w-48 flex-1">
              <FieldLabel htmlFor="gpu-device">
                Device Path (optional)
              </FieldLabel>
              <Input
                id="gpu-device"
                className="font-mono"
                placeholder="/dev/dri"
                value={gpuDevicePath}
                onChange={(e) => setGpuDevicePath(e.target.value)}
              />
            </Field>
            <Button type="submit" disabled={savingGpu}>
              {savingGpu && <Spinner data-icon="inline-start" />}
              Save GPU Settings
            </Button>
          </form>
        </CardContent>
      </Card>

      {/* Migrate Node */}
      {otherNodes.length > 0 && (
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-2 text-base">
              <ArrowRightLeftIcon className="size-4 text-muted-foreground" />
              Migrate to Another Node
            </CardTitle>
            <CardDescription>
              Reassign this application and trigger a fresh deployment on
              another node.
            </CardDescription>
          </CardHeader>
          <CardContent>
            <form
              onSubmit={handleMigrate}
              className="flex flex-wrap items-center gap-2"
            >
              <div className="min-w-56 flex-1">
                <Select
                  value={targetNodeId}
                  onValueChange={(v) => {
                    if (typeof v === "string") setTargetNodeId(v)
                  }}
                >
                  <SelectTrigger>
                    <SelectValue placeholder="Select target node" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      {otherNodes.map((n) => (
                        <SelectItem key={n.node_id} value={n.node_id}>
                          {n.node_name} ({n.status})
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </div>
              <Button
                type="submit"
                variant="outline"
                disabled={migrating || !targetNodeId}
              >
                {migrating && <Spinner data-icon="inline-start" />}
                Migrate &amp; Redeploy
              </Button>
            </form>
          </CardContent>
        </Card>
      )}
    </div>
  )
}
