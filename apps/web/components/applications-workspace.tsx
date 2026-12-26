"use client"

import * as React from "react"
import Link from "next/link"
import { useSearchParams } from "next/navigation"
import {
  BoxIcon,
  FolderIcon,
  FolderOpenIcon,
  FolderPlusIcon,
  LayersIcon,
  LayoutTemplateIcon,
  MoreHorizontalIcon,
  PencilIcon,
  PlusIcon,
  ServerIcon,
  Trash2Icon,
} from "lucide-react"

import { AppDetailPanel } from "@/components/app-detail-panel"
import { AppTemplatesDialog } from "@/components/app-templates-dialog"
import { ProjectEnvironmentsDialog } from "@/components/project-environments-dialog"
import { ProjectCanvas } from "@/components/project-canvas"
import { StatusSkeleton, TableCardSkeleton } from "@/components/loading-states"
import { PageHeader } from "@/components/layout/page-header"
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
import { Card, CardContent } from "@/components/ui/card"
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
import { Separator } from "@/components/ui/separator"
import { Skeleton } from "@/components/ui/skeleton"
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
import type {
  ApplicationRecord,
  DeploymentRecord,
  EnvironmentRecord,
  ManagedServiceRecord,
  ProjectRecord,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

interface ComposeServiceSummary {
  name: string
  container_id?: string | null
}

interface AppTelemetry {
  status: string
  statusLabel?: string
  cpuPercent: number | null
  memoryLabel: string | null
}

const BINARY_UNITS = new Map([
  ["b", 1],
  ["kib", 1024],
  ["mib", 1024 ** 2],
  ["gib", 1024 ** 3],
  ["tib", 1024 ** 4],
  ["kb", 1000],
  ["mb", 1000 ** 2],
  ["gb", 1000 ** 3],
  ["tb", 1000 ** 4],
])

function parseMemoryUsage(value: string | undefined): {
  bytes: number | null
  label: string | null
} {
  const used = value?.split("/")[0]?.trim()
  if (!used) return { bytes: null, label: null }
  const match = used.match(/^(\d+(?:\.\d+)?)\s*([a-z]+)$/i)
  if (!match) return { bytes: null, label: used }
  const multiplier = BINARY_UNITS.get(match[2].toLowerCase())
  const num = Number(match[1])
  if (!Number.isFinite(num) || multiplier === undefined) {
    return { bytes: null, label: used }
  }
  return { bytes: num * multiplier, label: `${num} ${match[2]}` }
}

function formatMemoryBytes(bytes: number): string {
  if (bytes < 1024) return `${Math.round(bytes)} B`
  const units = ["KiB", "MiB", "GiB", "TiB"]
  let value = bytes / 1024
  let unitIndex = 0
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024
    unitIndex += 1
  }
  const formatted = value >= 100 ? value.toFixed(0) : value.toFixed(1)
  return `${Number(formatted)} ${units[unitIndex]}`
}

async function fetchContainerStats(
  appId: string,
  signal: AbortSignal,
  service?: string
): Promise<{
  cpu: number
  memBytes: number | null
  memLabel: string | null
} | null> {
  const query = service ? `?service=${encodeURIComponent(service)}` : ""
  const response = await fetch(
    `/api/upberth/applications/${appId}/container/stats${query}`,
    { method: "POST", signal }
  )
  const result = await response.json().catch(() => null)
  if (!response.ok || !result?.success || typeof result.output !== "string") {
    return null
  }
  try {
    const stats = JSON.parse(result.output) as {
      CPUPerc?: string
      MemUsage?: string
      PIDs?: string
    }
    const cpu = Number.parseFloat(stats.CPUPerc ?? "")
    const pids = Number.parseInt(stats.PIDs ?? "", 10)
    if (!Number.isFinite(cpu) || pids === 0) return null
    const mem = parseMemoryUsage(stats.MemUsage)
    return { cpu, memBytes: mem.bytes, memLabel: mem.label }
  } catch {
    return null
  }
}

async function fetchLatestDeploymentStatus(
  appId: string,
  signal: AbortSignal
): Promise<{ status: string; statusLabel?: string }> {
  const response = await fetch(
    `/api/upberth/applications/${appId}/deployments`,
    { cache: "no-store", signal }
  )
  if (!response.ok) {
    return { status: "offline", statusLabel: "Stopped" }
  }
  const deployments = (await response
    .json()
    .catch(() => [])) as DeploymentRecord[]
  const latest = deployments[0]
  if (!latest) {
    return { status: "idle", statusLabel: "Not deployed" }
  }
  if (latest.status === "running") {
    return { status: "offline", statusLabel: "Stopped" }
  }
  return { status: latest.status }
}

