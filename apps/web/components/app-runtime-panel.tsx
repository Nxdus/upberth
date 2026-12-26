"use client"

import * as React from "react"
import {
  CpuIcon,
  DatabaseIcon,
  FileTextIcon,
  FolderIcon,
  GitBranchIcon,
  HardDriveIcon,
  LayersIcon,
  Link2Icon,
  PlusIcon,
  Trash2Icon,
  UnlinkIcon,
} from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card } from "@/components/ui/card"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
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
import { Switch } from "@/components/ui/switch"
import { toast } from "@/components/ui/toast"
import type {
  ApplicationRecord,
  ApplicationServiceLinkRecord,
  ApplicationVolumeRecord,
  ContainerRegistryPublic,
  EnvironmentRecord,
  ManagedServiceKind,
  ManagedServiceRecord,
  VolumeMountKind,
} from "@/lib/api-types"

function defaultEnvKey(kind: ManagedServiceKind): string {
  switch (kind) {
    case "postgres":
    case "mysql":
    case "mariadb":
      return "DATABASE_URL"
    case "mongodb":
      return "MONGODB_URI"
    case "redis":
    case "valkey":
      return "REDIS_URL"
    case "seaweedfs":
      return "S3_ENDPOINT"
    case "meilisearch":
      return "MEILISEARCH_URL"
  }
}

