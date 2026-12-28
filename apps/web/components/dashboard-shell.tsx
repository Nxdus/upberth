"use client"

import * as React from "react"
import Link from "next/link"
import { usePathname, useRouter, useSearchParams } from "next/navigation"
import {
  ActivityIcon,
  CopyIcon,
  CpuIcon,
  FolderPlusIcon,
  MemoryStickIcon,
  MoonIcon,
  PlusIcon,
  RefreshCwIcon,
  ServerIcon,
  SunIcon,
  TerminalIcon,
} from "lucide-react"
import { useTheme } from "next-themes"

import {
  AppSidebar,
  NAV_SECTION_HREFS,
  NAV_SECTION_LABELS,
  type NavSection,
} from "@/components/app-sidebar"
import { getAppDetailTabLabel } from "@/components/app-detail-panel"
import { AppTemplatesPage } from "@/components/app-templates-page"
import { ApplicationsWorkspace } from "@/components/applications-workspace"
import { AlertDetailPanel } from "@/components/alert-incidents-panel"
import { AuthScreen } from "@/components/auth-screen"
import { CreateApplicationDialog } from "@/components/create-application-dialog"
import { DeploymentsPanel } from "@/components/deployments-panel"
import { TableCardSkeleton } from "@/components/loading-states"
import { PageHeader } from "@/components/layout/page-header"
import {
  CommandPalette,
  type CommandAction,
  type SearchDestination,
} from "@/components/layout/command-palette"
import {
  NODE_SECTION_LABELS,
  NodeDetailPanel,
  type NodeDetailSection,
} from "@/components/node-detail-panel"
import {
  BackupsPanel,
  ObservabilityPanel,
  ServicesPanel,
} from "@/components/ops-panels"
import { OnboardingWizard } from "@/components/onboarding-wizard"
import { OverviewPanel } from "@/components/overview-panel"
import {
  SERVICE_SECTION_LABELS,
  ServiceDetailPanel,
  type ServiceDetailSection,
} from "@/components/service-detail-panel"
import {
  SETTINGS_SECTION_LABELS,
  SettingsPanel,
  type SettingsSection,
} from "@/components/settings-panel"
import { StatusIndicator } from "@/components/status-indicator"
import {
  LiveEventsProvider,
  useLiveInvalidation,
  type LiveEventTopic,
} from "@/components/live-events"
import { UpberthLogo } from "@/components/upberth-logo"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
  BreadcrumbSeparator,
} from "@/components/ui/breadcrumb"
import { Button } from "@/components/ui/button"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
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
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Separator } from "@/components/ui/separator"
import {
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
} from "@/components/ui/sidebar"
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
import type {
  AlertEventRecord,
  ApplicationRecord,
  AuthState,
  DeploymentRecord,
  EnrollTokenResponse,
  ManagedServiceRecord,
  ProjectRecord,
  WorkspaceSummary,
} from "@/lib/api-types"
import { APP_TEMPLATES_PATH } from "@/lib/app-template-paths"
import type { ControlPlaneOverview, NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`
}

const VALID_SETTINGS_SECTIONS = new Set<SettingsSection>([
  "team",
  "security",
  "git",
  "registries",
  "domains",
  "keys",
  "mcp",
  "audit",
  "system",
])

const VALID_NODE_SECTIONS = new Set<NodeDetailSection>([
  "general",
  "resources",
  "containers",
  "ports",
  "proxy",
  "metrics",
  "cleanup",
])

const VALID_SERVICE_SECTIONS = new Set<ServiceDetailSection>([
  "config",
  "domains",
  "logs",
  "credentials",
  "backups",
])

function parseDashboardRoute(pathname: string): {
  section: NavSection
  projectId: string | null
  appId: string | null
  nodeId: string | null
  nodeSection: NodeDetailSection
  serviceId: string | null
  serviceSection: ServiceDetailSection
  settingsSection: SettingsSection
} {
  const segments = pathname.split("/").filter(Boolean)
  const first = segments[0]

  if (first === "applications") {
    const templates = segments[1] === "templates"
    return {
      section: "applications",
      projectId:
        !templates && segments[1] ? decodeURIComponent(segments[1]) : null,
      appId: !templates && segments[2] ? decodeURIComponent(segments[2]) : null,
      nodeId: null,
      nodeSection: "general",
      serviceId: null,
      serviceSection: "config",
      settingsSection: "team",
    }
  }
  if (first === "nodes") {
    const sub = segments[2] as NodeDetailSection | undefined
    return {
      section: "nodes",
      projectId: null,
      appId: null,
      nodeId: segments[1] ? decodeURIComponent(segments[1]) : null,
      nodeSection: sub && VALID_NODE_SECTIONS.has(sub) ? sub : "general",
      serviceId: null,
      serviceSection: "config",
      settingsSection: "team",
    }
  }
  if (first === "services") {
    const sub = segments[2] as ServiceDetailSection | undefined
    return {
      section: "services",
      projectId: null,
      appId: null,
      nodeId: null,
      nodeSection: "general",
      serviceId: segments[1] ? decodeURIComponent(segments[1]) : null,
      serviceSection: sub && VALID_SERVICE_SECTIONS.has(sub) ? sub : "config",
      settingsSection: "team",
    }
  }
  if (first === "backups") {
    return {
      section: "backups",
      projectId: null,
      appId: null,
      nodeId: null,
      nodeSection: "general",
      serviceId: null,
      serviceSection: "config",
      settingsSection: "team",
    }
  }
  if (first === "observability") {
    return {
      section: "observability",
      projectId: null,
      appId: null,
      nodeId: null,
      nodeSection: "general",
      serviceId: null,
      serviceSection: "config",
      settingsSection: "team",
    }
  }
  if (first === "settings") {
    const sub = segments[1] as SettingsSection | undefined
    return {
      section: "settings",
      projectId: null,
      appId: null,
      nodeId: null,
      nodeSection: "general",
      serviceId: null,
      serviceSection: "config",
      settingsSection: sub && VALID_SETTINGS_SECTIONS.has(sub) ? sub : "team",
    }
  }

  return {
    section:
      first === "deployments"
        ? "deployments"
        : first === "alerts"
          ? "alerts"
          : "overview",
    projectId: null,
    appId: null,
    nodeId: null,
    nodeSection: "general",
    serviceId: null,
    serviceSection: "config",
    settingsSection: "team",
  }
}

async function completeWorkspaceOnboarding(
  workspaceId: string,
  signal?: AbortSignal
) {
  const response = await fetch(
    `/api/upberth/workspaces/${workspaceId}/onboarding`,
    { method: "PUT", signal }
  )
  if (!response.ok) throw new Error("Could not save workspace onboarding")
}

export function DashboardShell({
  initialOverview,
  initialAuth,
}: {
  initialOverview: ControlPlaneOverview
  initialAuth: AuthState
}) {
  const [auth, setAuth] = React.useState(initialAuth)
  return (
    <WorkspaceDashboard
      key={JSON.stringify([auth.user?.id, auth.workspace?.id])}
      initialOverview={initialOverview}
      auth={auth}
      setAuth={setAuth}
    />
  )
}

const WORKSPACE_LIVE_TOPICS: readonly LiveEventTopic[] = [
  "nodes",
  "services",
  "applications",
  "deployments",
  "alerts",
  "system_updates",
  "overview",
  "settings",
]

function WorkspaceLiveSync({ onSync }: { onSync: () => void }) {
  useLiveInvalidation(WORKSPACE_LIVE_TOPICS, onSync)
  return null
}

function WorkspaceDashboard({
  initialOverview,
  auth,
  setAuth,
}: {
  initialOverview: ControlPlaneOverview
  auth: AuthState
  setAuth: React.Dispatch<React.SetStateAction<AuthState>>
}) {
  const pathname = usePathname()
  const router = useRouter()
  const searchParams = useSearchParams()
  const { resolvedTheme, setTheme } = useTheme()
  const createPage = pathname === "/applications/new"
  const templateId = pathname.startsWith(`${APP_TEMPLATES_PATH}/`)
    ? pathname.slice(APP_TEMPLATES_PATH.length + 1)
    : undefined
  const templatesPage =
    pathname === APP_TEMPLATES_PATH || templateId !== undefined
  const route = parseDashboardRoute(pathname)
  const activeSection = route.section
  const alertId =
    activeSection === "alerts" ? pathname.split("/")[2] : undefined
  const deploymentId =
    activeSection === "deployments" ? pathname.split("/")[2] : undefined
  const settingsSection = route.settingsSection
  const routeProjectId = route.projectId
  const routeAppId = route.appId
  const routeNodeId = route.nodeId
  const nodeSection = route.nodeSection
  const routeServiceId = route.serviceId
  const serviceSection = route.serviceSection

  const [overview, setOverview] = React.useState<ControlPlaneOverview>(() => ({
    ...initialOverview,
    nodes: [],
  }))
  const onboardingExit = React.useRef(false)
  const [finishingOnboarding, setFinishingOnboarding] = React.useState(false)
  const workspaceId = auth.workspace?.id
  const canCompleteOnboarding =
    auth.workspace?.role === "owner" || auth.workspace?.role === "admin"
  const canManageInfrastructure =
    canCompleteOnboarding || auth.workspace?.role === "developer"
  const showOnboarding = Boolean(
    workspaceId && canCompleteOnboarding && !auth.onboarding_completed
  )
  const [nodes, setNodes] = React.useState<NodeSnapshot[]>([])
  const [projects, setProjects] = React.useState<ProjectRecord[]>([])
  const [apps, setApps] = React.useState<ApplicationRecord[]>([])
  const [recentDeployments, setRecentDeployments] = React.useState<
    DeploymentRecord[]
  >([])
  const [services, setServices] = React.useState<ManagedServiceRecord[]>([])
  const [servicesStatus, setServicesStatus] = React.useState<
    "loading" | "ready" | "error"
  >("loading")
  const [workspaceStatus, setWorkspaceStatus] = React.useState<
    "loading" | "ready"
  >("loading")
  const servicesRequest = React.useRef(0)
  const workspaceRequest = React.useRef(0)
  const workspaceController = React.useRef<AbortController | null>(null)
  const changingSession = React.useRef(false)
  const [workspaceLoadError, setWorkspaceLoadError] = React.useState(false)
  const [domainDirty, setDomainDirty] = React.useState(false)
  const hasUnsavedDomain =
    activeSection === "settings" && settingsSection === "domains" && domainDirty

  function allowDiscardDomain() {
    return (
      !hasUnsavedDomain || window.confirm("Discard unsaved domain changes?")
    )
  }
  const [alertEvents, setAlertEvents] = React.useState<AlertEventRecord[]>([])
  const [workspaces, setWorkspaces] = React.useState<WorkspaceSummary[]>([])
  const [newWsOpen, setNewWsOpen] = React.useState(false)
  const [newWsName, setNewWsName] = React.useState("")
  const [refreshing, setRefreshing] = React.useState(false)
  const [projectError, setProjectError] = React.useState<string | null>(null)

  // Dialog states
  const [enrollOpen, setEnrollOpen] = React.useState(false)
  const [enrollNameHint, setEnrollNameHint] = React.useState("")
  const [enrollResult, setEnrollResult] =
    React.useState<EnrollTokenResponse | null>(null)
  const [enrollPlatform, setEnrollPlatform] = React.useState<
    "unix" | "windows" | "docker"
  >("unix")

  const [projectOpen, setProjectOpen] = React.useState(false)
  const [projectName, setProjectName] = React.useState("")
  const [projectDesc, setProjectDesc] = React.useState("")

  const [appOpen, setAppOpen] = React.useState(false)
  const [appProjectId, setAppProjectId] = React.useState("")
  const [hasSystemUpdate, setHasSystemUpdate] = React.useState(false)

  const fetchWorkspaceData = React.useCallback(async () => {
    workspaceController.current?.abort()
    const controller = new AbortController()
    workspaceController.current = controller
    const options = { cache: "no-store" as const, signal: controller.signal }
    const request = ++servicesRequest.current
    const wsReq = ++workspaceRequest.current
    const loadServices = async () => {
      try {
        const res = await fetch("/api/upberth/services", options)
        if (!res.ok) throw new Error("Unable to load services")
        const data = (await res.json()) as { services: ManagedServiceRecord[] }
        if (controller.signal.aborted || request !== servicesRequest.current)
          return
        setServices(data.services)
        setServicesStatus("ready")
      } catch {
        if (!controller.signal.aborted && request === servicesRequest.current)
          setServicesStatus("error")
      }
    }

    try {
      const [
        ovRes,
        nodesRes,
        projRes,
        appsRes,
        depsRes,
        alertsRes,
        wsRes,
        updatesRes,
      ] = await Promise.all([
        fetch("/api/overview", options),
        fetch("/api/upberth/workspace/nodes", options),
        fetch("/api/upberth/projects", options),
        fetch("/api/upberth/applications", options),
        fetch("/api/upberth/deployments?limit=10", options),
        fetch("/api/upberth/alerts/events", options),
        fetch("/api/upberth/workspaces", options),
        fetch("/api/upberth/system/updates", options),
        loadServices(),
      ])

      if (controller.signal.aborted || wsReq !== workspaceRequest.current)
        return

      const [
        ovData,
        nodesData,
        projData,
        appsData,
        depsData,
        alertsData,
        wsData,
        updatesData,
      ] = await Promise.all([
        ovRes.ok
          ? (ovRes.json() as Promise<ControlPlaneOverview>)
          : Promise.resolve(null),
        nodesRes.ok
          ? (nodesRes.json() as Promise<{ nodes: NodeSnapshot[] }>)
          : Promise.resolve(null),
        projRes.ok
          ? (projRes.json() as Promise<{ projects: ProjectRecord[] }>)
          : Promise.resolve(null),
        appsRes.ok
          ? (appsRes.json() as Promise<{ applications: ApplicationRecord[] }>)
          : Promise.resolve(null),
        depsRes.ok
          ? (depsRes.json() as Promise<{ deployments: DeploymentRecord[] }>)
          : Promise.resolve(null),
        alertsRes.ok
          ? (alertsRes.json() as Promise<{ events: AlertEventRecord[] }>)
          : Promise.resolve(null),
        wsRes.ok
          ? (wsRes.json() as Promise<{ workspaces: WorkspaceSummary[] }>)
          : Promise.resolve(null),
        updatesRes.ok
          ? (updatesRes.json() as Promise<{
              update_available?: boolean
              outdated_agents?: number
            }>)
          : Promise.resolve(null),
      ])

      if (controller.signal.aborted || wsReq !== workspaceRequest.current)
        return
      setWorkspaceLoadError(
        [ovRes, nodesRes, projRes, appsRes, depsRes, alertsRes, wsRes].some(
          (res) => !res.ok
        )
      )

      if (ovData) setOverview(ovData)
      if (nodesData) setNodes(nodesData.nodes)
      if (projData) {
        setProjects(projData.projects)
        setAppProjectId((prev) => prev || projData.projects[0]?.id || "")
      }
      if (appsData) setApps(appsData.applications)
      if (depsData) setRecentDeployments(depsData.deployments)
      if (alertsData) setAlertEvents(alertsData.events)
      if (wsData) setWorkspaces(wsData.workspaces)
      if (updatesData) {
        setHasSystemUpdate(
          Boolean(
            updatesData.update_available ||
            (updatesData.outdated_agents ?? 0) > 0
          )
        )
      }
    } catch {
      if (!controller.signal.aborted && wsReq === workspaceRequest.current)
        setWorkspaceLoadError(true)
    } finally {
      if (!controller.signal.aborted && wsReq === workspaceRequest.current) {
        setWorkspaceStatus("ready")
        setRefreshing(false)
      }
    }
  }, [])

  const loadWorkspaceData = React.useCallback(async () => {
    setRefreshing(true)
    await fetchWorkspaceData()
  }, [fetchWorkspaceData])

  React.useEffect(() => {
    if (!auth.user) return
    const timer = window.setTimeout(() => void loadWorkspaceData(), 0)
    return () => {
      window.clearTimeout(timer)
      workspaceController.current?.abort()
    }
  }, [auth.user, auth.workspace?.id, loadWorkspaceData])

  React.useEffect(() => {
    if (!auth.user || activeSection !== "applications") return
    if (typeof window === "undefined") return
    const params = new URLSearchParams(window.location.search)
    const mode =
      params.get("create_project") === "1"
        ? "create_project"
        : params.get("create_app") === "1"
          ? "create_app"
          : null
    if (!mode) return
    const timer = window.setTimeout(() => {
      const url = new URL(window.location.href)
      url.searchParams.delete(mode)
      window.history.replaceState(null, "", url)
      if (mode === "create_project") setProjectOpen(true)
      else setAppOpen(true)
    }, 0)
    return () => window.clearTimeout(timer)
  }, [auth.user, activeSection, pathname])

  React.useEffect(() => {
    if (!workspaceId) return
    const key = `upberth_onboarding_done:${workspaceId}`
    try {
      if (auth.onboarding_completed) {
        window.localStorage.removeItem(key)
        return
      }
      if (!canCompleteOnboarding || window.localStorage.getItem(key) !== "1") {
        return
      }
    } catch {
      return
    }

    const controller = new AbortController()
    void completeWorkspaceOnboarding(workspaceId, controller.signal)
      .then(() => {
        if (!controller.signal.aborted) {
          setAuth((current) =>
            current.workspace?.id === workspaceId
              ? { ...current, onboarding_completed: true }
              : current
          )
        }
      })
      .catch(() => {
        // Keep the legacy marker so it can sync the next time the workspace opens.
      })
    return () => controller.abort()
  }, [auth.onboarding_completed, canCompleteOnboarding, setAuth, workspaceId])

  React.useEffect(() => {
    if (pathname !== "/onboarding") {
      onboardingExit.current = false
    } else if (auth.user && !showOnboarding && !onboardingExit.current) {
      router.replace("/")
    }
  }, [auth.user, pathname, router, showOnboarding])

  function exitOnboarding(destination: string) {
    onboardingExit.current = true
    window.sessionStorage.removeItem("upberth_github_return")
    router.replace(destination)
  }

  async function finishOnboarding(destination: string) {
    if (!workspaceId || finishingOnboarding) return
    setFinishingOnboarding(true)
    try {
      await completeWorkspaceOnboarding(workspaceId)
      exitOnboarding(destination)
      setAuth((current) =>
        current.workspace?.id === workspaceId
          ? { ...current, onboarding_completed: true }
          : current
      )
    } catch {
      toast.add({ type: "error", title: "Could not finish setup. Try again." })
    } finally {
      setFinishingOnboarding(false)
    }
  }

  const selectedApp = routeAppId
    ? (apps.find(
        (a) => a.id === routeAppId && a.project_id === routeProjectId
      ) ?? null)
    : null
  const selectedProjectId =
    selectedApp?.project_id ??
    (routeProjectId && projects.some((p) => p.id === routeProjectId)
      ? routeProjectId
      : null)
  const selectedProject =
    projects.find((p) => p.id === selectedProjectId) ?? null
  const selectedNode = routeNodeId
    ? (nodes.find((n) => n.node_id === routeNodeId) ?? null)
    : null
  const selectedService = routeServiceId
    ? (services.find((s) => s.id === routeServiceId) ?? null)
    : null

  let pageTitle: string
  if (!overview.reachable) {
    pageTitle = "Control Plane Unreachable"
  } else if (!auth.user) {
    pageTitle = auth.initialized ? "Sign In" : "Initial Setup"
  } else if (pathname === "/onboarding") {
    pageTitle = "Onboarding"
  } else if (createPage) {
    pageTitle = "Create Application"
  } else if (templatesPage) {
    pageTitle = "Application Templates"
  } else if (activeSection === "applications") {
    if (selectedApp) {
      const tabLabel = getAppDetailTabLabel(
        searchParams,
        selectedApp.build_strategy
      )
      pageTitle = tabLabel
        ? `${selectedApp.name} · ${tabLabel}`
        : selectedApp.name
    } else if (selectedProject) {
      pageTitle = selectedProject.name
    } else {
      pageTitle = NAV_SECTION_LABELS.applications
    }
  } else if (activeSection === "deployments") {
    pageTitle = deploymentId
      ? "Deployment details"
      : NAV_SECTION_LABELS.deployments
  } else if (activeSection === "nodes") {
    pageTitle = selectedNode
      ? nodeSection === "general"
        ? selectedNode.node_name
        : `${selectedNode.node_name} · ${NODE_SECTION_LABELS[nodeSection]}`
      : NAV_SECTION_LABELS.nodes
  } else if (activeSection === "services") {
    pageTitle = selectedService
      ? serviceSection === "config"
        ? selectedService.name
        : `${selectedService.name} · ${SERVICE_SECTION_LABELS[serviceSection]}`
      : NAV_SECTION_LABELS.services
  } else if (activeSection === "alerts") {
    pageTitle = alertId ? "Alert details" : NAV_SECTION_LABELS.alerts
  } else if (activeSection === "settings") {
    pageTitle = `${SETTINGS_SECTION_LABELS[settingsSection]} · ${NAV_SECTION_LABELS.settings}`
  } else {
    pageTitle = NAV_SECTION_LABELS[activeSection]
  }

  React.useEffect(() => {
    document.title = `${pageTitle} — Upberth`
  }, [pageTitle])

  if (!overview.reachable) {
    return (
      <main className="mx-auto flex min-h-svh w-full max-w-lg flex-col justify-center gap-5 px-6 py-12">
        <div className="flex items-center gap-2.5">
          <div className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-primary text-primary-foreground">
            <UpberthLogo className="size-4" />
          </div>
          <span className="text-sm font-semibold tracking-tight">
            Upberth
          </span>
        </div>

        <Alert variant="destructive" className="gap-2 p-4">
          <ActivityIcon aria-hidden="true" />
          <AlertTitle className="text-sm font-semibold">
            Control Plane unreachable
          </AlertTitle>
          <AlertDescription className="flex flex-col gap-3 text-muted-foreground!">
            <p>
              The dashboard cannot connect to the API server at{" "}
              <code className="font-mono whitespace-nowrap text-foreground">
                {overview.apiUrl}
              </code>
              . Make sure the control plane is running and try again.
            </p>
            <div className="rounded-md bg-muted px-3 py-2 font-mono text-xs text-foreground">
              cargo run -p upberth-server
            </div>
            <Button
              size="sm"
              variant="outline"
              className="w-fit text-foreground"
              onClick={() => window.location.reload()}
            >
              <RefreshCwIcon data-icon="inline-start" aria-hidden="true" />
              Retry connection
            </Button>
          </AlertDescription>
        </Alert>
      </main>
    )
  }

  if (!auth.user) {
    return (
      <AuthScreen
        initialized={auth.initialized}
        onAuthenticated={(next, opts) => {
          setAuth(next)
          if (opts?.isInitialSetup) {
            router.push("/onboarding")
          }
        }}
      />
    )
  }

  if (pathname === "/onboarding") {
    if (!showOnboarding) return null
    return (
      <OnboardingWizard
        auth={auth}
        nodes={nodes}
        services={services}
        refreshing={refreshing}
        finishing={finishingOnboarding}
        onRefreshWorkspace={loadWorkspaceData}
        onFinish={(destination) => void finishOnboarding(destination)}
        onSkip={() => exitOnboarding("/")}
      />
    )
  }

  async function handleLogout() {
    if (changingSession.current || !allowDiscardDomain()) return
    changingSession.current = true
    try {
      const response = await fetch("/api/upberth/auth/logout", {
        method: "POST",
      })
      if (!response.ok) throw new Error("Sign-out failed")
      setAuth({
        initialized: true,
        user: null,
        workspace: null,
        onboarding_completed: false,
      })
    } catch {
      changingSession.current = false
      toast.add({ type: "error", title: "Unable to sign out" })
    }
  }

  async function handleSwitchWorkspace(workspaceId: string) {
    if (
      changingSession.current ||
      workspaceId === auth.workspace?.id ||
      !allowDiscardDomain()
    )
      return
    changingSession.current = true
    try {
      const res = await fetch(`/api/upberth/workspaces/${workspaceId}/switch`, {
        method: "POST",
      })
      if (!res.ok) throw new Error("Workspace switch failed")
      const nextAuth = (await res.json()) as AuthState
      setAuth(nextAuth)
      if (
        routeProjectId ||
        routeNodeId ||
        routeServiceId ||
        deploymentId ||
        alertId
      ) {
        router.push(NAV_SECTION_HREFS[activeSection])
      }
      toast.add({
        type: "info",
        title: `Switched to ${nextAuth.workspace?.name ?? "workspace"}`,
      })
    } catch {
      changingSession.current = false
      toast.add({ type: "error", title: "Failed to switch workspace" })
    }
  }

  async function handleCreateWorkspace(e: React.FormEvent) {
    e.preventDefault()
    const res = await fetch("/api/upberth/workspaces", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name: newWsName.trim() }),
    })
    if (res.ok) {
      const created = (await res.json()) as WorkspaceSummary
      setNewWsName("")
      setNewWsOpen(false)
      toast.add({
        type: "success",
        title: "Workspace created",
        description: created.name,
      })
      await handleSwitchWorkspace(created.id)
    } else {
      toast.add({ type: "error", title: "Failed to create workspace" })
    }
  }

  function openCreateApplication(projectId?: string) {
    if (!canManageInfrastructure) return
    router.push(
      projectId
        ? `/applications/new?project=${encodeURIComponent(projectId)}`
        : "/applications/new"
    )
  }

  function finishCreateApplication(
    created: ApplicationRecord,
    deployment?: string
  ) {
    setApps((previous) => [
      ...previous.filter((app) => app.id !== created.id),
      created,
    ])
    const query = deployment
      ? `?tab=deployments&deployment=${encodeURIComponent(deployment)}`
      : ""
    router.push(`/applications/${created.project_id}/${created.id}${query}`)
  }

  async function handleCreateEnrollToken(e: React.FormEvent) {
    e.preventDefault()
    const res = await fetch("/api/upberth/nodes/enroll-token", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        node_name_hint: enrollNameHint.trim() || null,
      }),
    })
    if (res.ok) {
      setEnrollResult((await res.json()) as EnrollTokenResponse)
      toast.add({ type: "success", title: "Enrollment token generated" })
    } else {
      toast.add({ type: "error", title: "Failed to generate enrollment token" })
    }
  }

  async function handleCreateProject(e: React.FormEvent) {
    e.preventDefault()
    setProjectError(null)
    const res = await fetch("/api/upberth/projects", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        name: projectName.trim(),
        description: projectDesc.trim(),
      }),
    })
    if (res.ok) {
      const created = (await res.json()) as ProjectRecord
      setProjects((prev) => [created, ...prev])
      setAppProjectId(created.id)
      setProjectName("")
      setProjectDesc("")
      setProjectOpen(false)
      router.push(`/applications/${created.id}`)
      toast.add({
        type: "success",
        title: "Project created",
        description: created.name,
      })
    } else {
      const err = (await res.json().catch(() => ({}))) as { error?: string }
      setProjectError(err.error ?? "Failed to create project")
    }
  }

  const dbState = overview.health?.database
  const databaseStatus =
    dbState === "connected"
      ? {
          indicator: "connected",
          label: "Database",
          className: "text-muted-foreground hover:text-foreground",
          title: "PostgreSQL connected",
          description: "Data persists across control plane restarts.",
        }
      : dbState === "disabled"
        ? {
            indicator: "degraded",
            label: "In-memory",
            className: "text-foreground",
            title: "In-memory storage",
            description: "Data resets when upberth-server restarts.",
          }
        : {
            indicator: "unknown",
            label: "Database",
            className: "text-muted-foreground hover:text-foreground",
            title: "Database status unknown",
            description: "Storage mode could not be determined.",
          }

  const projectNames = new Map(
    projects.map((project) => [project.id, project.name])
  )
  const destinations: SearchDestination[] = [
    ...Object.entries(NAV_SECTION_HREFS).map(([section, href]) => ({
      href,
      name: NAV_SECTION_LABELS[section as NavSection],
      category: "Page",
    })),
    ...projects.map((project) => ({
      href: `/applications/${project.id}`,
      name: project.name,
      category: "Project",
    })),
    ...apps.map((app) => ({
      href: `/applications/${app.project_id}/${app.id}`,
      name: app.name,
      category: "Application",
      context: projectNames.get(app.project_id),
    })),
    ...nodes.map((node) => ({
      href: `/nodes/${node.node_id}`,
      name: node.node_name,
      category: "Node",
      context: node.hostname,
    })),
    ...services.map((service) => ({
      href: `/services/${service.id}`,
      name: service.name,
      category: "Service",
      context: service.kind,
    })),
  ]

  const commandActions: CommandAction[] = [
    ...(canManageInfrastructure
      ? [
          {
            id: "new-app",
            label: "New Application",
            keywords: "create deploy app",
            icon: PlusIcon,
            onSelect: () => openCreateApplication(),
          },
          {
            id: "new-project",
            label: "New Project",
            keywords: "create project folder",
            icon: FolderPlusIcon,
            onSelect: () => {
              setProjectError(null)
              setProjectOpen(true)
            },
          },
          {
            id: "enroll-node",
            label: "Enroll Node",
            keywords: "add server agent vps",
            icon: ServerIcon,
            onSelect: () => {
              setEnrollResult(null)
              setEnrollOpen(true)
            },
          },
        ]
      : []),
    {
      id: "toggle-theme",
      label: `Switch to ${resolvedTheme === "dark" ? "Light" : "Dark"} mode`,
      keywords: "theme appearance dark light",
      icon: resolvedTheme === "dark" ? SunIcon : MoonIcon,
      onSelect: () => setTheme(resolvedTheme === "dark" ? "light" : "dark"),
    },
  ]

  return (
    <LiveEventsProvider enabled={Boolean(auth.user)} workspaceId={workspaceId}>
      <WorkspaceLiveSync onSync={() => void fetchWorkspaceData()} />
      <SidebarProvider
      onClickCapture={(event) => {
        if (
          !hasUnsavedDomain ||
          event.metaKey ||
          event.ctrlKey ||
          event.shiftKey ||
          event.altKey
        )
          return
        const link =
          event.target instanceof Element
            ? event.target.closest("a[href]")
            : null
        if (
          !(link instanceof HTMLAnchorElement) ||
          link.target === "_blank" ||
          link.hasAttribute("download") ||
          link.origin !== window.location.origin ||
          link.pathname === window.location.pathname
        )
          return
        if (allowDiscardDomain()) setDomainDirty(false)
        else {
          event.preventDefault()
          event.stopPropagation()
        }
      }}
    >
      <AppSidebar
        activeSection={activeSection}
        onSelectSection={(section) => router.push(NAV_SECTION_HREFS[section])}
        auth={auth}
        workspaces={workspaces}
        onSwitchWorkspace={(id) => void handleSwitchWorkspace(id)}
        onOpenNewWorkspace={() => setNewWsOpen(true)}
        onOpenOnboarding={
          showOnboarding ? () => router.push("/onboarding") : undefined
        }
        onLogout={() => void handleLogout()}
        hasUpdate={hasSystemUpdate}
      />

      <SidebarInset
        className={cn(
          "min-w-0",
          activeSection === "applications" &&
            selectedApp &&
            "md:h-svh md:min-h-[36rem]"
        )}
      >
        <header className="sticky top-0 z-10 flex h-12 shrink-0 items-center justify-between gap-2 border-b bg-background px-4">
          <div className="flex min-w-0 items-center gap-2">
            <SidebarTrigger className="-ml-1 size-11 sm:size-8" />
            <Separator
              orientation="vertical"
              className="h-4 data-vertical:self-center"
            />
            <Breadcrumb className="min-w-0">
              <BreadcrumbList className="flex-nowrap overflow-hidden [&_[data-slot=breadcrumb-page]]:truncate [&_a]:truncate [&>li]:min-w-0">
                <BreadcrumbItem className="hidden sm:inline-flex">
                  <BreadcrumbLink render={<Link href="/" />}>
                    {auth.workspace?.name ?? "Personal"}
                  </BreadcrumbLink>
                </BreadcrumbItem>
                <BreadcrumbSeparator className="hidden sm:list-item" />
                {templatesPage ? (
                  <>
                    <BreadcrumbItem>
                      <BreadcrumbLink
                        render={<Link href={NAV_SECTION_HREFS.applications} />}
                      >
                        {NAV_SECTION_LABELS.applications}
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                    <BreadcrumbItem>
                      <BreadcrumbPage>Templates</BreadcrumbPage>
                    </BreadcrumbItem>
                  </>
                ) : activeSection === "applications" && selectedProject ? (
                  <>
                    <BreadcrumbItem>
                      <BreadcrumbLink
                        render={<Link href={NAV_SECTION_HREFS.applications} />}
                      >
                        {NAV_SECTION_LABELS.applications}
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                    {selectedApp ? (
                      <>
                        <BreadcrumbItem>
                          <BreadcrumbLink
                            render={
                              <Link
                                href={`/applications/${selectedProject.id}`}
                              />
                            }
                          >
                            {selectedProject.name}
                          </BreadcrumbLink>
                        </BreadcrumbItem>
                        <BreadcrumbSeparator />
                        <BreadcrumbItem>
                          <BreadcrumbPage>{selectedApp.name}</BreadcrumbPage>
                        </BreadcrumbItem>
                      </>
                    ) : (
                      <BreadcrumbItem>
                        <BreadcrumbPage>{selectedProject.name}</BreadcrumbPage>
                      </BreadcrumbItem>
                    )}
                  </>
                ) : activeSection === "nodes" && selectedNode ? (
                  <>
                    <BreadcrumbItem>
                      <BreadcrumbLink
                        render={<Link href={NAV_SECTION_HREFS.nodes} />}
                      >
                        {NAV_SECTION_LABELS.nodes}
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                    <BreadcrumbItem>
                      <BreadcrumbLink
                        render={
                          <Link href={`/nodes/${selectedNode.node_id}`} />
                        }
                      >
                        {selectedNode.node_name}
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                    <BreadcrumbItem>
                      <BreadcrumbPage>
                        {NODE_SECTION_LABELS[nodeSection]}
                      </BreadcrumbPage>
                    </BreadcrumbItem>
                  </>
                ) : activeSection === "services" && selectedService ? (
                  <>
                    <BreadcrumbItem>
                      <BreadcrumbLink
                        render={<Link href={NAV_SECTION_HREFS.services} />}
                      >
                        {NAV_SECTION_LABELS.services}
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                    <BreadcrumbItem>
                      <BreadcrumbLink
                        render={
                          <Link href={`/services/${selectedService.id}`} />
                        }
                      >
                        {selectedService.name}
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                    <BreadcrumbItem>
                      <BreadcrumbPage>
                        {SERVICE_SECTION_LABELS[serviceSection]}
                      </BreadcrumbPage>
                    </BreadcrumbItem>
                  </>
                ) : activeSection === "settings" ? (
                  <>
                    <BreadcrumbItem>
                      <BreadcrumbLink
                        render={<Link href={NAV_SECTION_HREFS.settings} />}
                      >
                        {NAV_SECTION_LABELS.settings}
                      </BreadcrumbLink>
                    </BreadcrumbItem>
                    <BreadcrumbSeparator />
                    <BreadcrumbItem>
                      <BreadcrumbPage>
                        {SETTINGS_SECTION_LABELS[settingsSection]}
                      </BreadcrumbPage>
                    </BreadcrumbItem>
                  </>
                ) : (
                  <BreadcrumbItem>
                    <BreadcrumbPage>
                      {NAV_SECTION_LABELS[activeSection]}
                    </BreadcrumbPage>
                  </BreadcrumbItem>
                )}
              </BreadcrumbList>
            </Breadcrumb>
          </div>

          <div className="flex shrink-0 items-center gap-2">
            <Tooltip>
              <TooltipTrigger
                render={
                  <span
                    tabIndex={0}
                    role="status"
                    aria-label={databaseStatus.title}
                    className="hidden cursor-default items-center rounded-full outline-none focus-visible:ring-2 focus-visible:ring-ring sm:inline-flex"
                  >
                    <StatusIndicator
                      status={databaseStatus.indicator}
                      label={databaseStatus.label}
                    />
                  </span>
                }
              />
              <TooltipContent
                side="bottom"
                align="end"
                className="flex-col items-start gap-0.5 py-2"
              >
                <span className="font-medium">{databaseStatus.title}</span>
                <span className="text-background/75">
                  {databaseStatus.description}
                </span>
              </TooltipContent>
            </Tooltip>
            <Separator
              orientation="vertical"
              className="hidden h-4 data-vertical:self-center sm:block"
            />
            <CommandPalette
              destinations={destinations}
              actions={commandActions}
              onNavigate={(href) => {
                if (href !== pathname && !allowDiscardDomain()) return false
                if (href !== pathname) setDomainDirty(false)
                router.push(href)
                return true
              }}
            />
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    aria-label="Refresh workspace"
                    variant="outline"
                    size="icon-sm"
                    onClick={() => void loadWorkspaceData()}
                    disabled={refreshing}
                  >
                    {refreshing ? (
                      <Spinner aria-hidden="true" />
                    ) : (
                      <RefreshCwIcon aria-hidden="true" />
                    )}
                  </Button>
                }
              />
              <TooltipContent>Refresh workspace</TooltipContent>
            </Tooltip>
          </div>
        </header>

        <div className="mx-auto flex min-h-0 w-full max-w-7xl flex-1 flex-col gap-6 p-4 md:p-6">
          {workspaceLoadError && (
            <Alert>
              <AlertTitle>Some workspace data could not be loaded</AlertTitle>
              <AlertDescription>
                Refresh the workspace to try again.
              </AlertDescription>
            </Alert>
          )}
          {activeSection === "overview" && (
            <OverviewPanel
              nodes={nodes}
              projects={projects}
              apps={apps}
              recentDeployments={recentDeployments}
              services={services}
              servicesStatus={servicesStatus}
              workspaceLoading={workspaceStatus === "loading"}
              workspaceLoadError={workspaceLoadError}
              onRetryServices={() => void loadWorkspaceData()}
              alertEvents={alertEvents}
              fetchedAt={overview.fetchedAt}
              onOpenNewProject={() => {
                setProjectError(null)
                setProjectOpen(true)
              }}
              onOpenEnrollNode={() => {
                setEnrollResult(null)
                setEnrollOpen(true)
              }}
              onOpenNewApp={() => openCreateApplication()}
            />
          )}

          {(createPage || templatesPage) && !canManageInfrastructure && (
            <Alert>
              <AlertTitle>Application creation is restricted</AlertTitle>
              <AlertDescription>
                A developer role or higher is required to create an application.
              </AlertDescription>
            </Alert>
          )}
          {createPage && canManageInfrastructure && (
            <CreateApplicationDialog
              page
              open
              onOpenChange={() => {}}
              projects={projects}
              nodes={nodes}
              defaultProjectId={searchParams.get("project") ?? ""}
              onCreated={finishCreateApplication}
            />
          )}
          {templatesPage && canManageInfrastructure && (
            <AppTemplatesPage
              templateId={templateId}
              projects={projects}
              nodes={nodes}
              workspaceLoading={workspaceStatus === "loading"}
              onCreated={finishCreateApplication}
            />
          )}
          {activeSection === "deployments" && (
            <DeploymentsPanel
              key={deploymentId ?? "history"}
              deploymentId={deploymentId}
              projects={projects}
              apps={apps}
            />
          )}
          {activeSection === "applications" && !createPage && !templatesPage && (
            <ApplicationsWorkspace
              canDeploy={canManageInfrastructure}
              projects={projects}
              apps={apps}
              nodes={nodes}
              services={services}
              servicesStatus={servicesStatus}
              workspaceLoading={workspaceStatus === "loading"}
              selectedProjectId={selectedProjectId}
              selectedAppId={selectedApp?.id ?? null}
              onSelectProject={(projectId) => {
                router.push(`/applications/${projectId}`)
              }}
              onSelectApp={(app) => {
                router.push(`/applications/${app.project_id}/${app.id}`)
              }}
              onOpenNewProject={() => {
                setProjectError(null)
                setProjectOpen(true)
              }}
              onOpenNewApp={(projectId) =>
                openCreateApplication(
                  projectId ?? selectedProjectId ?? undefined
                )
              }
              onProjectUpdated={(updated) => {
                setProjects((prev) =>
                  prev.map((p) => (p.id === updated.id ? updated : p))
                )
              }}
              onProjectDeleted={(deletedId) => {
                const remaining = projects.filter((p) => p.id !== deletedId)
                const nextId = remaining[0]?.id ?? null
                setProjects(remaining)
                setAppProjectId((cur) =>
                  cur === deletedId ? (nextId ?? "") : cur
                )
                router.push(
                  nextId ? `/applications/${nextId}` : "/applications"
                )
              }}
              onAppDeleted={(deletedId) => {
                const deleted = apps.find((a) => a.id === deletedId)
                setApps((prev) => prev.filter((a) => a.id !== deletedId))
                const projId = deleted?.project_id ?? selectedProjectId
                router.push(
                  projId ? `/applications/${projId}` : "/applications"
                )
              }}
              onRefreshApps={() => void fetchWorkspaceData()}
            />
          )}

          {activeSection === "nodes" &&
            (selectedNode ? (
              <NodeDetailPanel
                key={selectedNode.node_id}
                node={selectedNode}
                activeSection={nodeSection}
                projects={projects}
                apps={apps}
                services={services}
                alertEvents={alertEvents}
                onSelectSection={(sec) =>
                  router.push(
                    sec === "general"
                      ? `/nodes/${selectedNode.node_id}`
                      : `/nodes/${selectedNode.node_id}/${sec}`
                  )
                }
                onRefresh={() => void loadWorkspaceData()}
                refreshing={refreshing}
                canManage={canManageInfrastructure}
              />
            ) : (
              <div className="flex flex-1 flex-col gap-6">
                <PageHeader
                  title="Managed Nodes"
                  description="Connected VPS hosts running the Upberth agent."
                  actions={
                    canManageInfrastructure && (
                      <Button
                        onClick={() => {
                          setEnrollResult(null)
                          setEnrollOpen(true)
                        }}
                      >
                        <PlusIcon data-icon="inline-start" />
                        Enroll Node
                      </Button>
                    )
                  }
                />

                {workspaceStatus === "loading" && nodes.length === 0 ? (
                  <TableCardSkeleton
                    headers={[
                      "Node",
                      "Status",
                      "Network",
                      "Platform",
                      "CPU",
                      "Memory",
                      "Last seen",
                    ]}
                    columns={[
                      "text",
                      "status",
                      "mono",
                      "mono",
                      "short",
                      "mono",
                      "short",
                    ]}
                    rows={2}
                    label="Loading nodes…"
                  />
                ) : nodes.length === 0 ? (
                  <Empty className="min-h-80 border md:max-h-[600px]">
                    <EmptyHeader>
                      <EmptyMedia variant="icon">
                        <TerminalIcon />
                      </EmptyMedia>
                      <EmptyTitle>No nodes connected yet</EmptyTitle>
                      <EmptyDescription>
                        Click Enroll Node above or launch a local dev agent.
                      </EmptyDescription>
                    </EmptyHeader>
                    <EmptyContent>
                      <pre className="w-full overflow-x-auto rounded-md bg-muted p-3 text-left font-mono text-xs">
                        cargo run -p upberth-agent
                      </pre>
                    </EmptyContent>
                  </Empty>
                ) : (
                  <Card>
                    <CardContent>
                      <Table>
                        <TableHeader>
                          <TableRow>
                            <TableHead>Node</TableHead>
                            <TableHead>Status</TableHead>
                            <TableHead className="hidden md:table-cell">
                              Network
                            </TableHead>
                            <TableHead className="hidden lg:table-cell">
                              Platform
                            </TableHead>
                            <TableHead>CPU</TableHead>
                            <TableHead className="hidden sm:table-cell">
                              Memory
                            </TableHead>
                            <TableHead className="hidden xl:table-cell">
                              Last seen
                            </TableHead>
                          </TableRow>
                        </TableHeader>
                        <TableBody>
                          {nodes.map((node) => (
                            <TableRow
                              key={node.node_id}
                              className="cursor-pointer"
                              onClick={() =>
                                router.push(`/nodes/${node.node_id}`)
                              }
                            >
                              <TableCell>
                                <div className="flex flex-col gap-0.5">
                                  <Link
                                    href={`/nodes/${node.node_id}`}
                                    onClick={(e) => e.stopPropagation()}
                                    className="w-fit font-medium underline-offset-4 hover:underline focus-visible:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                                  >
                                    {node.node_name}
                                  </Link>
                                  <span className="font-mono text-xs text-muted-foreground">
                                    {node.hostname}
                                  </span>
                                  <span className="text-xs text-muted-foreground">
                                    Agent {node.agent_version}
                                  </span>
                                </div>
                              </TableCell>
                              <TableCell>
                                <StatusIndicator status={node.status} />
                              </TableCell>
                              <TableCell className="hidden md:table-cell">
                                {(() => {
                                  const lanIps = node.metrics?.lan_ips ?? []
                                  const extraLanCount =
                                    lanIps.length > 1 ? lanIps.length - 1 : 0
                                  const ts = node.metrics?.tailscale
                                  const tsDns =
                                    ts?.dns_name?.replace(/\.$/, "") ?? null
                                  const tsShortHost = tsDns
                                    ? tsDns.split(".")[0]
                                    : null
                                  const tsLabel =
                                    tsShortHost ||
                                    ts?.tailscale_ip ||
                                    "Connected"

                                  return (
                                    <div className="flex flex-col gap-1 font-mono text-xs">
                                      <div className="flex items-center gap-1.5">
                                        {lanIps.length > 0 ? (
                                          <>
                                            <span>{lanIps[0]}</span>
                                            {extraLanCount > 0 && (
                                              <Badge
                                                variant="outline"
                                                title={lanIps
                                                  .slice(1)
                                                  .join(", ")}
                                              >
                                                +{extraLanCount}
                                              </Badge>
                                            )}
                                          </>
                                        ) : (
                                          <span className="text-muted-foreground">
                                            N/A
                                          </span>
                                        )}
                                      </div>
                                      {ts?.connected && (
                                        <span
                                          className="max-w-36 truncate text-muted-foreground"
                                          title={
                                            tsDns ??
                                            ts.tailscale_ip ??
                                            "Tailscale connected"
                                          }
                                        >
                                          Tailscale · {tsLabel}
                                        </span>
                                      )}
                                    </div>
                                  )
                                })()}
                              </TableCell>
                              <TableCell className="hidden font-mono text-xs lg:table-cell">
                                {node.os}/{node.arch}
                              </TableCell>
                              <TableCell className="font-mono text-xs tabular-nums">
                                {node.metrics ? (
                                  <span className="inline-flex items-center gap-1.5">
                                    <CpuIcon className="size-3.5 text-muted-foreground" />
                                    {node.metrics.cpu_usage_percent.toFixed(1)}%
                                  </span>
                                ) : (
                                  "—"
                                )}
                              </TableCell>
                              <TableCell className="hidden font-mono text-xs tabular-nums sm:table-cell">
                                {node.metrics ? (
                                  <span className="inline-flex items-center gap-1.5">
                                    <MemoryStickIcon className="size-3.5 text-muted-foreground" />
                                    {`${formatGiB(node.metrics.memory_used_bytes)} / ${formatGiB(node.metrics.memory_total_bytes)}`}
                                  </span>
                                ) : (
                                  "—"
                                )}
                              </TableCell>
                              <TableCell className="hidden font-mono text-xs tabular-nums xl:table-cell">
                                {node.last_heartbeat_at ? (
                                  <time dateTime={node.last_heartbeat_at}>
                                    {new Date(
                                      node.last_heartbeat_at
                                    ).toLocaleString()}
                                  </time>
                                ) : (
                                  "No heartbeat"
                                )}
                              </TableCell>
                            </TableRow>
                          ))}
                        </TableBody>
                      </Table>
                    </CardContent>
                  </Card>
                )}
              </div>
            ))}

          {activeSection === "services" &&
            (routeServiceId &&
            servicesStatus === "loading" &&
            !selectedService ? (
              <Card role="status" aria-label="Loading service…">
                <CardContent className="flex flex-col gap-4 pt-6">
                  <div className="flex items-center gap-3">
                    <Skeleton className="size-8 shrink-0" />
                    <div className="flex flex-col gap-1.5">
                      <Skeleton className="h-5 w-40" />
                      <Skeleton className="h-3.5 w-56" />
                    </div>
                  </div>
                  <Skeleton className="h-32 w-full" />
                </CardContent>
              </Card>
            ) : routeServiceId &&
              (!selectedService || servicesStatus === "error") ? (
              <Alert variant="destructive">
                <AlertTitle>
                  {servicesStatus === "error"
                    ? "Unable to load service"
                    : "Service not found in this workspace"}
                </AlertTitle>
                <AlertDescription>
                  <div className="flex flex-wrap gap-2">
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={refreshing}
                      onClick={() => void loadWorkspaceData()}
                    >
                      {refreshing && <Spinner data-icon="inline-start" />}
                      Retry
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      render={<Link href={NAV_SECTION_HREFS.services} />}
                    >
                      Back to services
                    </Button>
                  </div>
                </AlertDescription>
              </Alert>
            ) : selectedService ? (
              <ServiceDetailPanel
                key={selectedService.id}
                service={selectedService}
                nodes={nodes}
                canManage={canManageInfrastructure}
                activeSection={serviceSection}
                onSelectSection={(sec) =>
                  router.push(
                    sec === "config"
                      ? `/services/${selectedService.id}`
                      : `/services/${selectedService.id}/${sec}`
                  )
                }
                onServiceUpdated={(updated) => {
                  setServices((prev) =>
                    prev.map((s) => (s.id === updated.id ? updated : s))
                  )
                }}
                onServiceDeleted={(deletedId) => {
                  setServices((prev) => prev.filter((s) => s.id !== deletedId))
                  router.push("/services")
                }}
              />
            ) : (
              <ServicesPanel
                projects={projects}
                canManage={canManageInfrastructure}
                nodes={nodes}
                services={services}
                servicesStatus={servicesStatus}
                refreshing={refreshing}
                onRetry={() => void loadWorkspaceData()}
                onSelectService={(id) => router.push(`/services/${id}`)}
                onServicesChanged={() => void loadWorkspaceData()}
              />
            ))}

          {activeSection === "backups" && (
            <BackupsPanel
              canManage={canManageInfrastructure}
              key={auth.workspace?.id}
              services={services}
              servicesStatus={servicesStatus}
              refreshing={refreshing}
              onRetryServices={() => void loadWorkspaceData()}
            />
          )}

          {activeSection === "observability" && (
            <ObservabilityPanel key="observability" nodes={nodes} />
          )}
          {activeSection === "alerts" &&
            (alertId ? (
              <AlertDetailPanel key={alertId} id={alertId} nodes={nodes} />
            ) : (
              <ObservabilityPanel key="alerts" nodes={nodes} alerts />
            ))}

          {activeSection === "settings" && (
            <SettingsPanel
              key={auth.workspace?.id ?? "default"}
              activeSection={settingsSection}
              workspace={auth.workspace}
              onDomainDirtyChange={setDomainDirty}
              onSelectSection={(next) => router.push(`/settings/${next}`)}
              onUpdateAvailableChange={setHasSystemUpdate}
            />
          )}
        </div>
      </SidebarInset>

      {/* Shared Dialogs */}
      <Dialog open={newWsOpen} onOpenChange={setNewWsOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Create Team Workspace</DialogTitle>
            <DialogDescription>
              Isolate nodes, projects, secrets, and RBAC members per workspace.
            </DialogDescription>
          </DialogHeader>
          <form
            onSubmit={handleCreateWorkspace}
            className="flex flex-col gap-4"
          >
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="ws-name">Workspace Name</FieldLabel>
                <Input
                  id="ws-name"
                  required
                  placeholder="Production Team"
                  value={newWsName}
                  onChange={(e) => setNewWsName(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button type="submit">Create Workspace</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <Dialog
        open={projectOpen}
        onOpenChange={(open) => {
          setProjectOpen(open)
          if (!open) setProjectError(null)
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Create Project</DialogTitle>
            <DialogDescription>
              Projects group applications and a default production environment.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleCreateProject} className="flex flex-col gap-4">
            {projectError && (
              <Alert variant="destructive">
                <AlertTitle>Error</AlertTitle>
                <AlertDescription>{projectError}</AlertDescription>
              </Alert>
            )}
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="proj-name">Name</FieldLabel>
                <Input
                  id="proj-name"
                  required
                  placeholder="Core Platform"
                  value={projectName}
                  onChange={(e) => setProjectName(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="proj-desc">Description</FieldLabel>
                <Input
                  id="proj-desc"
                  placeholder="Production services"
                  value={projectDesc}
                  onChange={(e) => setProjectDesc(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button type="submit">Create Project</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <CreateApplicationDialog
        open={appOpen && canManageInfrastructure}
        onOpenChange={setAppOpen}
        projects={projects}
        nodes={nodes}
        defaultProjectId={
          appProjectId || selectedProjectId || projects[0]?.id || ""
        }
        onCreated={finishCreateApplication}
      />

      <Dialog
        open={enrollOpen}
        onOpenChange={(open) => {
          setEnrollOpen(open)
          if (!open) setEnrollResult(null)
        }}
      >
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Enroll Managed Node</DialogTitle>
            <DialogDescription>
              Mint a 15-minute single-use token to install and register a
              headless Linux, macOS, or Windows node.
            </DialogDescription>
          </DialogHeader>

          {enrollResult ? (
            (() => {
              const selectedCommand =
                enrollPlatform === "windows" && enrollResult.windows_command
                  ? enrollResult.windows_command
                  : enrollPlatform === "docker" && enrollResult.docker_command
                    ? enrollResult.docker_command
                    : enrollResult.command
              return (
                <div className="flex flex-col gap-4">
                  <ToggleGroup
                    variant="outline"
                    size="sm"
                    spacing={0}
                    value={[enrollPlatform]}
                    onValueChange={(next) => {
                      const picked = next[0] as
                        | "unix"
                        | "windows"
                        | "docker"
                        | undefined
                      if (picked) setEnrollPlatform(picked)
                    }}
                  >
                    <ToggleGroupItem value="unix">
                      Linux / macOS
                    </ToggleGroupItem>
                    <ToggleGroupItem value="windows">Windows</ToggleGroupItem>
                    <ToggleGroupItem value="docker">Docker</ToggleGroupItem>
                  </ToggleGroup>
                  <pre className="overflow-x-auto rounded-md bg-muted p-3 font-mono text-xs break-all whitespace-pre-wrap">
                    {selectedCommand}
                  </pre>
                  <DialogFooter>
                    <Button
                      onClick={() => {
                        void navigator.clipboard.writeText(selectedCommand)
                        toast.add({
                          type: "success",
                          title: "Enrollment command copied",
                        })
                      }}
                    >
                      <CopyIcon data-icon="inline-start" />
                      Copy Command
                    </Button>
                  </DialogFooter>
                </div>
              )
            })()
          ) : (
            <form
              onSubmit={handleCreateEnrollToken}
              className="flex flex-col gap-4"
            >
              <FieldGroup>
                <Field>
                  <FieldLabel htmlFor="node-hint">
                    Node name (optional)
                  </FieldLabel>
                  <Input
                    id="node-hint"
                    placeholder="prod-sg-01"
                    value={enrollNameHint}
                    onChange={(e) => setEnrollNameHint(e.target.value)}
                  />
                </Field>
              </FieldGroup>
              <DialogFooter>
                <Button type="submit">Generate Enrollment Token</Button>
              </DialogFooter>
            </form>
          )}
        </DialogContent>
      </Dialog>
    </SidebarProvider>
    </LiveEventsProvider>
  )
}