async function fetchAppTelemetry(
  app: ApplicationRecord,
  signal: AbortSignal
): Promise<AppTelemetry> {
  if (!app.node_id) {
    return {
      status: "unassigned",
      statusLabel: "Unassigned",
      cpuPercent: null,
      memoryLabel: null,
    }
  }

  if (!app.active_deployment_id) {
    const deployment = await fetchLatestDeploymentStatus(app.id, signal)
    return {
      ...deployment,
      cpuPercent: null,
      memoryLabel: null,
    }
  }

  if (app.build_strategy === "compose") {
    const response = await fetch(
      `/api/upberth/applications/${app.id}/compose-services?include_stopped=true`,
      { cache: "no-store", signal }
    )
    if (response.ok) {
      const services = (await response
        .json()
        .catch(() => [])) as ComposeServiceSummary[]
      const running = services.filter((s) => Boolean(s.container_id))
      if (running.length > 0) {
        const statsList = await Promise.all(
          running.map((service) =>
            fetchContainerStats(app.id, signal, service.name).catch(() => null)
          )
        )
        const valid = statsList.filter(
          (item): item is NonNullable<typeof item> => item !== null
        )
        const totalCpu =
          valid.length > 0
            ? valid.reduce((sum, item) => sum + item.cpu, 0)
            : null
        const memBytesValues = valid
          .map((item) => item.memBytes)
          .filter((value): value is number => value !== null)
        const totalMemLabel =
          memBytesValues.length > 0
            ? formatMemoryBytes(
                memBytesValues.reduce((sum, value) => sum + value, 0)
              )
            : (valid[0]?.memLabel ?? null)
        const isPartial =
          services.length > 0 && running.length < services.length
        return {
          status: isPartial ? "degraded" : "running",
          statusLabel: isPartial
            ? `${running.length}/${services.length} running`
            : "Running",
          cpuPercent: totalCpu,
          memoryLabel: totalMemLabel,
        }
      }
    }
    const deployment = await fetchLatestDeploymentStatus(app.id, signal)
    return {
      ...deployment,
      cpuPercent: null,
      memoryLabel: null,
    }
  }

  const stats = await fetchContainerStats(app.id, signal).catch(() => null)
  if (stats) {
    return {
      status: "running",
      statusLabel: "Running",
      cpuPercent: stats.cpu,
      memoryLabel: stats.memLabel,
    }
  }

  const deployment = await fetchLatestDeploymentStatus(app.id, signal)
  return {
    ...deployment,
    cpuPercent: null,
    memoryLabel: null,
  }
}