export function AppRuntimePanel({
  app,
  onRefreshApps,
}: {
  app: ApplicationRecord
  onRefreshApps?: () => void
}) {
  // Resource limits state
  const [memoryMb, setMemoryMb] = React.useState(
    app.memory_limit_mb ? String(app.memory_limit_mb) : ""
  )
  const [cpuLimit, setCpuLimit] = React.useState(
    app.cpu_limit ? String(app.cpu_limit) : ""
  )
  const [pidsLimit, setPidsLimit] = React.useState(
    app.pids_limit ? String(app.pids_limit) : ""
  )
  const [savingLimits, setSavingLimits] = React.useState(false)

  // Monorepo build settings state
  const [baseDir, setBaseDir] = React.useState(app.base_dir ?? "")
  const [watchPathsText, setWatchPathsText] = React.useState(
    (app.watch_paths ?? []).join("\n")
  )
  const [savingMonorepo, setSavingMonorepo] = React.useState(false)

  // Environment & registry state
  const [environments, setEnvironments] = React.useState<EnvironmentRecord[]>([])
  const [registries, setRegistries] = React.useState<ContainerRegistryPublic[]>([])
  const [selectedEnvId, setSelectedEnvId] = React.useState(app.environment_id)
  const [selectedRegistryId, setSelectedRegistryId] = React.useState(
    app.registry_id ?? "none"
  )
  const [savingPlacement, setSavingPlacement] = React.useState(false)

  // Volumes state
  const [volumes, setVolumes] = React.useState<ApplicationVolumeRecord[]>([])
  const [loadingVolumes, setLoadingVolumes] = React.useState(true)
  const [volumeDialogOpen, setVolumeDialogOpen] = React.useState(false)
  const [volKind, setVolKind] = React.useState<VolumeMountKind>("volume")
  const [volName, setVolName] = React.useState("")
  const [volHostPath, setVolHostPath] = React.useState("")
  const [volMountPath, setVolMountPath] = React.useState("")
  const [volContent, setVolContent] = React.useState("")
  const [volReadOnly, setVolReadOnly] = React.useState(false)
  const [savingVolume, setSavingVolume] = React.useState(false)

  // Service links state
  const [links, setLinks] = React.useState<ApplicationServiceLinkRecord[]>([])
  const [services, setServices] = React.useState<ManagedServiceRecord[]>([])
  const [loadingLinks, setLoadingLinks] = React.useState(true)
  const [linkDialogOpen, setLinkDialogOpen] = React.useState(false)
  const [selectedServiceId, setSelectedServiceId] = React.useState("")
  const [linkEnvKey, setLinkEnvKey] = React.useState("")
  const [savingLink, setSavingLink] = React.useState(false)

  const loadVolumes = React.useCallback(async () => {
    setLoadingVolumes(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}/volumes`, {
        cache: "no-store",
      })
      if (!res.ok) return
      const data = (await res.json()) as { volumes: ApplicationVolumeRecord[] }
      setVolumes(data.volumes ?? [])
    } finally {
      setLoadingVolumes(false)
    }
  }, [app.id])

  const loadLinksAndServices = React.useCallback(async () => {
    setLoadingLinks(true)
    try {
      const [linksRes, svcRes] = await Promise.all([
        fetch(`/api/upberth/applications/${app.id}/service-links`, {
          cache: "no-store",
        }),
        fetch("/api/upberth/services", { cache: "no-store" }),
      ])
      if (linksRes.ok) {
        const data = (await linksRes.json()) as {
          links: ApplicationServiceLinkRecord[]
        }
        setLinks(data.links ?? [])
      }
      if (svcRes.ok) {
        const data = (await svcRes.json()) as {
          services: ManagedServiceRecord[]
        }
        setServices(data.services ?? [])
      }
    } finally {
      setLoadingLinks(false)
    }
  }, [app.id])

  React.useEffect(() => {
    let active = true
    Promise.all([
      fetch(`/api/upberth/applications/${app.id}/volumes`, {
        cache: "no-store",
      })
        .then((r) =>
          r.ok
            ? (r.json() as Promise<{ volumes: ApplicationVolumeRecord[] }>)
            : null
        )
        .catch(() => null),
      fetch(`/api/upberth/applications/${app.id}/service-links`, {
        cache: "no-store",
      })
        .then((r) =>
          r.ok
            ? (r.json() as Promise<{ links: ApplicationServiceLinkRecord[] }>)
            : null
        )
        .catch(() => null),
      fetch("/api/upberth/services", { cache: "no-store" })
        .then((r) =>
          r.ok
            ? (r.json() as Promise<{ services: ManagedServiceRecord[] }>)
            : null
        )
        .catch(() => null),
      fetch(`/api/upberth/projects/${app.project_id}/environments`, {
        cache: "no-store",
      })
        .then((r) =>
          r.ok
            ? (r.json() as Promise<{ environments: EnvironmentRecord[] }>)
            : null
        )
        .catch(() => null),
      fetch("/api/upberth/registries", { cache: "no-store" })
        .then((r) =>
          r.ok
            ? (r.json() as Promise<{ registries: ContainerRegistryPublic[] }>)
            : null
        )
        .catch(() => null),
    ]).then(([volData, linkData, svcData, envData, regData]) => {
      if (!active) return
      if (volData) setVolumes(volData.volumes ?? [])
      if (linkData) setLinks(linkData.links ?? [])
      if (svcData) setServices(svcData.services ?? [])
      if (envData) setEnvironments(envData.environments ?? [])
      if (regData) setRegistries(regData.registries ?? [])
      setLoadingVolumes(false)
      setLoadingLinks(false)
    })
    return () => {
      active = false
    }
  }, [app.id, app.project_id])

  async function handleSaveLimits(e: React.FormEvent) {
    e.preventDefault()
    const mem = memoryMb.trim() ? Number(memoryMb) : null
    const cpu = cpuLimit.trim() ? Number(cpuLimit) : null
    const pids = pidsLimit.trim() ? Number(pidsLimit) : null

    if (mem !== null && (!Number.isInteger(mem) || mem <= 0)) {
      toast.add({
        type: "error",
        title: "Memory limit must be a positive integer (MB)",
      })
      return
    }
    if (cpu !== null && (!Number.isFinite(cpu) || cpu <= 0)) {
      toast.add({ type: "error", title: "CPU limit must be a positive number" })
      return
    }
    if (pids !== null && (!Number.isInteger(pids) || pids <= 0)) {
      toast.add({ type: "error", title: "PID limit must be a positive integer" })
      return
    }

    setSavingLimits(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          memory_limit_mb: mem,
          cpu_limit: cpu,
          pids_limit: pids,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: data.error ?? "Failed to save resource limits",
        })
        return
      }
      toast.add({
        type: "success",
        title: "Resource limits saved (applies on next deploy)",
      })
      onRefreshApps?.()
    } finally {
      setSavingLimits(false)
    }
  }

  async function handleSavePlacement(e: React.FormEvent) {
    e.preventDefault()
    setSavingPlacement(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          environment_id: selectedEnvId || undefined,
          registry_id: selectedRegistryId === "none" ? null : selectedRegistryId,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: data.error ?? "Failed to update environment / registry",
        })
        return
      }
      toast.add({
        type: "success",
        title: "Environment & registry saved (applies on next deploy)",
      })
      onRefreshApps?.()
    } finally {
      setSavingPlacement(false)
    }
  }

  async function handleSaveMonorepo(e: React.FormEvent) {
    e.preventDefault()
    const trimmedBase = baseDir.trim()
    const watchPaths = watchPathsText
      .split(/[\n,]+/)
      .map((s) => s.trim())
      .filter(Boolean)

    setSavingMonorepo(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}`, {
        method: "PATCH",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          base_dir: trimmedBase || null,
          watch_paths: watchPaths,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: data.error ?? "Failed to save monorepo settings",
        })
        return
      }
      toast.add({
        type: "success",
        title: "Monorepo settings saved (applies on next deploy/push)",
      })
      onRefreshApps?.()
    } finally {
      setSavingMonorepo(false)
    }
  }

  function openNewVolume() {
    setVolKind("volume")
    setVolName("")
    setVolHostPath("")
    setVolMountPath("")
    setVolContent("")
    setVolReadOnly(false)
    setVolumeDialogOpen(true)
  }

  function editVolume(v: ApplicationVolumeRecord) {
    setVolKind(v.kind)
    setVolName(v.name)
    setVolHostPath(v.host_path ?? "")
    setVolMountPath(v.mount_path)
    setVolContent(v.file_content ?? "")
    setVolReadOnly(v.read_only)
    setVolumeDialogOpen(true)
  }

  async function handleSaveVolume(e: React.FormEvent) {
    e.preventDefault()
    if (!volName.trim() || !volMountPath.trim()) {
      toast.add({
        type: "error",
        title: "Name and container mount path are required",
      })
      return
    }
    setSavingVolume(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}/volumes`, {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          kind: volKind,
          name: volName.trim(),
          host_path: volKind === "bind" ? volHostPath.trim() : null,
          mount_path: volMountPath.trim(),
          file_content: volKind === "file" ? volContent : null,
          read_only: volReadOnly,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({ type: "error", title: data.error ?? "Failed to save mount" })
        return
      }
      toast.add({
        type: "success",
        title: "Mount saved (applies on next deploy)",
      })
      setVolumeDialogOpen(false)
      void loadVolumes()
    } finally {
      setSavingVolume(false)
    }
  }

  async function handleDeleteVolume(volumeId: string) {
    const res = await fetch(
      `/api/upberth/applications/${app.id}/volumes/${volumeId}`,
      { method: "DELETE" }
    )
    if (!res.ok) {
      toast.add({ type: "error", title: "Failed to remove mount" })
      return
    }
    toast.add({
      type: "success",
      title: "Mount removed (applies on next deploy)",
    })
    void loadVolumes()
  }

  function openLinkDialog() {
    const linkedIds = new Set(links.map((l) => l.service_id))
    const first = services.find((s) => !linkedIds.has(s.id)) ?? services[0]
    setSelectedServiceId(first?.id ?? "")
    setLinkEnvKey(first ? defaultEnvKey(first.kind) : "")
    setLinkDialogOpen(true)
  }

  async function handleCreateLink(e: React.FormEvent) {
    e.preventDefault()
    if (!selectedServiceId) {
      toast.add({ type: "error", title: "Select a managed service" })
      return
    }
    setSavingLink(true)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/service-links`,
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            service_id: selectedServiceId,
            env_var_key: linkEnvKey.trim() || undefined,
          }),
        }
      )
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: data.error ?? "Failed to link service",
        })
        return
      }
      toast.add({
        type: "success",
        title: `Linked ${data.service_name ?? "service"} as ${data.env_var_key} (redeploy to apply)`,
      })
      setLinkDialogOpen(false)
      void loadLinksAndServices()
    } finally {
      setSavingLink(false)
    }
  }

  async function handleDeleteLink(serviceId: string) {
    const res = await fetch(
      `/api/upberth/applications/${app.id}/service-links/${serviceId}`,
      { method: "DELETE" }
    )
    if (!res.ok) {
      toast.add({ type: "error", title: "Failed to unlink service" })
      return
    }
    toast.add({
      type: "success",
      title: "Service unlinked (redeploy to apply)",
    })
    void loadLinksAndServices()
  }

  return (
    <div className="flex flex-col gap-4 pb-6">
      {/* Environment & Private Registry */}
      <Card className="p-4">
        <div className="mb-3 flex items-center gap-2">
          <LayersIcon className="size-4 text-muted-foreground" />
          <div>
            <h3 className="text-sm font-medium">Environment &amp; Registry</h3>
            <p className="text-xs text-muted-foreground">
              Choose which project environment supplies shared env vars, and
              optionally attach private registry credentials for image pulls.
            </p>
          </div>
        </div>
        <form onSubmit={handleSavePlacement} className="flex flex-col gap-3">
          <div className="grid gap-3 sm:grid-cols-2">
            <Field>
              <FieldLabel>Environment</FieldLabel>
              <Select
                value={selectedEnvId}
                onValueChange={(v) => {
                  if (typeof v === "string") setSelectedEnvId(v)
                }}
              >
                <SelectTrigger>
                  <SelectValue placeholder="Select environment" />
                </SelectTrigger>
                <SelectContent>
                  <SelectGroup>
                    {environments.map((env) => (
                      <SelectItem key={env.id} value={env.id}>
                        {env.name}
                      </SelectItem>
                    ))}
                  </SelectGroup>
                </SelectContent>
              </Select>
            </Field>
            <Field>
              <FieldLabel>Private Container Registry</FieldLabel>
              <Select
                value={selectedRegistryId}
                onValueChange={(v) => {
                  if (typeof v === "string") setSelectedRegistryId(v)
                }}
              >
                <SelectTrigger>
                  <SelectValue placeholder="Public / none" />
                </SelectTrigger>
                <SelectContent>
                  <SelectGroup>
                    <SelectItem value="none">None (public image)</SelectItem>
                    {registries.map((reg) => (
                      <SelectItem key={reg.id} value={reg.id}>
                        {reg.name} ({reg.server})
                      </SelectItem>
                    ))}
                  </SelectGroup>
                </SelectContent>
              </Select>
            </Field>
          </div>
          <div className="flex justify-end">
            <Button type="submit" size="sm" disabled={savingPlacement}>
              {savingPlacement && <Spinner data-icon="inline-start" />}
              Save Environment &amp; Registry
            </Button>
          </div>
        </form>
      </Card>

      {/* Resource Limits */}
      <Card className="p-4">
        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <CpuIcon className="size-4 text-muted-foreground" />
            <div>
              <h3 className="text-sm font-medium">Resource Limits</h3>
              <p className="text-xs text-muted-foreground">
                Apply Docker cgroup caps to prevent a single container from
                exhausting node memory or CPU. Leave blank for unlimited.
              </p>
            </div>
          </div>
        </div>
        <form onSubmit={handleSaveLimits} className="flex flex-col gap-3">
          <div className="grid gap-3 sm:grid-cols-3">
            <Field>
              <FieldLabel htmlFor="limit-memory">Memory (MB)</FieldLabel>
              <Input
                id="limit-memory"
                type="number"
                min={1}
                placeholder="e.g. 512"
                value={memoryMb}
                onChange={(e) => setMemoryMb(e.target.value)}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="limit-cpu">CPU Cores</FieldLabel>
              <Input
                id="limit-cpu"
                type="number"
                min={0.1}
                step={0.1}
                placeholder="e.g. 1.5"
                value={cpuLimit}
                onChange={(e) => setCpuLimit(e.target.value)}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="limit-pids">PIDs Limit</FieldLabel>
              <Input
                id="limit-pids"
                type="number"
                min={1}
                placeholder="e.g. 256"
                value={pidsLimit}
                onChange={(e) => setPidsLimit(e.target.value)}
              />
            </Field>
          </div>
          <div className="flex justify-end">
            <Button type="submit" size="sm" disabled={savingLimits}>
              {savingLimits && <Spinner data-icon="inline-start" />}
              Save Limits
            </Button>
          </div>
        </form>
      </Card>

      {/* Monorepo Build Settings */}
      {app.build_strategy !== "prebuilt_image" && (
        <Card className="p-4">
          <div className="mb-3 flex items-center gap-2">
            <GitBranchIcon className="size-4 text-muted-foreground" />
            <div>
              <h3 className="text-sm font-medium">Monorepo Settings</h3>
              <p className="text-xs text-muted-foreground">
                Build from a subdirectory and skip webhook deploys unless
                changed files match Watch Paths.
              </p>
            </div>
          </div>
          <form onSubmit={handleSaveMonorepo} className="flex flex-col gap-3">
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="monorepo-base-dir">
                  Base Directory (optional)
                </FieldLabel>
                <Input
                  id="monorepo-base-dir"
                  className="font-mono"
                  placeholder="e.g. apps/api"
                  value={baseDir}
                  onChange={(e) => setBaseDir(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="monorepo-watch-paths">
                  Watch Paths (one per line or comma-separated)
                </FieldLabel>
                <textarea
                  id="monorepo-watch-paths"
                  rows={3}
                  className="w-full min-w-0 rounded-none border border-input bg-transparent px-2.5 py-1.5 font-mono text-xs transition-colors outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-1 focus-visible:ring-ring disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30"
                  placeholder={"apps/api/**\npackages/shared/**"}
                  value={watchPathsText}
                  onChange={(e) => setWatchPathsText(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <div className="flex justify-end">
              <Button type="submit" size="sm" disabled={savingMonorepo}>
                {savingMonorepo && <Spinner data-icon="inline-start" />}
                Save Monorepo Settings
              </Button>
            </div>
          </form>
        </Card>
      )}

      {/* Persistent Volumes & Config Files */}
      <Card className="p-4">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <HardDriveIcon className="size-4 text-muted-foreground" />
            <div>
              <h3 className="text-sm font-medium">
                Volumes &amp; Config Files
              </h3>
              <p className="text-xs text-muted-foreground">
                Persist data across deployments and rollbacks with named
                volumes, host bind mounts, or inline config files.
              </p>
            </div>
          </div>
          <Button size="sm" variant="outline" onClick={openNewVolume}>
            <PlusIcon data-icon="inline-start" />
            Add Mount
          </Button>
        </div>

        {loadingVolumes ? (
          <div className="flex items-center gap-2 py-4 text-xs text-muted-foreground">
            <Spinner /> Loading mounts…
          </div>
        ) : volumes.length === 0 ? (
          <p className="py-3 text-xs text-muted-foreground">
            No persistent volumes or config files configured yet.
          </p>
        ) : (
          <div className="divide-y border">
            {volumes.map((v) => (
              <div
                key={v.id}
                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2.5 text-xs"
              >
                <div className="flex min-w-0 items-center gap-2">
                  {v.kind === "volume" ? (
                    <HardDriveIcon className="size-3.5 shrink-0 text-muted-foreground" />
                  ) : v.kind === "bind" ? (
                    <FolderIcon className="size-3.5 shrink-0 text-muted-foreground" />
                  ) : (
                    <FileTextIcon className="size-3.5 shrink-0 text-muted-foreground" />
                  )}
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5 font-medium">
                      <span className="truncate">{v.name}</span>
                      <Badge variant="outline" className="text-xs">
                        {v.kind}
                      </Badge>
                      {v.read_only && (
                        <Badge variant="secondary" className="text-xs">
                          ro
                        </Badge>
                      )}
                    </div>
                    <div className="truncate font-mono text-xs text-muted-foreground">
                      {v.kind === "bind" && v.host_path
                        ? `${v.host_path} → ${v.mount_path}`
                        : v.mount_path}
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-1">
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => editVolume(v)}
                  >
                    Edit
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => void handleDeleteVolume(v.id)}
                  >
                    <Trash2Icon className="size-3.5 text-destructive" />
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}
      </Card>

      {/* Linked Managed Services */}
      <Card className="p-4">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <DatabaseIcon className="size-4 text-muted-foreground" />
            <div>
              <h3 className="text-sm font-medium">Linked Services</h3>
              <p className="text-xs text-muted-foreground">
                Join this container to the service Docker network and inject its
                internal connection URL automatically on deploy.
              </p>
            </div>
          </div>
          <Button
            size="sm"
            variant="outline"
            onClick={openLinkDialog}
            disabled={services.length === 0}
          >
            <Link2Icon data-icon="inline-start" />
            Link Service
          </Button>
        </div>

        {loadingLinks ? (
          <div className="flex items-center gap-2 py-4 text-xs text-muted-foreground">
            <Spinner /> Loading linked services…
          </div>
        ) : links.length === 0 ? (
          <p className="py-3 text-xs text-muted-foreground">
            {services.length === 0
              ? "No managed services available in this workspace yet. Create one under Services first."
              : "No managed services linked to this application."}
          </p>
        ) : (
          <div className="divide-y border">
            {links.map((link) => (
              <div
                key={link.id}
                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2.5 text-xs"
              >
                <div className="flex min-w-0 items-center gap-2">
                  <DatabaseIcon className="size-3.5 shrink-0 text-muted-foreground" />
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5 font-medium">
                      <span className="truncate">{link.service_name}</span>
                      <Badge variant="outline" className="text-xs">
                        {link.service_kind}
                      </Badge>
                      <Badge variant="secondary" className="font-mono text-xs">
                        {link.env_var_key}
                      </Badge>
                    </div>
                    <div className="truncate font-mono text-xs text-muted-foreground">
                      {link.container_name}
                    </div>
                  </div>
                </div>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => void handleDeleteLink(link.service_id)}
                >
                  <UnlinkIcon className="size-3.5 text-destructive" />
                </Button>
              </div>
            ))}
          </div>
        )}
      </Card>

      {/* Add/Edit Volume Dialog */}
      <Dialog open={volumeDialogOpen} onOpenChange={setVolumeDialogOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Add or Edit Mount</DialogTitle>
            <DialogDescription>
              Changes take effect on the next deployment.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleSaveVolume} className="flex flex-col gap-3">
            <FieldGroup>
              <Field>
                <FieldLabel>Mount Type</FieldLabel>
                <Select
                  value={volKind}
                  onValueChange={(v) => {
                    if (v === "volume" || v === "bind" || v === "file") {
                      setVolKind(v)
                    }
                  }}
                >
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="volume">
                        Named Volume (persistent Docker volume)
                      </SelectItem>
                      <SelectItem value="bind">
                        Bind Mount (host directory path)
                      </SelectItem>
                      <SelectItem value="file">
                        Config File (inline text mounted read-only)
                      </SelectItem>
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel htmlFor="vol-name">Name</FieldLabel>
                <Input
                  id="vol-name"
                  placeholder={
                    volKind === "file" ? "e.g. app-config" : "e.g. uploads"
                  }
                  value={volName}
                  onChange={(e) => setVolName(e.target.value)}
                />
              </Field>
              {volKind === "bind" && (
                <Field>
                  <FieldLabel htmlFor="vol-host">Host Path</FieldLabel>
                  <Input
                    id="vol-host"
                    placeholder="/srv/my-app/data"
                    value={volHostPath}
                    onChange={(e) => setVolHostPath(e.target.value)}
                  />
                </Field>
              )}
              <Field>
                <FieldLabel htmlFor="vol-mount">Container Mount Path</FieldLabel>
                <Input
                  id="vol-mount"
                  placeholder={
                    volKind === "file" ? "/app/config.json" : "/app/data"
                  }
                  value={volMountPath}
                  onChange={(e) => setVolMountPath(e.target.value)}
                />
              </Field>
              {volKind === "file" && (
                <Field>
                  <FieldLabel htmlFor="vol-content">File Content</FieldLabel>
                  <textarea
                    id="vol-content"
                    rows={6}
                    className="w-full min-w-0 rounded-none border border-input bg-transparent px-2.5 py-1.5 font-mono text-xs transition-colors outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-1 focus-visible:ring-ring disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30"
                    placeholder="Paste config file contents…"
                    value={volContent}
                    onChange={(e) => setVolContent(e.target.value)}
                  />
                </Field>
              )}
              <div className="flex items-center justify-between pt-1">
                <label
                  htmlFor="vol-ro"
                  className="text-xs font-medium text-foreground"
                >
                  Read-only mount
                </label>
                <Switch
                  id="vol-ro"
                  checked={volReadOnly}
                  onCheckedChange={setVolReadOnly}
                />
              </div>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setVolumeDialogOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" size="sm" disabled={savingVolume}>
                {savingVolume && <Spinner data-icon="inline-start" />}
                Save Mount
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* Link Service Dialog */}
      <Dialog open={linkDialogOpen} onOpenChange={setLinkDialogOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Link Managed Service</DialogTitle>
            <DialogDescription>
              Injects the service&apos;s internal Docker connection URL into
              runtime env vars (unless overridden by an explicit env var of the
              same key).
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleCreateLink} className="flex flex-col gap-3">
            <FieldGroup>
              <Field>
                <FieldLabel>Managed Service</FieldLabel>
                <Select
                  value={selectedServiceId}
                  onValueChange={(v) => {
                    if (typeof v === "string") {
                      setSelectedServiceId(v)
                      const svc = services.find((s) => s.id === v)
                      if (svc) setLinkEnvKey(defaultEnvKey(svc.kind))
                    }
                  }}
                >
                  <SelectTrigger>
                    <SelectValue placeholder="Select a service" />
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
                <FieldLabel htmlFor="link-env-key">
                  Environment Variable Key
                </FieldLabel>
                <Input
                  id="link-env-key"
                  placeholder="DATABASE_URL"
                  className="font-mono"
                  value={linkEnvKey}
                  onChange={(e) => setLinkEnvKey(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setLinkDialogOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" size="sm" disabled={savingLink}>
                {savingLink && <Spinner data-icon="inline-start" />}
                Link Service
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  )
}
