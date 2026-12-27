"use client"

import * as React from "react"
import Link from "next/link"
import { useSearchParams } from "next/navigation"
import {
  FolderPlusIcon,
  LayersIcon,
  LayoutTemplateIcon,
  MoreHorizontalIcon,
  PencilIcon,
  PlusIcon,
  Trash2Icon,
} from "lucide-react"

import { AppDetailPanel } from "@/components/app-detail-panel"
import { PageHeader } from "@/components/layout/page-header"
import { StatusSkeleton, TableCardSkeleton } from "@/components/loading-states"
import { ProjectEnvironmentsDialog } from "@/components/project-environments-dialog"
import { StatusIndicator } from "@/components/status-indicator"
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
import { Badge } from "@/components/ui/badge"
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
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import { toast } from "@/components/ui/toast"
import { DOMAIN_ICONS, getServiceKindIcon } from "@/lib/icons"
import type {
  ApplicationRecord,
  ApplicationServiceLinkRecord,
  DeploymentRecord,
  EnvironmentRecord,
  ManagedServiceRecord,
  ProjectRecord,
} from "@/lib/api-types"
import { appTemplatesHref } from "@/lib/app-template-paths"
import type { NodeSnapshot } from "@/lib/control-plane"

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
  const payload = (await response.json().catch(() => [])) as
    | DeploymentRecord[]
    | { deployments?: DeploymentRecord[] }
  const deployments = Array.isArray(payload)
    ? payload
    : Array.isArray(payload?.deployments)
      ? payload.deployments
      : []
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

  const appsRef = React.useRef(apps)
  React.useEffect(() => {
    appsRef.current = apps
  }, [apps])

  const controllerRef = React.useRef<AbortController | null>(null)
  const refreshAll = React.useCallback(async () => {
    if (!enabled || document.hidden) return
    const currentApps = appsRef.current
    if (currentApps.length === 0) return

    controllerRef.current?.abort()
    const controller = new AbortController()
    controllerRef.current = controller
    const { signal } = controller

    const entries = await Promise.all(
      currentApps.map(async (app) => {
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
  }, [enabled])

  React.useEffect(() => {
    if (!enabled || apps.length === 0) return
    void refreshAll()
    return () => {
      controllerRef.current?.abort()
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, appSignature, refreshAll])

  useLiveInvalidation(
    ["containers", "deployments", "applications", "nodes"],
    () => {
      void refreshAll()
    },
    {
      enabled: enabled && apps.length > 0,
      fallbackIntervalMs: 30_000,
    }
  )

  return telemetryById
}

function useProjectServiceLinks(
  apps: ApplicationRecord[],
  workspaceId: string | null,
  enabled: boolean
) {
  const [linksByApp, setLinksByApp] = React.useState<
    Record<string, ApplicationServiceLinkRecord[]>
  >({})
  const appIds = apps.map((a) => a.id).join(",")

  React.useEffect(() => {
    if (!enabled || !appIds || !workspaceId) return
    const controller = new AbortController()
    const ids = appIds.split(",")

    async function load() {
      const next: Record<string, ApplicationServiceLinkRecord[]> = {}
      for (let i = 0; i < ids.length && !controller.signal.aborted; i += 4) {
        await Promise.all(
          ids.slice(i, i + 4).map(async (id) => {
            try {
              const res = await fetch(
                `/api/upberth/applications/${encodeURIComponent(id)}/service-links`,
                { signal: controller.signal }
              )
              if (!res.ok) return
              const data = (await res.json()) as {
                links: ApplicationServiceLinkRecord[]
              }
              const unique = [
                ...new Map(
                  data.links
                    .filter(
                      (link) =>
                        link.application_id === id &&
                        link.workspace_id === workspaceId
                    )
                    .map((link) => [link.service_id, link])
                ).values(),
              ]
              next[id] = unique
            } catch {
              // Non-blocking enrichment
            }
          })
        )
      }
      if (!controller.signal.aborted) {
        setLinksByApp(next)
      }
    }

    void load()
    return () => controller.abort()
  }, [appIds, workspaceId, enabled])

  return linksByApp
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
  const effectiveProjectId = selectedApp?.project_id ?? selectedProjectId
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
    !selectedApp && Boolean(selectedProject) && projectApps.length > 0
  )

  const linksByApp = useProjectServiceLinks(
    projectApps,
    selectedProject?.workspace_id ?? null,
    !selectedApp && Boolean(selectedProject) && projectApps.length > 0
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

  const ProjectsIcon = DOMAIN_ICONS.projects
  const AppsIcon = DOMAIN_ICONS.applications
  const NodesIcon = DOMAIN_ICONS.nodes
  const ServicesIcon = DOMAIN_ICONS.services

  if (selectedApp) {
    return (
      <div className="flex min-w-0 flex-1 flex-col gap-6 md:min-h-0">
        <AppDetailPanel
          key={selectedApp.id}
          app={selectedApp}
          canDeploy={canDeploy}
          environmentName={envNameById.get(selectedApp.environment_id)}
          node={
            selectedApp.node_id
              ? (nodes.find((n) => n.node_id === selectedApp.node_id) ?? null)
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
      </div>
    )
  }

  return (
    <div className="flex flex-1 flex-col gap-6">
      {!selectedProject ? (
        <>
          <PageHeader
            title="Projects"
            description="Group applications, environments, and linked services."
            actions={
              canDeploy ? (
                <>
                  <Button
                    onClick={
                      projects.length > 0
                        ? () => onOpenNewApp()
                        : onOpenNewProject
                    }
                  >
                    {projects.length > 0 ? (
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
                  {projects.length > 0 && (
                    <DropdownMenu>
                      <DropdownMenuTrigger
                        render={
                          <Button
                            variant="outline"
                            size="icon"
                            aria-label="More project actions"
                          />
                        }
                      >
                        <MoreHorizontalIcon />
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        <DropdownMenuGroup>
                          <DropdownMenuItem onClick={onOpenNewProject}>
                            <FolderPlusIcon />
                            <span>New Project</span>
                          </DropdownMenuItem>
                          <DropdownMenuItem
                            render={<Link href={appTemplatesHref()} />}
                          >
                            <LayoutTemplateIcon />
                            <span>Deploy from Template</span>
                          </DropdownMenuItem>
                        </DropdownMenuGroup>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  )}
                </>
              ) : null
            }
          />

          {workspaceLoading && projects.length === 0 ? (
            <div
              className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3"
              role="status"
              aria-label="Loading projects…"
            >
              {Array.from({ length: 3 }).map((_, idx) => (
                <Card key={idx}>
                  <CardHeader>
                    <Skeleton className="h-5 w-32" />
                    <Skeleton className="h-3.5 w-48" />
                  </CardHeader>
                  <CardContent>
                    <Skeleton className="h-4 w-28" />
                  </CardContent>
                </Card>
              ))}
            </div>
          ) : projects.length === 0 ? (
            <Empty className="min-h-80 border md:max-h-[600px]">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <ProjectsIcon />
                </EmptyMedia>
                <EmptyTitle>No projects yet</EmptyTitle>
                <EmptyDescription>
                  Create your first project to group applications, environments,
                  and deployments.
                </EmptyDescription>
              </EmptyHeader>
              {canDeploy && (
                <EmptyContent>
                  <Button onClick={onOpenNewProject}>
                    <FolderPlusIcon data-icon="inline-start" />
                    New Project
                  </Button>
                </EmptyContent>
              )}
            </Empty>
          ) : (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
              {projects.map((project) => {
                const countApps = apps.filter(
                  (a) => a.project_id === project.id
                ).length
                const countServices = services.filter(
                  (s) => s.project_id === project.id
                ).length
                return (
                  <Card
                    key={project.id}
                    className="group relative h-full transition-colors hover:ring-foreground/25"
                  >
                    <Link
                      href={`/applications/${project.id}`}
                      aria-label={project.name}
                      className="absolute inset-0 z-0 rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
                    />
                    <CardHeader className="pointer-events-none relative z-10">
                      <CardTitle className="flex items-center gap-2 text-base">
                        <ProjectsIcon className="size-4 shrink-0 text-muted-foreground" />
                        <span className="truncate underline-offset-4 group-hover:underline">
                          {project.name}
                        </span>
                      </CardTitle>
                      {project.description && (
                        <CardDescription className="line-clamp-2">
                          {project.description}
                        </CardDescription>
                      )}
                      {canDeploy && (
                        <CardAction className="pointer-events-auto relative z-20">
                          <DropdownMenu>
                            <DropdownMenuTrigger
                              render={
                                <Button
                                  size="icon-sm"
                                  variant="ghost"
                                  aria-label={`Actions for ${project.name}`}
                                />
                              }
                            >
                              <MoreHorizontalIcon />
                            </DropdownMenuTrigger>
                            <DropdownMenuContent align="end">
                              <DropdownMenuGroup>
                                <DropdownMenuItem
                                  onClick={() => onSelectProject(project.id)}
                                >
                                  <ProjectsIcon />
                                  <span>Open Project</span>
                                </DropdownMenuItem>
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
                        </CardAction>
                      )}
                    </CardHeader>
                    <CardFooter className="pointer-events-none relative z-10 mt-auto gap-3 text-xs text-muted-foreground">
                      <span className="inline-flex items-center gap-1.5 tabular-nums">
                        <AppsIcon className="size-3.5" />
                        {countApps} app{countApps === 1 ? "" : "s"}
                      </span>
                      <span className="inline-flex items-center gap-1.5 tabular-nums">
                        <ServicesIcon className="size-3.5" />
                        {countServices} service
                        {countServices === 1 ? "" : "s"}
                      </span>
                    </CardFooter>
                  </Card>
                )
              })}
            </div>
          )}
        </>
      ) : (
        <>
          <PageHeader
            title={selectedProject.name}
            description={selectedProject.description || undefined}
            actions={
              canDeploy ? (
                <>
                  <Button onClick={() => onOpenNewApp(selectedProject.id)}>
                    <PlusIcon data-icon="inline-start" />
                    New Application
                  </Button>
                  <DropdownMenu>
                    <DropdownMenuTrigger
                      render={
                        <Button
                          variant="outline"
                          size="icon"
                          aria-label={`Actions for ${selectedProject.name}`}
                        />
                      }
                    >
                      <MoreHorizontalIcon />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end">
                      <DropdownMenuGroup>
                        <DropdownMenuItem
                          render={<Link href={appTemplatesHref(selectedProject.id)} />}
                        >
                          <LayoutTemplateIcon />
                          <span>Deploy from Template</span>
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          onClick={() => setEnvironmentsOpen(true)}
                        >
                          <LayersIcon />
                          <span>Environments</span>
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          onClick={() => openEditDialog(selectedProject)}
                        >
                          <PencilIcon />
                          <span>Edit Project</span>
                        </DropdownMenuItem>
                        <DropdownMenuItem onClick={onOpenNewProject}>
                          <FolderPlusIcon />
                          <span>New Project</span>
                        </DropdownMenuItem>
                      </DropdownMenuGroup>
                      <DropdownMenuSeparator />
                      <DropdownMenuGroup>
                        <DropdownMenuItem
                          variant="destructive"
                          onClick={() => openDeleteDialog(selectedProject)}
                        >
                          <Trash2Icon />
                          <span>Delete Project</span>
                        </DropdownMenuItem>
                      </DropdownMenuGroup>
                    </DropdownMenuContent>
                  </DropdownMenu>
                </>
              ) : null
            }
          />

          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-1 flex-wrap items-center gap-2">
              <Input
                aria-label="Search project resources"
                placeholder="Search applications and services…"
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
                <SelectTrigger aria-label="Sort resources" className="w-36">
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

            {projectEnvs.length > 1 && (
              <ToggleGroup
                variant="outline"
                size="sm"
                spacing={0}
                value={[envFilter]}
                onValueChange={(next) => {
                  const picked = next[0]
                  if (picked) setEnvFilter(picked)
                }}
              >
                <ToggleGroupItem value="all">All</ToggleGroupItem>
                {projectEnvs.map((env) => (
                  <ToggleGroupItem key={env.id} value={env.id}>
                    {env.name}
                  </ToggleGroupItem>
                ))}
              </ToggleGroup>
            )}
          </div>

          {workspaceLoading && projectApps.length === 0 ? (
            <TableCardSkeleton
              headers={[
                "Application",
                "Status",
                "Linked Services",
                "Metrics",
                "Node",
              ]}
              columns={["text", "status", "badge", "mono", "text"]}
              rows={3}
              label="Loading applications…"
            />
          ) : projectApps.length === 0 ? (
            <Empty className="min-h-64 border">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <AppsIcon />
                </EmptyMedia>
                <EmptyTitle>
                  {query
                    ? "No matching applications"
                    : `No applications in ${selectedProject.name}`}
                </EmptyTitle>
                <EmptyDescription>
                  {query
                    ? "Try clearing your search or choosing another environment."
                    : "Add an application to deploy via Dockerfile, Docker Compose, or a prebuilt container image."}
                </EmptyDescription>
              </EmptyHeader>
              {canDeploy && !query && (
                <EmptyContent>
                  <Button
                    variant="outline"
                    onClick={() => onOpenNewApp(selectedProject.id)}
                  >
                    <PlusIcon data-icon="inline-start" />
                    New Application
                  </Button>
                </EmptyContent>
              )}
            </Empty>
          ) : (
            <Card>
              <CardHeader>
                <CardTitle>Applications</CardTitle>
              </CardHeader>
              <CardContent>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Application</TableHead>
                      <TableHead>Status</TableHead>
                      <TableHead className="hidden lg:table-cell">
                        Linked Services
                      </TableHead>
                      <TableHead className="hidden xl:table-cell">
                        Metrics
                      </TableHead>
                      <TableHead className="hidden md:table-cell">
                        Source
                      </TableHead>
                      <TableHead className="hidden sm:table-cell">
                        Node
                      </TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {projectApps.map((app) => {
                      const telemetry = telemetryById[app.id]
                      const linked = linksByApp[app.id] ?? []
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
                            <div className="flex min-w-0 flex-col gap-0.5">
                              <div className="flex items-center gap-2">
                                <Link
                                  href={`/applications/${app.project_id}/${app.id}`}
                                  onClick={(e) => e.stopPropagation()}
                                  className="w-fit font-medium underline-offset-4 hover:underline"
                                >
                                  {app.name}
                                </Link>
                                {projectEnvs.length > 1 &&
                                  envNameById.get(app.environment_id) && (
                                    <Badge variant="outline">
                                      {envNameById.get(app.environment_id)}
                                    </Badge>
                                  )}
                              </div>
                              <span className="truncate font-mono text-xs font-normal text-muted-foreground">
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
                          <TableCell
                            className="hidden lg:table-cell"
                            onClick={(e) => e.stopPropagation()}
                          >
                            {linked.length > 0 ? (
                              <div className="flex flex-wrap gap-1.5">
                                {linked.map((link) => (
                                  <Link
                                    key={link.service_id}
                                    href={`/services/${link.service_id}`}
                                  >
                                    <Badge
                                      variant="secondary"
                                      className="gap-1 hover:bg-secondary/80"
                                    >
                                      <ServicesIcon />
                                      {link.service_name}
                                    </Badge>
                                  </Link>
                                ))}
                              </div>
                            ) : (
                              <span className="text-xs text-muted-foreground">
                                —
                              </span>
                            )}
                          </TableCell>
                          <TableCell className="hidden font-mono text-xs text-muted-foreground tabular-nums xl:table-cell">
                            {hasMetrics ? (
                              <span className="inline-flex items-center gap-2 whitespace-nowrap">
                                {telemetry.cpuPercent !== null && (
                                  <span>
                                    {telemetry.cpuPercent.toFixed(1)}% CPU
                                  </span>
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
                          <TableCell className="hidden text-sm text-muted-foreground sm:table-cell">
                            <span className="inline-flex items-center gap-1.5">
                              <NodesIcon className="size-3.5 shrink-0" />
                              {app.node_id
                                ? (nodeNameById.get(app.node_id) ?? "Assigned")
                                : "Unassigned"}
                            </span>
                          </TableCell>
                        </TableRow>
                      )
                    })}
                  </TableBody>
                </Table>
              </CardContent>
            </Card>
          )}

          <Card aria-labelledby="project-services">
            <CardHeader>
              <CardTitle id="project-services">Project services</CardTitle>
              <CardDescription>
                Managed databases and caches assigned to this project.
              </CardDescription>
            </CardHeader>
            <CardContent>
              {servicesStatus === "loading" ? (
                <TableCardSkeleton
                  headers={["Service", "Type", "Status", "Node"]}
                  columns={["text", "text", "status", "text"]}
                />
              ) : servicesStatus === "error" ? (
                <p className="text-sm text-muted-foreground">
                  Unable to load project services. Refresh the workspace to
                  retry.
                </p>
              ) : projectServices.length === 0 ? (
                <p className="text-sm text-muted-foreground">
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
                    {projectServices.map((service) => {
                      const KindIcon = getServiceKindIcon(service.kind)
                      return (
                        <TableRow key={service.id}>
                          <TableCell>
                            <div className="flex items-center gap-2">
                              <KindIcon className="size-4 shrink-0 text-muted-foreground" />
                              <Link
                                href={`/services/${service.id}`}
                                className="font-medium underline-offset-4 hover:underline"
                              >
                                {service.name}
                              </Link>
                            </div>
                          </TableCell>
                          <TableCell className="capitalize">
                            {service.kind}
                          </TableCell>
                          <TableCell>
                            <StatusIndicator status={service.status} />
                          </TableCell>
                          <TableCell className="hidden text-muted-foreground sm:table-cell">
                            {service.node_id
                              ? (nodeNameById.get(service.node_id) ??
                                "Assigned")
                              : "Unassigned"}
                          </TableCell>
                        </TableRow>
                      )
                    })}
                  </TableBody>
                </Table>
              )}
            </CardContent>
          </Card>
        </>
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
              <Button type="submit" disabled={savingEdit}>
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
            <AlertDialogCancel disabled={deleting}>Cancel</AlertDialogCancel>
            <AlertDialogAction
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

      <ProjectEnvironmentsDialog
        open={environmentsOpen}
        onOpenChange={setEnvironmentsOpen}
        project={selectedProject}
      />
    </div>
  )
}