function useProjectAppTelemetry(apps: ApplicationRecord[], enabled: boolean) {
  const [telemetryById, setTelemetryById] = React.useState<
    Record<string, AppTelemetry>
  >({})

  const appSignature = apps
    .map(
      (a) =>
        `${a.id}:${a.node_id ?? ""}:${a.active_deployment_id ?? ""}:${a.build_strategy}`
    )
    .join("|")

  React.useEffect(() => {
    if (!enabled || apps.length === 0) return

    let controller: AbortController | null = null

    async function refreshAll() {
      if (document.hidden) return
      controller?.abort()
      controller = new AbortController()
      const { signal } = controller

      const entries = await Promise.all(
        apps.map(async (app) => {
          try {
            const data = await fetchAppTelemetry(app, signal)
            return [app.id, data] as const
          } catch {
            return null
          }
        })
      )
      if (signal.aborted) return
      setTelemetryById((prev) => {
        const next = { ...prev }
        for (const entry of entries) {
          if (entry) next[entry[0]] = entry[1]
        }
        return next
      })
    }

    void refreshAll()
    const timer = window.setInterval(() => {
      void refreshAll()
    }, 15_000)

    const onFocus = () => {
      void refreshAll()
    }
    window.addEventListener("focus", onFocus)

    return () => {
      controller?.abort()
      if (timer !== undefined) window.clearInterval(timer)
      window.removeEventListener("focus", onFocus)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, appSignature])

  return telemetryById
}

export function ApplicationsWorkspace({
  canDeploy,
  projects,
  apps,
  nodes,
  services,
  servicesStatus,
  workspaceLoading = false,
  selectedProjectId,
  selectedAppId,
  onSelectProject,
  onSelectApp,
  onOpenNewProject,
  onOpenNewApp,
  onProjectUpdated,
  onProjectDeleted,
  onAppDeleted,
  onRefreshApps,
}: {
  canDeploy: boolean
  projects: ProjectRecord[]
  apps: ApplicationRecord[]
  nodes: NodeSnapshot[]
  services: ManagedServiceRecord[]
  servicesStatus: "loading" | "ready" | "error"
  workspaceLoading?: boolean
  selectedProjectId: string | null
  selectedAppId: string | null
  onSelectProject: (projectId: string) => void
  onSelectApp: (app: ApplicationRecord) => void
  onOpenNewProject: () => void
  onOpenNewApp: (projectId?: string) => void
  onProjectUpdated: (project: ProjectRecord) => void
  onProjectDeleted: (projectId: string) => void
  onAppDeleted: (deletedId: string) => void
  onRefreshApps?: () => void
}) {
  const [actionProject, setActionProject] =
    React.useState<ProjectRecord | null>(null)
  const [editOpen, setEditOpen] = React.useState(false)
  const [editName, setEditName] = React.useState("")
  const [editDesc, setEditDesc] = React.useState("")
  const [editError, setEditError] = React.useState<string | null>(null)
  const [savingEdit, setSavingEdit] = React.useState(false)

  const [deleteOpen, setDeleteOpen] = React.useState(false)
  const [deleteError, setDeleteError] = React.useState<string | null>(null)
  const [deleting, setDeleting] = React.useState(false)
  const [templatesOpen, setTemplatesOpen] = React.useState(false)
  const [environmentsOpen, setEnvironmentsOpen] = React.useState(false)
  const search = useSearchParams()
  const [environmentData, setEnvironmentData] = React.useState<{
    projectId: string
    environments: EnvironmentRecord[]
  } | null>(null)
  const [envByProject, setEnvByProject] = React.useState<
    Record<string, string>
  >({})
  const selectedApp = apps.find((a) => a.id === selectedAppId) ?? null
  const effectiveProjectId =
    selectedApp?.project_id ?? selectedProjectId ?? projects[0]?.id ?? null
  const selectedProject =
    projects.find((p) => p.id === effectiveProjectId) ?? null

  const projectEnvs =
    environmentData?.projectId === effectiveProjectId
      ? environmentData.environments
      : []
  const requestedEnv =
    search.get("environment") ??
    (effectiveProjectId ? envByProject[effectiveProjectId] : null) ??
    "all"
  const envFilter = projectEnvs.some((env) => env.id === requestedEnv)
    ? requestedEnv
    : "all"
  const query = search.get("q") ?? ""
  const term = query.trim().toLowerCase()
  const reverse = search.get("sort") === "desc"
  const canvasView = search.get("view") === "canvas"
  function setFilter(name: string, value: string) {
    const url = new URL(window.location.href)
    if (value) url.searchParams.set(name, value)
    else url.searchParams.delete(name)
    window.history.replaceState(null, "", url)
  }
  function setEnvFilter(value: string) {
    if (!effectiveProjectId) return
    setEnvByProject((previous) => ({
      ...previous,
      [effectiveProjectId]: value,
    }))
    setFilter("environment", value)
  }
  const byName = (a: { name: string }, b: { name: string }) =>
    (reverse ? -1 : 1) * a.name.localeCompare(b.name)
  const projectApps = selectedProject
    ? apps
        .filter(
          (app) =>
            app.project_id === selectedProject.id &&
            (envFilter === "all" || app.environment_id === envFilter) &&
            app.name.toLowerCase().includes(term)
        )
        .sort(byName)
    : []
  const projectServices = selectedProject
    ? services
        .filter(
          (service) =>
            service.project_id === selectedProject.id &&
            service.name.toLowerCase().includes(term)
        )
        .sort(byName)
    : []

  const envNameById = new Map(projectEnvs.map((env) => [env.id, env.name]))

  React.useEffect(() => {
    if (!selectedProject) return
    let active = true
    fetch(`/api/upberth/projects/${selectedProject.id}/environments`, {
      cache: "no-store",
    })
      .then((r) =>
        r.ok
          ? (r.json() as Promise<{ environments: EnvironmentRecord[] }>)
          : null
      )
      .then((data) => {
        if (active && data)
          setEnvironmentData({
            projectId: selectedProject.id,
            environments: data.environments ?? [],
          })
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [selectedProject])

  const telemetryById = useProjectAppTelemetry(
    projectApps,
    !selectedApp && projectApps.length > 0
  )

  const nodeNameById = React.useMemo(() => {
    const map = new Map<string, string>()
    for (const node of nodes) {
      map.set(node.node_id, node.node_name)
    }
    return map
  }, [nodes])

  function openEditDialog(project: ProjectRecord) {
    setActionProject(project)
    setEditName(project.name)
    setEditDesc(project.description)
    setEditError(null)
    setEditOpen(true)
  }

  function openDeleteDialog(project: ProjectRecord) {
    setActionProject(project)
    setDeleteError(null)
    setDeleteOpen(true)
  }

  const actionProjectAppsCount = actionProject
    ? apps.filter((a) => a.project_id === actionProject.id).length
    : 0

  async function handleSaveProject(e: React.FormEvent) {
    e.preventDefault()
    if (!actionProject) return
    setSavingEdit(true)
    setEditError(null)
    try {
      const res = await fetch(`/api/upberth/projects/${actionProject.id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: editName.trim(),
          description: editDesc.trim(),
        }),
      })
      if (!res.ok) {
        const err = (await res.json().catch(() => ({}))) as { error?: string }
        setEditError(err.error ?? "Failed to update project")
        return
      }
      const updated = (await res.json()) as ProjectRecord
      onProjectUpdated(updated)
      setEditOpen(false)
      toast.add({
        type: "success",
        title: "Project updated",
        description: updated.name,
      })
    } finally {
      setSavingEdit(false)
    }
  }

  async function handleDeleteProject() {
    if (!actionProject) return
    setDeleting(true)
    setDeleteError(null)
    try {
      const res = await fetch(`/api/upberth/projects/${actionProject.id}`, {
        method: "DELETE",
      })
      if (!res.ok) {
        const err = (await res.json().catch(() => ({}))) as { error?: string }
        setDeleteError(err.error ?? "Failed to delete project")
        return
      }
      const deletedName = actionProject.name
      onProjectDeleted(actionProject.id)
      setDeleteOpen(false)
      toast.add({
        type: "success",
        title: "Project deleted",
        description: deletedName,
      })
    } finally {
      setDeleting(false)
    }
  }

  return (
    <div
      className={cn(
        "flex flex-col gap-5",
        selectedApp && "md:min-h-0 md:flex-1"
      )}
    >
      {!selectedApp && (
        <PageHeader
          title="Projects"
          actions={
            projects.length > 0 && canDeploy ? (
              <>
                <Button size="sm" variant="outline" onClick={onOpenNewProject}>
                  <FolderPlusIcon data-icon="inline-start" />
                  New Project
                </Button>
                {selectedProject && (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => setEnvironmentsOpen(true)}
                  >
                    <LayersIcon data-icon="inline-start" />
                    Environments
                  </Button>
                )}
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => setTemplatesOpen(true)}
                >
                  <LayoutTemplateIcon data-icon="inline-start" />
                  Templates
                </Button>
                <Button
                  size="sm"
                  onClick={() => onOpenNewApp(selectedProject?.id)}
                >
                  <PlusIcon data-icon="inline-start" />
                  New Application
                </Button>
              </>
            ) : null
          }
        />
      )}

      {!selectedApp && <Separator />}

      {workspaceLoading && projects.length === 0 ? (
        <div
          className="flex flex-col gap-6 md:flex-row md:items-start"
          role="status"
          aria-label="Loading applications…"
        >
          <aside className="flex w-full shrink-0 flex-col gap-2 md:w-60 md:border-r md:pr-4">
            <Skeleton className="h-4 w-24" />
            <Skeleton className="h-8 w-full" />
            <Skeleton className="ml-3 h-7 w-4/5" />
          </aside>
          <div className="flex min-w-0 flex-1 flex-col gap-4">
            <Skeleton className="h-5 w-32" />
            <TableCardSkeleton
              headers={[
                "Application",
                "Status",
                "Metrics",
                "Source",
                "Node",
                "Port",
              ]}
              columns={["text", "status", "mono", "mono", "text", "short"]}
              rows={3}
              label="Loading applications…"
            />
          </div>
        </div>
      ) : projects.length === 0 ? (
        <Empty className="border">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <FolderPlusIcon />
            </EmptyMedia>
            <EmptyTitle>No projects yet</EmptyTitle>
            <EmptyDescription>
              Create your first project to group applications, environments, and
              deployments.
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button size="sm" onClick={onOpenNewProject}>
              <FolderPlusIcon data-icon="inline-start" />
              New Project
            </Button>
          </EmptyContent>
        </Empty>
      ) : (
        <div
          className={cn(
            "flex flex-col gap-6 md:flex-row",
            selectedApp ? "md:min-h-0 md:flex-1" : "md:items-start"
          )}
        >
          <aside
            className={cn(
              "w-full shrink-0 md:w-60 md:border-r md:pr-4",
              selectedApp && "hidden md:block md:overflow-y-auto"
            )}
          >
            <div className="mb-2 flex items-center justify-between px-1">
              <span className="text-xs font-medium text-muted-foreground">
                Projects ({projects.length})
              </span>
              <Button
                size="icon-xs"
                variant="ghost"
                title="New Project"
                onClick={onOpenNewProject}
              >
                <PlusIcon />
                <span className="sr-only">New Project</span>
              </Button>
            </div>

            <nav
              aria-label="Projects and applications"
              className="flex flex-col gap-1"
            >
              {projects.map((project) => {
                const appsInProject = apps.filter(
                  (a) => a.project_id === project.id
                )
                const isProjectSelected =
                  selectedProject?.id === project.id && !selectedApp
                const isProjectActiveBranch = selectedProject?.id === project.id

                return (
                  <div key={project.id} className="flex flex-col gap-0.5">
                    <div
                      className={cn(
                        "flex w-full min-w-0 items-center justify-between gap-1 transition-colors hover:bg-muted hover:text-foreground",
                        isProjectSelected
                          ? "bg-accent font-medium text-accent-foreground md:border-l-2 md:border-primary"
                          : isProjectActiveBranch
                            ? "font-medium text-foreground"
                            : "text-muted-foreground"
                      )}
                    >
                      <button
                        type="button"
                        aria-current={isProjectSelected ? "page" : undefined}
                        onClick={() => onSelectProject(project.id)}
                        className="flex min-w-0 flex-1 items-center gap-2 py-2 pl-2.5 text-left text-xs"
                      >
                        {isProjectActiveBranch ? (
                          <FolderOpenIcon className="size-4 shrink-0" />
                        ) : (
                          <FolderIcon className="size-4 shrink-0" />
                        )}
                        <span className="truncate">{project.name}</span>
                      </button>

                      <DropdownMenu>
                        <DropdownMenuTrigger
                          render={
                            <Button
                              size="icon-xs"
                              variant="ghost"
                              className="mr-1 shrink-0"
                              aria-label={`Actions for ${project.name}`}
                            />
                          }
                        >
                          <MoreHorizontalIcon />
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end" className="min-w-40">
                          <DropdownMenuGroup>
                            <DropdownMenuItem
                              onClick={() => openEditDialog(project)}
                            >
                              <PencilIcon />
                              <span>Edit Project</span>
                            </DropdownMenuItem>
                          </DropdownMenuGroup>
                          <DropdownMenuSeparator />
                          <DropdownMenuGroup>
                            <DropdownMenuItem
                              variant="destructive"
                              onClick={() => openDeleteDialog(project)}
                            >
                              <Trash2Icon />
                              <span>Delete Project</span>
                            </DropdownMenuItem>
                          </DropdownMenuGroup>
                        </DropdownMenuContent>
                      </DropdownMenu>
                    </div>

                    {appsInProject.length > 0 && (
                      <div className="ml-3 flex flex-col gap-0.5 border-l pl-2.5">
                        {appsInProject.map((app) => {
                          const isAppSelected = selectedApp?.id === app.id
                          return (
                            <button
                              key={app.id}
                              type="button"
                              aria-current={isAppSelected ? "page" : undefined}
                              onClick={() => onSelectApp(app)}
                              className={cn(
                                "flex items-center justify-between gap-2 px-2 py-1.5 text-left text-xs transition-colors hover:bg-muted hover:text-foreground",
                                isAppSelected
                                  ? "bg-accent font-medium text-accent-foreground"
                                  : "text-muted-foreground"
                              )}
                            >
                              <span className="flex min-w-0 items-center gap-1.5">
                                <BoxIcon className="size-3.5 shrink-0" />
                                <span className="truncate">{app.name}</span>
                              </span>
                            </button>
                          )
                        })}
                      </div>
                    )}
                  </div>
                )
              })}
            </nav>
          </aside>

          <div className="flex min-w-0 flex-1 flex-col gap-4">
            {selectedApp ? (
              <AppDetailPanel
                key={selectedApp.id}
                app={selectedApp}
                canDeploy={canDeploy}
                environmentName={envNameById.get(selectedApp.environment_id)}
                node={
                  selectedApp.node_id
                    ? (nodes.find((n) => n.node_id === selectedApp.node_id) ??
                      null)
                    : null
                }
                nodes={nodes}
                nodeName={
                  selectedApp.node_id
                    ? (nodeNameById.get(selectedApp.node_id) ?? null)
                    : null
                }
                onAppDeleted={onAppDeleted}
                onRefreshApps={onRefreshApps}
              />
            ) : selectedProject ? (
              <>
                <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
                  <div className="flex min-w-0 flex-col gap-1">
                    <h2 className="truncate font-heading text-base font-semibold tracking-tight">
                      {selectedProject.name}
                    </h2>
                    {selectedProject.description && (
                      <p className="text-xs text-muted-foreground">
                        {selectedProject.description}
                      </p>
                    )}
                  </div>
                  {projectEnvs.length > 1 && (
                    <div className="flex flex-wrap items-center gap-1">
                      <Button
                        size="xs"
                        variant={envFilter === "all" ? "default" : "outline"}
                        onClick={() => setEnvFilter("all")}
                      >
                        All
                      </Button>
                      {projectEnvs.map((env) => (
                        <Button
                          key={env.id}
                          size="xs"
                          variant={envFilter === env.id ? "default" : "outline"}
                          onClick={() => setEnvFilter(env.id)}
                        >
                          {env.name}
                        </Button>
                      ))}
                    </div>
                  )}
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <div
                    role="group"
                    aria-label="Project view"
                    className="flex gap-1"
                  >
                    <Button
                      size="sm"
                      aria-pressed={!canvasView}
                      variant={canvasView ? "outline" : "default"}
                      onClick={() => setFilter("view", "")}
                    >
                      Table
                    </Button>
                    <Button
                      size="sm"
                      aria-pressed={canvasView}
                      variant={canvasView ? "default" : "outline"}
                      onClick={() => setFilter("view", "canvas")}
                    >
                      Canvas
                    </Button>
                  </div>
                  <Input
                    aria-label="Search project resources"
                    placeholder="Search resources"
                    value={query}
                    onChange={(event) => setFilter("q", event.target.value)}
                    className="w-full sm:max-w-xs"
                  />
                  <Select
                    value={reverse ? "desc" : "asc"}
                    onValueChange={(value) =>
                      setFilter("sort", value === "desc" ? "desc" : "")
                    }
                  >
                    <SelectTrigger aria-label="Sort resources">
                      <SelectValue>
                        {reverse ? "Name Z–A" : "Name A–Z"}
                      </SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        <SelectItem value="asc">Name A–Z</SelectItem>
                        <SelectItem value="desc">Name Z–A</SelectItem>
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                  {(query || envFilter !== "all") && (
                    <Button
                      size="sm"
                      variant="ghost"
                      onClick={() => {
                        const url = new URL(window.location.href)
                        url.searchParams.delete("q")
                        url.searchParams.set("environment", "all")
                        if (effectiveProjectId)
                          setEnvByProject((previous) => ({
                            ...previous,
                            [effectiveProjectId]: "all",
                          }))
                        window.history.replaceState(null, "", url)
                      }}
                    >
                      Clear filters
                    </Button>
                  )}
                </div>

                {canvasView ? (
                  <ProjectCanvas
                    key={selectedProject.id}
                    apps={projectApps}
                    services={projectServices}
                    project={selectedProject}
                  />
                ) : (
                  <>
                    {workspaceLoading && projectApps.length === 0 ? (
                      <TableCardSkeleton
                        headers={[
                          "Application",
                          "Status",
                          "Metrics",
                          "Source",
                          "Node",
                          "Port",
                        ]}
                        columns={[
                          "text",
                          "status",
                          "mono",
                          "mono",
                          "text",
                          "short",
                        ]}
                        rows={3}
                        label="Loading applications…"
                      />
                    ) : projectApps.length === 0 ? (
                      <Empty className="border">
                        <EmptyHeader>
                          <EmptyMedia variant="icon">
                            <BoxIcon />
                          </EmptyMedia>
                          <EmptyTitle>
                            No applications in {selectedProject.name}
                          </EmptyTitle>
                          <EmptyDescription>
                            Add an application to deploy via Dockerfile, Docker
                            Compose, or a prebuilt container image.
                          </EmptyDescription>
                        </EmptyHeader>
                        <EmptyContent>
                          <Button
                            size="sm"
                            variant="outline"
                            onClick={() => onOpenNewApp(selectedProject.id)}
                          >
                            <PlusIcon data-icon="inline-start" />
                            Add Application
                          </Button>
                        </EmptyContent>
                      </Empty>
                    ) : (
                      <Card>
                        <CardContent className="pt-2">
                          <Table>
                            <TableHeader>
                              <TableRow>
                                <TableHead>Application</TableHead>
                                <TableHead>Status</TableHead>
                                <TableHead className="hidden lg:table-cell">
                                  Metrics
                                </TableHead>
                                <TableHead className="hidden md:table-cell">
                                  Source
                                </TableHead>
                                <TableHead className="hidden sm:table-cell">
                                  Node
                                </TableHead>
                                <TableHead className="hidden sm:table-cell">
                                  Port
                                </TableHead>
                              </TableRow>
                            </TableHeader>
                            <TableBody>
                              {projectApps.map((app) => {
                                const telemetry = telemetryById[app.id]
                                const hasMetrics =
                                  telemetry &&
                                  (telemetry.cpuPercent !== null ||
                                    telemetry.memoryLabel !== null)
                                return (
                                  <TableRow
                                    key={app.id}
                                    className="cursor-pointer"
                                    onClick={() => onSelectApp(app)}
                                  >
                                    <TableCell className="font-medium">
                                      <div className="flex min-w-0 flex-col">
                                        <div className="flex items-center gap-2">
                                          <button
                                            type="button"
                                            onClick={(e) => {
                                              e.stopPropagation()
                                              onSelectApp(app)
                                            }}
                                            className="w-fit rounded-none text-left font-medium underline-offset-4 hover:underline focus-visible:underline focus-visible:ring-1 focus-visible:ring-ring focus-visible:outline-none"
                                          >
                                            {app.name}
                                          </button>
                                          {projectEnvs.length > 1 &&
                                            envNameById.get(
                                              app.environment_id
                                            ) && (
                                              <Badge
                                                variant="outline"
                                                className="text-[10px]"
                                              >
                                                {envNameById.get(
                                                  app.environment_id
                                                )}
                                              </Badge>
                                            )}
                                        </div>
                                        <span className="truncate font-mono text-xs font-normal text-muted-foreground sm:hidden">
                                          :{app.container_port}
                                        </span>
                                      </div>
                                    </TableCell>
                                    <TableCell>
                                      {telemetry ? (
                                        <StatusIndicator
                                          status={telemetry.status}
                                          label={telemetry.statusLabel}
                                        />
                                      ) : (
                                        <StatusSkeleton label="Checking status…" />
                                      )}
                                    </TableCell>
                                    <TableCell className="hidden font-mono text-xs text-muted-foreground tabular-nums lg:table-cell">
                                      {hasMetrics ? (
                                        <span className="inline-flex items-center gap-2 whitespace-nowrap">
                                          {telemetry.cpuPercent !== null && (
                                            <span>
                                              {telemetry.cpuPercent.toFixed(1)}%
                                              CPU
                                            </span>
                                          )}
                                          {telemetry.cpuPercent !== null &&
                                            telemetry.memoryLabel !== null && (
                                              <span aria-hidden="true">·</span>
                                            )}
                                          {telemetry.memoryLabel !== null && (
                                            <span>{telemetry.memoryLabel}</span>
                                          )}
                                        </span>
                                      ) : (
                                        "—"
                                      )}
                                    </TableCell>
                                    <TableCell className="hidden max-w-xs truncate font-mono text-xs text-muted-foreground md:table-cell">
                                      {app.image ??
                                        app.github_repo_full_name ??
                                        app.git_repository ??
                                        "—"}
                                    </TableCell>
                                    <TableCell className="hidden text-muted-foreground sm:table-cell">
                                      <span className="inline-flex items-center gap-1.5">
                                        <ServerIcon className="size-3.5 shrink-0" />
                                        {app.node_id
                                          ? (nodeNameById.get(app.node_id) ??
                                            "Assigned")
                                          : "Unassigned"}
                                      </span>
                                    </TableCell>
                                    <TableCell className="hidden font-mono text-xs text-muted-foreground tabular-nums sm:table-cell">
                                      :{app.container_port}
                                    </TableCell>
                                  </TableRow>
                                )
                              })}
                            </TableBody>
                          </Table>
                        </CardContent>
                      </Card>
                    )}
                    <section
                      aria-labelledby="project-services"
                      className="border"
                    >
                      <div className="border-b px-4 py-3">
                        <h3
                          id="project-services"
                          className="font-heading text-sm font-semibold"
                        >
                          Project services
                        </h3>
                        <p className="text-xs text-muted-foreground">
                          Services belong to this project across environments.
                        </p>
                      </div>
                      {servicesStatus === "loading" ? (
                        <TableCardSkeleton
                          headers={["Service", "Type", "Status", "Node"]}
                          columns={["text", "text", "status", "text"]}
                        />
                      ) : servicesStatus === "error" ? (
                        <p className="p-4 text-sm text-muted-foreground">
                          Unable to load project services. Refresh the workspace
                          to retry.
                        </p>
                      ) : projectServices.length === 0 ? (
                        <p className="p-4 text-sm text-muted-foreground">
                          {query
                            ? "No services match your search."
                            : "No services assigned to this project."}
                        </p>
                      ) : (
                        <Table>
                          <TableHeader>
                            <TableRow>
                              <TableHead>Service</TableHead>
                              <TableHead>Type</TableHead>
                              <TableHead>Status</TableHead>
                              <TableHead className="hidden sm:table-cell">
                                Node
                              </TableHead>
                            </TableRow>
                          </TableHeader>
                          <TableBody>
                            {projectServices.map((service) => (
                              <TableRow key={service.id}>
                                <TableCell>
                                  <Link
                                    href={`/services/${service.id}`}
                                    className="underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-ring"
                                  >
                                    {service.name}
                                  </Link>
                                </TableCell>
                                <TableCell>{service.kind}</TableCell>
                                <TableCell>
                                  <StatusIndicator status={service.status} />
                                </TableCell>
                                <TableCell className="hidden sm:table-cell">
                                  {service.node_id
                                    ? (nodeNameById.get(service.node_id) ??
                                      "Assigned")
                                    : "Unassigned"}
                                </TableCell>
                              </TableRow>
                            ))}
                          </TableBody>
                        </Table>
                      )}
                    </section>
                  </>
                )}
              </>
            ) : null}
          </div>
        </div>
      )}

      <Dialog
        open={editOpen}
        onOpenChange={(open) => {
          setEditOpen(open)
          if (!open) setEditError(null)
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Edit Project</DialogTitle>
            <DialogDescription>
              Update the project name or description.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleSaveProject} className="flex flex-col gap-4">
            {editError && (
              <Alert variant="destructive">
                <AlertTitle>Error</AlertTitle>
                <AlertDescription>{editError}</AlertDescription>
              </Alert>
            )}
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="edit-proj-name">Name</FieldLabel>
                <Input
                  id="edit-proj-name"
                  required
                  value={editName}
                  onChange={(e) => setEditName(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="edit-proj-desc">Description</FieldLabel>
                <Input
                  id="edit-proj-desc"
                  placeholder="Production services"
                  value={editDesc}
                  onChange={(e) => setEditDesc(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button type="submit" size="sm" disabled={savingEdit}>
                {savingEdit && <Spinner data-icon="inline-start" />}
                {savingEdit ? "Saving…" : "Save Changes"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <AlertDialog
        open={deleteOpen}
        onOpenChange={(open) => {
          setDeleteOpen(open)
          if (!open) setDeleteError(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Delete project &ldquo;{actionProject?.name}&rdquo;?
            </AlertDialogTitle>
            <AlertDialogDescription>
              {actionProjectAppsCount > 0
                ? `This project still contains ${actionProjectAppsCount} application(s). Delete those applications before deleting this project.`
                : "This permanently deletes the project and its default environment. This action cannot be undone."}
            </AlertDialogDescription>
          </AlertDialogHeader>
          {deleteError && (
            <Alert variant="destructive">
              <AlertTitle>Cannot delete project</AlertTitle>
              <AlertDescription>{deleteError}</AlertDescription>
            </Alert>
          )}
          <AlertDialogFooter>
            <AlertDialogCancel size="sm" disabled={deleting}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              size="sm"
              variant="destructive"
              disabled={deleting || actionProjectAppsCount > 0}
              onClick={() => void handleDeleteProject()}
            >
              {deleting && <Spinner data-icon="inline-start" />}
              {deleting ? "Deleting…" : "Delete Project"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AppTemplatesDialog
        open={templatesOpen}
        onOpenChange={setTemplatesOpen}
        projects={projects}
        defaultProjectId={selectedProject?.id}
        nodes={nodes}
        onDeployed={(res) => {
          onRefreshApps?.()
          onSelectApp(res.application)
        }}
      />

      <ProjectEnvironmentsDialog
        open={environmentsOpen}
        onOpenChange={setEnvironmentsOpen}
        project={selectedProject}
      />
    </div>
  )
}
