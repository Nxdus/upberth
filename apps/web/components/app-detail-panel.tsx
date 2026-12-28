"use client"

import * as React from "react"
import { useSearchParams } from "next/navigation"
import {
  ActivityIcon,
  ContainerIcon,
  CopyIcon,
  ExternalLinkIcon,
  GitBranchIcon,
  GitPullRequestIcon,
  GlobeIcon,
  HistoryIcon,
  LockKeyholeIcon,
  MoreHorizontalIcon,
  NetworkIcon,
  PencilIcon,
  PlayIcon,
  PlusIcon,
  RocketIcon,
  RotateCcwIcon,
  ScrollTextIcon,
  ServerIcon,
  ShieldIcon,
  SquareIcon,
  TerminalIcon,
  Trash2Icon,
  WebhookIcon,
} from "lucide-react"

import {
  ComposeMetrics,
  ComposeRuntimeLogs,
  CopyUrlButton,
  DockerPreview,
  DomainDnsStatus,
  FUNNEL_PORTS,
  copyValue,
  formatShortTime,
  getRouteBadge,
  getRouteMode,
  getRouteUrl,
  type ComposeService,
} from "@/components/app-detail/app-helpers"
import { DomainBindingForm } from "@/components/app-detail/domain-binding-form"
import { HealthcheckPathForm } from "@/components/app-detail/healthcheck-path-form"
import { ApplicationMetrics } from "@/components/application-metrics"
import {
  AppEnvPanel,
  type EnvSuggestionsState,
} from "@/components/app-env-panel"
import { AppOpsPanel } from "@/components/app-ops-panel"
import { AppPortsAndNodeCard } from "@/components/app-ports-and-node-card"
import { AppRuntimePanel } from "@/components/app-runtime-panel"
import { AppTailscaleSidecarCard } from "@/components/app-tailscale-sidecar-card"
import { ContainerLogsConsole } from "@/components/container-logs-console"
import {
  LogLinesSkeleton,
  MetricsGridSkeleton,
  SelectLoadingLabel,
  TableCardSkeleton,
} from "@/components/loading-states"
import { RouteQrButton } from "@/components/route-qr-button"
import { StatusIndicator } from "@/components/status-indicator"
import { useLiveInvalidation } from "@/components/live-events"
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
import {
  Field,
  FieldError,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { ScrollArea } from "@/components/ui/scroll-area"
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
import { Switch } from "@/components/ui/switch"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { toast } from "@/components/ui/toast"
import { logTextColor, stripLogColors } from "@/lib/log-colors"
import type {
  ApplicationRecord,
  ContainerActionResponse,
  DeploymentLogRecord,
  DeploymentRecord,
  EnvSuggestionsResponse,
  EnvVarPublic,
  NodeRouteItem,
  PreDeployDiffResponse,
  PreviewDeploymentRecord,
  RotateWebhookResponse,
  RouteExposureMode,
  RouteRecord,
  TailscaleProtocol,
  TerminalTicketResponse,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

const VIEWS = {
  deployments: "Deployments",
  logs: "Logs",
  env: "Environment",
  domains: "Domains",
  settings: "Settings",
}

const SETTINGS = {
  general: "General",
  "docker-preview": "Source & build",
  metrics: "Metrics",
  runtime: "Runtime",
  ops: "Operations",
  previews: "PR previews",
}

export function getAppDetailTabLabel(
  searchParams: Pick<URLSearchParams, "get">,
  buildStrategy?: string
): string | null {
  const requested = searchParams.get("tab") ?? "deployments"
  if (requested === "terminal") return "Terminal"
  const section =
    requested === "settings"
      ? (searchParams.get("section") ?? "general")
      : requested
  if (requested === "settings" || Object.hasOwn(SETTINGS, requested)) {
    const setting =
      Object.hasOwn(SETTINGS, section) &&
      (section !== "docker-preview" || buildStrategy !== "prebuilt_image")
        ? (section as keyof typeof SETTINGS)
        : "general"
    return SETTINGS[setting]
  }
  if (requested === "deployments" || !Object.hasOwn(VIEWS, requested)) {
    return null
  }
  return VIEWS[requested as keyof typeof VIEWS]
}

export function AppDetailPanel({
  canDeploy,
  app,
  node,
  nodes = [],
  nodeName,
  environmentName,
  onAppDeleted,
  onRefreshApps,
}: {
  canDeploy: boolean
  app: ApplicationRecord
  node?: NodeSnapshot | null
  nodes?: NodeSnapshot[]
  nodeName?: string | null
  environmentName?: string
  onAppDeleted: (appId: string) => void
  onRefreshApps?: () => void
}) {
  const [deployments, setDeployments] = React.useState<DeploymentRecord[]>([])
  const [appDataLoaded, setAppDataLoaded] = React.useState(false)
  const [restartReview, setRestartReview] = React.useState(false)
  const [deployReview, setDeployReview] = React.useState<{
    noCache?: boolean
  } | null>(null)
  const [deploymentError, setDeploymentError] = React.useState(false)
  const search = useSearchParams()
  const wanted = search.get("deployment")
  const selectedDep = wanted
    ? deployments.find((dep) => dep.id === wanted)
    : deployments[0]
  const selectedDepId = selectedDep?.id
  function selectDeployment(id: string) {
    const url = new URL(window.location.href)
    url.searchParams.set("tab", "deployments")
    url.searchParams.delete("section")
    url.searchParams.set("deployment", id)
    window.history.pushState(null, "", url)
  }
  const [logsByDep, setLogsByDep] = React.useState<
    Record<string, DeploymentLogRecord[]>
  >({})
  const logs = selectedDepId ? (logsByDep[selectedDepId] ?? []) : []

  const [envVars, setEnvVars] = React.useState<EnvVarPublic[]>([])
  const [revealSecrets, setRevealSecrets] = React.useState(false)
  const [routes, setRoutes] = React.useState<RouteRecord[]>([])
  const [nodeRoutes, setNodeRoutes] = React.useState<NodeRouteItem[]>([])
  const [addRouteOpen, setAddRouteOpen] = React.useState(false)
  const [addRouteMode, setAddRouteMode] =
    React.useState<RouteExposureMode>("domain")
  const [editingRoute, setEditingRoute] = React.useState<RouteRecord | null>(
    null
  )
  const [editPort, setEditPort] = React.useState("")
  const [editPath, setEditPath] = React.useState("/")
  const [editFunnel, setEditFunnel] = React.useState(false)
  const [editProtocol, setEditProtocol] =
    React.useState<TailscaleProtocol>("https")
  const [savingRouteEdit, setSavingRouteEdit] = React.useState(false)
  const [togglingRouteId, setTogglingRouteId] = React.useState<string | null>(
    null
  )
  const [diff, setDiff] = React.useState<PreDeployDiffResponse | null>(null)
  const [previews, setPreviews] = React.useState<PreviewDeploymentRecord[]>([])
  const [webhookInfo, setWebhookInfo] =
    React.useState<RotateWebhookResponse | null>(null)
  const [webhookConfigured, setWebhookConfigured] = React.useState(
    app.has_webhook_secret
  )
  const linkedConnectionId = app.github_repo_full_name
    ? app.github_connection_id
    : null
  const [automaticWebhook, setAutomaticWebhook] = React.useState<
    boolean | null
  >(linkedConnectionId ? null : false)

  React.useEffect(() => {
    if (!linkedConnectionId) return
    const controller = new AbortController()

    async function loadWebhookStatus() {
      try {
        const response = await fetch("/api/upberth/github/connections", {
          cache: "no-store",
          signal: controller.signal,
        })
        if (!response.ok) return
        const data = (await response.json()) as {
          connections: { id: string; automatic_webhook: boolean }[]
        }
        if (!controller.signal.aborted) {
          setAutomaticWebhook(
            data.connections.some(
              (connection) =>
                connection.id === linkedConnectionId &&
                connection.automatic_webhook
            )
          )
        }
      } catch {
        // Leave the status unavailable if the connection cannot be checked.
      }
    }

    void loadWebhookStatus()
    return () => controller.abort()
  }, [linkedConnectionId])

  const [deploying, setDeploying] = React.useState(false)
  const [busyContainerAction, setBusyContainerAction] = React.useState<
    "restart" | "stop" | "start" | "inspect" | null
  >(null)
  const [rollbackTargetDep, setRollbackTargetDep] =
    React.useState<DeploymentRecord | null>(null)
  const [rollingBackId, setRollingBackId] = React.useState<string | null>(null)
  const [routeToDelete, setRouteToDelete] = React.useState<{
    id: string
    label: string
  } | null>(null)
  const [removingRouteId, setRemovingRouteId] = React.useState<string | null>(
    null
  )
  const [savingPreview, setSavingPreview] = React.useState(false)
  const [rotatingWebhook, setRotatingWebhook] = React.useState(false)
  const [confirmRotateWebhookOpen, setConfirmRotateWebhookOpen] =
    React.useState(false)
  const [deleteOpen, setDeleteOpen] = React.useState(false)
  const [deleteName, setDeleteName] = React.useState("")
  const [deleting, setDeleting] = React.useState(false)

  // Env form state
  const [envKey, setEnvKey] = React.useState("")
  const [envValue, setEnvValue] = React.useState("")
  const [envBuildTime, setEnvBuildTime] = React.useState(false)
  const [envSecret, setEnvSecret] = React.useState(true)
  const [savingEnv, setSavingEnv] = React.useState(false)
  const [savingEnvKey, setSavingEnvKey] = React.useState<string | null>(null)
  const [envEditor, setEnvEditor] = React.useState<"add" | "edit" | null>(null)
  const envEditorValueRef = React.useRef<HTMLInputElement>(null)
  const duplicateEnvKey =
    envEditor === "add" &&
    envVars.some((variable) => variable.key === envKey.trim())
  const [envToDelete, setEnvToDelete] = React.useState<string | null>(null)
  const [envRetry, setEnvRetry] = React.useState(0)

  const isCompose = app.build_strategy === "compose"
  const requested = search.get("tab") ?? "deployments"
  const section =
    requested === "settings" ? (search.get("section") ?? "general") : requested
  const setting =
    Object.hasOwn(SETTINGS, section) &&
    (section !== "docker-preview" || app.build_strategy !== "prebuilt_image")
      ? section
      : "general"
  const topTab = Object.hasOwn(VIEWS, requested)
    ? requested
    : Object.hasOwn(SETTINGS, requested)
      ? "settings"
      : "deployments"
  const activeTab =
    requested === "terminal"
      ? "terminal"
      : topTab === "settings"
        ? setting
        : topTab
  function setActiveTab(value: string) {
    const url = new URL(window.location.href)
    if (Object.hasOwn(SETTINGS, value)) {
      url.searchParams.set("tab", "settings")
      url.searchParams.set("section", value)
    } else {
      url.searchParams.set("tab", value)
      url.searchParams.delete("section")
    }
    if (value !== "deployments") url.searchParams.delete("deployment")
    window.history.pushState(null, "", url)
  }
  const effectiveActiveDeploymentId =
    app.active_deployment_id ??
    deployments.find((d) => d.status.toLowerCase() === "running")?.id ??
    null
  const [envSuggestions, setEnvSuggestions] =
    React.useState<EnvSuggestionsState | null>(null)
  const canDetectEnv =
    Boolean(app.git_repository) && app.build_strategy !== "prebuilt_image"

  React.useEffect(() => {
    if (activeTab !== "env" || !canDetectEnv) return
    const controller = new AbortController()

    async function detectEnv() {
      try {
        const response = await fetch(
          `/api/upberth/applications/${app.id}/env-suggestions`,
          { signal: controller.signal }
        )
        if (!response.ok) {
          const data = await response.json()
          throw new Error(
            data.error || "Could not detect environment variables"
          )
        }
        const data = (await response.json()) as EnvSuggestionsResponse
        if (!controller.signal.aborted) {
          setEnvSuggestions({ suggestions: data.suggestions ?? [] })
        }
      } catch (error) {
        if (!controller.signal.aborted) {
          setEnvSuggestions({
            suggestions: [],
            error:
              error instanceof Error
                ? error.message
                : "Could not detect environment variables",
          })
        }
      }
    }

    void detectEnv()
    return () => controller.abort()
  }, [
    activeTab,
    app.id,
    app.git_branch,
    app.git_repository,
    app.compose_path,
    app.dockerfile_path,
    canDetectEnv,
    envRetry,
  ])
  const [serviceRetry, setServiceRetry] = React.useState(0)
  const [serviceResult, setServiceResult] = React.useState<{
    key: string
    services?: ComposeService[]
    error?: string
  } | null>(null)
  const [terminalChoice, setTerminalChoice] = React.useState("")
  const includeStoppedServices =
    activeTab !== "domains" && activeTab !== "terminal"
  const serviceKey = JSON.stringify([
    app.id,
    effectiveActiveDeploymentId,
    app.git_branch,
    app.compose_path,
    deployments[0]?.id,
    includeStoppedServices,
    serviceRetry,
  ])
  const loadComposeServices =
    isCompose &&
    (activeTab === "domains" ||
      activeTab === "terminal" ||
      Boolean(effectiveActiveDeploymentId))
  const currentServices =
    serviceResult?.key === serviceKey ? serviceResult : null
  const composeServices = currentServices?.services ?? []
  const runningServices = composeServices.filter(
    (service) => service.container_id
  )
  const metricsUrl = `/api/upberth/applications/${app.id}/container/stats`
  const terminalService =
    runningServices.find((service) => service.name === terminalChoice)?.name ??
    runningServices[0]?.name ??
    ""
  const servicePlaceholder = !currentServices
    ? "Loading services…"
    : currentServices.error
      ? "Services unavailable"
      : "Select service"
  const composeRequestRef = React.useRef<AbortController | null>(null)
  const reloadComposeServices = React.useCallback(async () => {
    if (!loadComposeServices || document.hidden) return
    composeRequestRef.current?.abort()
    const request = new AbortController()
    composeRequestRef.current = request
    const { signal } = request
    try {
      const response = await fetch(
        `/api/upberth/applications/${app.id}/compose-services${includeStoppedServices ? "?include_stopped=true" : ""}`,
        {
          cache: "no-store",
          signal,
        }
      )
      if (signal.aborted) return
      if (!response.ok) {
        const data = await response.json().catch(() => null)
        throw new Error(data?.error ?? "Could not load Compose services.")
      }
      const services = (await response.json()) as ComposeService[]
      if (!signal.aborted) setServiceResult({ key: serviceKey, services })
    } catch (error) {
      if (!signal.aborted) {
        setServiceResult({
          key: serviceKey,
          error:
            error instanceof Error
              ? error.message
              : "Could not load Compose services.",
        })
      }
    }
  }, [app.id, includeStoppedServices, loadComposeServices, serviceKey])

  React.useEffect(() => {
    if (!loadComposeServices) return
    const timer = window.setTimeout(() => {
      void reloadComposeServices()
    }, 0)
    return () => {
      window.clearTimeout(timer)
      composeRequestRef.current?.abort()
    }
  }, [loadComposeServices, reloadComposeServices])

  useLiveInvalidation(
    ["containers", "deployments", "routes", "nodes"],
    () => {
      void reloadComposeServices()
    },
    {
      enabled: loadComposeServices,
      fallbackIntervalMs: 30_000,
    }
  )

  const serviceError = currentServices?.error && (
    <Alert variant="destructive">
      <AlertTitle>Could not load services</AlertTitle>
      <AlertDescription>{currentServices.error}</AlertDescription>
      <AlertAction>
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() => setServiceRetry((retry) => retry + 1)}
        >
          Retry
        </Button>
      </AlertAction>
    </Alert>
  )

  const [wildcardBase, setWildcardBase] = React.useState<string | null>(null)

  // PR preview settings state
  const [prEnabled, setPrEnabled] = React.useState(app.pr_previews_enabled)
  const [previewDomain, setPreviewDomain] = React.useState(
    app.preview_base_domain ?? ""
  )

  // Interactive Web Terminal state
  const [termConnecting, setTermConnecting] = React.useState(false)
  const [termConnected, setTermConnected] = React.useState(false)
  const [termOutput, setTermOutput] = React.useState<string[]>([])
  const [termInput, setTermInput] = React.useState("")
  const termWsRef = React.useRef<WebSocket | null>(null)

  const loadAppData = React.useCallback(async () => {
    try {
      const [depRes, envRes, routeRes, diffRes, prevRes, nodeRouteRes] =
        await Promise.all([
          fetch(`/api/upberth/applications/${app.id}/deployments`, {
            cache: "no-store",
          }),
          fetch(
            `/api/upberth/applications/${app.id}/env?reveal=${revealSecrets ? "true" : "false"}`,
            { cache: "no-store" }
          ),
          fetch(`/api/upberth/applications/${app.id}/routes`, {
            cache: "no-store",
          }),
          fetch(`/api/upberth/applications/${app.id}/diff`, {
            cache: "no-store",
          }),
          fetch(`/api/upberth/applications/${app.id}/previews`, {
            cache: "no-store",
          }),
          node?.node_id
            ? fetch(`/api/upberth/nodes/${node.node_id}/routes`, {
                cache: "no-store",
              })
            : Promise.resolve(null),
        ])

      if (depRes.ok) {
        const d = (await depRes.json()) as { deployments?: DeploymentRecord[] }
        const list = Array.isArray(d?.deployments) ? d.deployments : []
        setDeployments(list)
      }
      setDeploymentError(!depRes.ok)
      if (envRes.ok) {
        const e = (await envRes.json()) as { env_vars?: EnvVarPublic[] }
        setEnvVars(Array.isArray(e?.env_vars) ? e.env_vars : [])
      }
      if (routeRes.ok) {
        const r = (await routeRes.json()) as { routes?: RouteRecord[] }
        setRoutes(Array.isArray(r?.routes) ? r.routes : [])
      }
      if (nodeRouteRes?.ok) {
        const nr = (await nodeRouteRes.json()) as { routes?: NodeRouteItem[] }
        setNodeRoutes(Array.isArray(nr?.routes) ? nr.routes : [])
      }
      if (diffRes.ok) {
        setDiff((await diffRes.json()) as PreDeployDiffResponse)
      }
      if (prevRes.ok) {
        const p = (await prevRes.json()) as {
          previews?: PreviewDeploymentRecord[]
        }
        setPreviews(Array.isArray(p?.previews) ? p.previews : [])
      }
    } catch {
      setDeploymentError(true)
    } finally {
      setAppDataLoaded(true)
    }
  }, [app.id, revealSecrets, node?.node_id])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      try {
        const res = await fetch("/api/upberth/domains/settings", {
          cache: "no-store",
        })
        if (res.ok && active) {
          const d = (await res.json()) as { wildcard_domain: string | null }
          setWildcardBase(d.wildcard_domain)
        }
      } catch {
        // wildcard shortcut is optional
      }
    })()
    return () => {
      active = false
    }
  }, [])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      if (active) await loadAppData()
    })()
    return () => {
      active = false
    }
  }, [loadAppData])

  const hasInProgressDeployment = deployments.some((dep) => {
    const s = dep.status.toLowerCase()
    return (
      s === "queued" ||
      s === "building" ||
      s === "healthchecking" ||
      s === "switching" ||
      s === "pending" ||
      s === "provisioning" ||
      s === "restarting"
    )
  })

  const prevInProgressRef = React.useRef(false)
  React.useEffect(() => {
    if (prevInProgressRef.current && !hasInProgressDeployment) {
      onRefreshApps?.()
    }
    prevInProgressRef.current = hasInProgressDeployment
  }, [hasInProgressDeployment, onRefreshApps])

  // Live-refresh deployment status via shared SSE invalidation stream (pauses in hidden tabs)
  const deploymentsInFlightRef = React.useRef(false)
  const deploymentsControllerRef = React.useRef<AbortController | null>(null)
  const refreshDeploymentsSilent = React.useCallback(async () => {
    if (deploymentsInFlightRef.current || document.visibilityState !== "visible")
      return
    deploymentsInFlightRef.current = true
    const controller = new AbortController()
    deploymentsControllerRef.current = controller
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/deployments`,
        { cache: "no-store", signal: controller.signal }
      )
      if (!res.ok) return
      const d = (await res.json()) as { deployments?: DeploymentRecord[] }
      if (!controller.signal.aborted) {
        const list = Array.isArray(d?.deployments) ? d.deployments : []
        setDeployments(list)
      }
    } catch {
      // Ignore transient network/abort errors during background refresh
    } finally {
      deploymentsInFlightRef.current = false
    }
  }, [app.id])

  React.useEffect(() => {
    return () => {
      deploymentsControllerRef.current?.abort()
    }
  }, [app.id])

  useLiveInvalidation(
    ["deployments", "applications", "nodes"],
    () => {
      void refreshDeploymentsSilent()
    },
    {
      fallbackIntervalMs: hasInProgressDeployment ? 10_000 : undefined,
    }
  )

  React.useEffect(() => {
    if (activeTab !== "terminal") return
    return () => {
      termWsRef.current?.close()
    }
  }, [activeTab])

  // Subscribe to SSE live logs for the selected deployment
  React.useEffect(() => {
    if (activeTab !== "deployments" || !selectedDepId) return
    const depId = selectedDepId
    const es = new EventSource(`/api/upberth/deployments/${depId}/logs/stream`)
    es.addEventListener("log", (event) => {
      try {
        const entry = JSON.parse(
          (event as MessageEvent<string>).data
        ) as DeploymentLogRecord
        setLogsByDep((prev) => {
          const current = prev[depId] ?? []
          if (current.some((p) => p.sequence === entry.sequence)) return prev
          const next = [...current, entry].sort(
            (a, b) => a.sequence - b.sequence
          )
          return { ...prev, [depId]: next }
        })
      } catch {
        // Ignore malformed event payloads
      }
    })
    return () => es.close()
  }, [activeTab, selectedDepId])

  async function triggerDeploy(options?: { noCache?: boolean }) {
    if (!canDeploy || deploying) return
    const noCache = Boolean(options?.noCache)
    setDeploying(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}/deploy`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(noCache ? { no_cache: true } : {}),
      })
      const data = await res.json()
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Deployment failed",
          description: data.error ?? "Failed to trigger deployment",
        })
        return
      }
      const created = data as DeploymentRecord
      setDeployments((prev) => [created, ...prev])
      selectDeployment(created.id)
      onRefreshApps?.()
      toast.add({
        type: "success",
        title: noCache ? "Deployment queued (no cache)" : "Deployment queued",
        description: app.name,
      })
    } finally {
      setDeploying(false)
    }
  }

  async function triggerRollback(targetDepId: string) {
    if (!canDeploy || rollingBackId) return
    setRollingBackId(targetDepId)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/deployments/${targetDepId}/rollback`,
        { method: "POST" }
      )
      const data = await res.json()
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Rollback failed",
          description: data.error,
        })
        return
      }
      const created = data as DeploymentRecord
      setDeployments((prev) => [created, ...prev])
      selectDeployment(created.id)
      setRollbackTargetDep(null)
      onRefreshApps?.()
      toast.add({
        type: "success",
        title: "Rollback dispatched",
        description: `Release ${targetDepId.slice(0, 8)}`,
      })
    } finally {
      setRollingBackId(null)
    }
  }

  async function runContainerAction(
    action: "restart" | "stop" | "start" | "inspect"
  ) {
    if (busyContainerAction) return
    setBusyContainerAction(action)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/container/${action}`,
        { method: "POST" }
      )
      const data = await res.json()
      if (!res.ok) {
        toast.add({
          type: "error",
          title: `Container ${action} failed`,
          description: data.error,
        })
        return
      }
      const result = data as ContainerActionResponse
      if (result.success) {
        toast.add({
          type: "success",
          title: `Container ${action} completed`,
          description: result.output || undefined,
        })
        onRefreshApps?.()
        await loadAppData()
      } else {
        toast.add({
          type: "error",
          title: `Container ${action} failed`,
          description: result.error ?? undefined,
        })
      }
    } finally {
      setBusyContainerAction(null)
    }
  }

  async function connectTerminal() {
    setTermConnecting(true)
    if (isCompose) setTerminalChoice(terminalService)
    const serviceQuery = isCompose
      ? `?service=${encodeURIComponent(terminalService)}`
      : ""
    try {
      await openTerminal(serviceQuery)
    } catch (error) {
      setTermConnecting(false)
      toast.add({
        type: "error",
        title: "Terminal unavailable",
        description: error instanceof Error ? error.message : undefined,
      })
    }
  }

  async function openTerminal(serviceQuery: string) {
    const res = await fetch(
      `/api/upberth/applications/${app.id}/terminal/ticket${serviceQuery}`,
      { method: "POST" }
    )
    const data = await res.json()
    if (!res.ok) throw new Error(data.error ?? "Unable to mint terminal ticket")
    const ticket = data as TerminalTicketResponse
    termWsRef.current?.close()
    const ws = new WebSocket(ticket.ws_url)
    termWsRef.current = ws
    setTermOutput([
      `Connecting to container ${ticket.container_name} (/bin/sh)...`,
    ])
    ws.onopen = () => {
      setTermConnecting(false)
      setTermConnected(true)
    }
    ws.onmessage = (ev) => {
      setTermOutput((prev) => [...prev, String(ev.data)])
    }
    ws.onclose = () => {
      setTermConnecting(false)
      setTermConnected(false)
      setTermOutput((prev) => [...prev, "[disconnected]"])
    }
  }

  function sendTerminalCommand(e: React.FormEvent) {
    e.preventDefault()
    if (!termWsRef.current || termWsRef.current.readyState !== WebSocket.OPEN) {
      return
    }
    const line = `${termInput}\n`
    setTermOutput((prev) => [...prev, `$ ${termInput}`])
    termWsRef.current.send(line)
    setTermInput("")
  }

  function openEnvEditor(variable?: EnvVarPublic) {
    setEnvKey(variable?.key ?? "")
    setEnvValue(variable?.is_secret ? "" : (variable?.value ?? ""))
    setEnvBuildTime(variable?.is_build_time ?? false)
    setEnvSecret(variable?.is_secret ?? true)
    setEnvEditor(variable ? "edit" : "add")
  }

  async function saveEnv(e: React.FormEvent) {
    e.preventDefault()
    if (duplicateEnvKey) return
    if (await persistEnv(envKey.trim(), envValue, envBuildTime, envSecret)) {
      setEnvValue("")
      setEnvEditor(null)
    }
  }

  async function persistEnv(
    key: string,
    value: string,
    isBuildTime: boolean,
    isSecret: boolean
  ) {
    if (savingEnv) return false
    setSavingEnv(true)
    setSavingEnvKey(key)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}/env`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          key,
          value,
          is_build_time: isBuildTime,
          is_secret: isSecret,
        }),
      })
      const data = await res.json()
      if (!res.ok) throw new Error(data.error)

      const saved = data as EnvVarPublic
      setEnvVars((vars) =>
        [...vars.filter((variable) => variable.key !== key), saved].sort(
          (a, b) => a.key.localeCompare(b.key)
        )
      )
      toast.add({
        type: "success",
        title: "Environment variable saved",
        description: key,
      })
      await loadAppData()
      return true
    } catch (error) {
      toast.add({
        type: "error",
        title: "Failed to save env variable",
        description: error instanceof Error ? error.message : undefined,
      })
      return false
    } finally {
      setSavingEnv(false)
      setSavingEnvKey(null)
    }
  }

  async function removeEnv(key: string) {
    if (savingEnv) return
    setSavingEnv(true)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/env/${encodeURIComponent(key)}`,
        { method: "DELETE" }
      )
      if (!res.ok) throw new Error()
      setEnvVars((vars) => vars.filter((variable) => variable.key !== key))
      setEnvToDelete(null)
      toast.add({
        type: "success",
        title: "Environment variable removed",
        description: key,
      })
      await loadAppData()
    } catch {
      toast.add({ type: "error", title: "Failed to remove env variable" })
    } finally {
      setSavingEnv(false)
    }
  }

  const previewExample = `pr-42.${app.slug}.${previewDomain.trim() || "preview.example.com"}`

  function addBoundRoute(route: RouteRecord) {
    setRoutes((current) =>
      [...current, route].sort((a, b) => a.host.localeCompare(b.host))
    )
    void loadAppData()
  }

  function openEditRoute(route: RouteRecord) {
    setEditingRoute(route)
    setEditPort(String(route.listen_port ?? 443))
    setEditPath(route.path_prefix || "/")
    setEditFunnel(Boolean(route.tailscale_funnel))
    setEditProtocol(route.tailscale_protocol ?? "https")
  }

  async function saveRouteEdit(e: React.FormEvent) {
    e.preventDefault()
    if (!editingRoute || savingRouteEdit) return
    const parsedPort = Number(editPort)
    if (!Number.isInteger(parsedPort) || parsedPort < 1 || parsedPort > 65535) {
      toast.add({
        type: "error",
        title: "Enter a port from 1 to 65535",
      })
      return
    }
    setSavingRouteEdit(true)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/routes/${editingRoute.id}`,
        {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            listen_port: parsedPort,
            path_prefix: editProtocol === "tcp" ? "/" : editPath.trim() || "/",
            tailscale_funnel: editFunnel,
            tailscale_protocol: editProtocol,
          }),
        }
      )
      const data = (await res.json().catch(() => ({}))) as Partial<
        RouteRecord & { error?: string }
      >
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to update route",
          description: data.error ?? undefined,
        })
        return
      }
      setEditingRoute(null)
      if (data.reconcile_status === "error") {
        toast.add({
          type: "error",
          title: "Route updated, but failed to apply on node",
          description: data.reconcile_error ?? undefined,
        })
      } else {
        toast.add({
          type: "success",
          title: "Route updated",
        })
      }
      await loadAppData()
    } finally {
      setSavingRouteEdit(false)
    }
  }

  async function toggleRouteFunnel(route: RouteRecord) {
    if (togglingRouteId) return
    const nextFunnel = !route.tailscale_funnel
    // Funnel only allows ports 443, 8443, or 10000; guide the user instead of failing with 400.
    if (
      nextFunnel &&
      !(FUNNEL_PORTS as readonly number[]).includes(route.listen_port ?? 443)
    ) {
      setEditingRoute(route)
      setEditPort("443")
      setEditPath(route.path_prefix || "/")
      setEditFunnel(true)
      setEditProtocol(route.tailscale_protocol ?? "https")
      return
    }
    setTogglingRouteId(route.id)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/routes/${route.id}`,
        {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ tailscale_funnel: nextFunnel }),
        }
      )
      const data = (await res.json().catch(() => ({}))) as Partial<
        RouteRecord & { error?: string }
      >
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Could not switch Tailscale scope",
          description: data.error ?? undefined,
        })
        return
      }
      if (data.reconcile_status === "error") {
        toast.add({
          type: "error",
          title: "Scope updated, but failed to apply on node",
          description: data.reconcile_error ?? undefined,
        })
      } else {
        toast.add({
          type: "success",
          title: nextFunnel
            ? "Switched to Public Funnel"
            : "Switched to Tailnet Private",
        })
      }
      await loadAppData()
    } finally {
      setTogglingRouteId(null)
    }
  }

  async function removeRoute(routeId: string) {
    if (removingRouteId) return
    setRemovingRouteId(routeId)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/routes/${routeId}`,
        { method: "DELETE" }
      )
      if (res.ok) {
        setRouteToDelete(null)
        toast.add({ type: "success", title: "Route removed" })
        await loadAppData()
      } else {
        toast.add({ type: "error", title: "Failed to remove route" })
      }
    } finally {
      setRemovingRouteId(null)
    }
  }

  async function savePreviewSettings(e: React.FormEvent) {
    e.preventDefault()
    if (savingPreview) return
    setSavingPreview(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          pr_previews_enabled: prEnabled,
          preview_base_domain: previewDomain.trim() || null,
        }),
      })
      if (!res.ok) {
        const data = await res.json()
        toast.add({
          type: "error",
          title: "Failed to update PR previews",
          description: data.error,
        })
        return
      }
      toast.add({ type: "success", title: "PR preview settings saved" })
      onRefreshApps?.()
      await loadAppData()
    } finally {
      setSavingPreview(false)
    }
  }

  async function rotateWebhook() {
    if (rotatingWebhook) return
    setRotatingWebhook(true)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/webhook-secret`,
        { method: "POST" }
      )
      const data = await res.json()
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to generate webhook secret",
          description: data.error,
        })
        return
      }
      setConfirmRotateWebhookOpen(false)
      setWebhookConfigured(true)
      setWebhookInfo(data as RotateWebhookResponse)
      toast.add({ type: "success", title: "Webhook secret generated" })
      onRefreshApps?.()
    } finally {
      setRotatingWebhook(false)
    }
  }

  const previewDirty =
    prEnabled !== app.pr_previews_enabled ||
    previewDomain.trim() !== (app.preview_base_domain ?? "").trim()

  async function handleDeleteApp() {
    setDeleting(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}`, {
        method: "DELETE",
      })
      if (res.ok) {
        setDeleteOpen(false)
        toast.add({
          type: "success",
          title: "Application deleted",
          description: app.name,
        })
        onAppDeleted(app.id)
      } else {
        toast.add({ type: "error", title: "Failed to delete application" })
      }
    } finally {
      setDeleting(false)
    }
  }

  const activeRelease = deployments.find(
    (dep) => dep.id === app.active_deployment_id
  )
  const headerStatus = React.useMemo(() => {
    const depStatus = activeRelease?.status ?? "unknown"
    if (node?.status === "offline")
      return { status: "offline", label: "Node offline" }
    if (
      depStatus.toLowerCase() === "running" &&
      isCompose &&
      currentServices?.services
    ) {
      if (runningServices.length === 0) {
        return { status: "stopped", label: "Stopped" }
      }
      if (runningServices.length < composeServices.length) {
        return {
          status: "degraded",
          label: `Degraded (${runningServices.length}/${composeServices.length})`,
        }
      }
      return { status: "running", label: "All services running" }
    }
    return { status: "unknown", label: "Runtime status unknown" }
  }, [
    activeRelease?.status,
    node?.status,
    isCompose,
    currentServices?.services,
    runningServices.length,
    composeServices.length,
  ])

  const primaryRouteUrl = React.useMemo(() => {
    for (const route of routes) {
      const resolved = getRouteUrl(route, node)
      if (resolved.href) return resolved
    }
    return null
  }, [routes, node])

  return (
    <div className="flex flex-col gap-6 md:min-h-0 md:flex-1">
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-2">
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="min-w-0 text-2xl font-semibold tracking-tight break-words">
              {app.name}
            </h1>
            {environmentName && (
              <Badge variant="outline">{environmentName}</Badge>
            )}
            <StatusIndicator
              status={headerStatus.status}
              label={headerStatus.label}
            />
          </div>

          <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-xs text-muted-foreground">
            <span className="inline-flex min-w-0 items-center gap-1.5 font-mono">
              {app.git_repository ? (
                <>
                  <GitBranchIcon className="size-3.5 shrink-0" />
                  <span className="truncate">
                    {app.github_repo_full_name ?? app.git_repository} (
                    {app.git_branch ?? "main"})
                  </span>
                </>
              ) : (
                <>
                  <ContainerIcon className="size-3.5 shrink-0" />
                  <span className="truncate">
                    {app.image ?? "No source configured"}
                  </span>
                </>
              )}
            </span>
            <Badge variant="secondary" className="font-mono font-normal">
              {app.build_strategy}
            </Badge>
            <span className="font-mono tabular-nums">
              :{app.container_port}
            </span>
            {nodeName && (
              <span className="inline-flex items-center gap-1.5">
                <ServerIcon className="size-3.5 shrink-0" />
                {nodeName}
              </span>
            )}
            {primaryRouteUrl?.href && (
              <a
                href={primaryRouteUrl.href}
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex min-w-0 items-center gap-1 font-mono text-foreground underline-offset-4 hover:underline"
              >
                <span className="truncate">{primaryRouteUrl.display}</span>
                <ExternalLinkIcon className="size-3.5 shrink-0 text-muted-foreground" />
              </a>
            )}
          </div>
        </div>

        {canDeploy && (
          <div className="flex flex-wrap items-center gap-2">
            {(() => {
              const normalizedStatus = headerStatus.status.toLowerCase()
              const isRunning =
                normalizedStatus === "running" ||
                normalizedStatus === "degraded" ||
                (node?.status !== "offline" &&
                  activeRelease?.status === "running")
              const hasDeployed = deployments.length > 0

              return (
                <>
                  <Button
                    onClick={() => setDeployReview({})}
                    disabled={deploying}
                  >
                    {deploying ? (
                      <Spinner data-icon="inline-start" />
                    ) : hasDeployed ? (
                      <RotateCcwIcon data-icon="inline-start" />
                    ) : (
                      <PlayIcon data-icon="inline-start" />
                    )}
                    {deploying
                      ? "Deploying…"
                      : hasDeployed
                        ? "Redeploy"
                        : "Deploy"}
                  </Button>

                  <Button
                    variant="outline"
                    onClick={() => setActiveTab("terminal")}
                  >
                    <TerminalIcon data-icon="inline-start" />
                    Terminal
                  </Button>

                  <DropdownMenu>
                    <DropdownMenuTrigger
                      render={
                        <Button
                          size="icon"
                          variant="outline"
                          aria-label="Application actions"
                        />
                      }
                    >
                      <MoreHorizontalIcon />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="min-w-48">
                      {(app.build_strategy !== "prebuilt_image" ||
                        hasDeployed) && (
                        <>
                          <DropdownMenuGroup>
                            {app.build_strategy !== "prebuilt_image" && (
                              <DropdownMenuItem
                                disabled={deploying}
                                onClick={() =>
                                  setDeployReview({ noCache: true })
                                }
                              >
                                <RotateCcwIcon />
                                <span>
                                  {hasDeployed
                                    ? "Redeploy Without Cache"
                                    : "Deploy Without Cache"}
                                </span>
                              </DropdownMenuItem>
                            )}
                            {isRunning ? (
                              <>
                                <DropdownMenuItem
                                  disabled={Boolean(busyContainerAction)}
                                  onClick={() => setRestartReview(true)}
                                >
                                  <RotateCcwIcon />
                                  <span>Restart</span>
                                </DropdownMenuItem>
                                <DropdownMenuItem
                                  disabled={Boolean(busyContainerAction)}
                                  onClick={() =>
                                    void runContainerAction("stop")
                                  }
                                >
                                  <SquareIcon />
                                  <span>
                                    {busyContainerAction === "stop"
                                      ? "Stopping…"
                                      : "Stop"}
                                  </span>
                                </DropdownMenuItem>
                              </>
                            ) : hasDeployed ? (
                              <DropdownMenuItem
                                disabled={Boolean(busyContainerAction)}
                                onClick={() => void runContainerAction("start")}
                              >
                                <PlayIcon />
                                <span>Start</span>
                              </DropdownMenuItem>
                            ) : null}
                          </DropdownMenuGroup>
                          <DropdownMenuSeparator />
                        </>
                      )}
                      <DropdownMenuGroup>
                        <DropdownMenuItem
                          variant="destructive"
                          onClick={() => {
                            setDeleteName("")
                            setDeleteOpen(true)
                          }}
                        >
                          <Trash2Icon />
                          <span>Delete Application</span>
                        </DropdownMenuItem>
                      </DropdownMenuGroup>
                    </DropdownMenuContent>
                  </DropdownMenu>
                </>
              )
            })()}
          </div>
        )}
      </div>

      <Tabs
        value={topTab}
        onValueChange={(value) => {
          if (typeof value === "string") setActiveTab(value)
        }}
        className="min-w-0 gap-5 md:min-h-0 md:flex-1 md:[&>[data-slot=tabs-content]]:-m-1 md:[&>[data-slot=tabs-content]]:min-h-0 md:[&>[data-slot=tabs-content]]:overflow-y-auto md:[&>[data-slot=tabs-content]]:p-1"
      >
        <TabsList
          aria-label="Application"
          variant="line"
          className="w-full justify-start border-b"
        >
          {Object.entries(VIEWS).map(([value, label]) => (
            <TabsTrigger key={value} value={value} className="flex-none">
              {label}
            </TabsTrigger>
          ))}
        </TabsList>

        {/* DEPLOYMENTS TAB */}
        <TabsContent value="deployments" className="flex flex-col gap-4">
          {deploymentError && (
            <Alert variant="destructive">
              <AlertTitle>Unable to load deployment history</AlertTitle>
              <AlertDescription>
                Try loading the release list again.
              </AlertDescription>
              <AlertAction>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => void loadAppData()}
                >
                  Retry
                </Button>
              </AlertAction>
            </Alert>
          )}
          {appDataLoaded && wanted && !selectedDep && (
            <Alert>
              <AlertTitle>Deployment is unavailable</AlertTitle>
              <AlertDescription>
                Choose a release from the loaded history to view its logs.
              </AlertDescription>
            </Alert>
          )}
          {diff && diff.has_changes && (
            <Alert>
              <AlertTitle className="flex flex-wrap items-center justify-between gap-2">
                <span>Pending changes</span>
                <span className="font-mono text-xs font-normal text-muted-foreground tabular-nums">
                  {diff.changed_fields.length} config · +
                  {diff.added_env_keys.length} / -{diff.removed_env_keys.length}{" "}
                  env
                </span>
              </AlertTitle>
              <AlertDescription>
                <div className="flex flex-wrap items-center gap-1.5 pt-1 font-mono">
                  {diff.changed_fields.map((f) => (
                    <Badge key={f.field} variant="outline">
                      {f.field}: {f.previous || "∅"} → {f.current || "∅"}
                    </Badge>
                  ))}
                  {diff.added_env_keys.map((k) => (
                    <Badge key={`+${k}`} variant="outline">
                      +{k}
                    </Badge>
                  ))}
                  {diff.removed_env_keys.map((k) => (
                    <Badge key={`-${k}`} variant="destructive">
                      -{k}
                    </Badge>
                  ))}
                </div>
              </AlertDescription>
            </Alert>
          )}

          {!appDataLoaded ? (
            <Card
              role="status"
              aria-label="Loading deployments…"
              className="overflow-hidden lg:min-h-64 lg:flex-1"
            >
              <CardContent className="grid grid-cols-1 gap-0 p-0 lg:h-full lg:grid-cols-[15rem_minmax(0,1fr)]">
                <div className="flex flex-col border-b lg:border-r lg:border-b-0">
                  <div className="flex h-12 shrink-0 items-center justify-between border-b px-4">
                    <Skeleton className="h-4 w-16" />
                    <Skeleton className="h-4 w-6" />
                  </div>
                  <div className="flex flex-col divide-y">
                    {Array.from({ length: 3 }).map((_, idx) => (
                      <div key={idx} className="flex flex-col gap-1.5 px-4 py-3">
                        <div className="flex items-center justify-between gap-2">
                          <Skeleton className="h-3.5 w-20" />
                          <Skeleton className="h-5 w-14 rounded-full" />
                        </div>
                        <Skeleton className="h-3 w-36 max-w-full" />
                      </div>
                    ))}
                  </div>
                </div>
                <div className="p-4">
                  <LogLinesSkeleton rows={10} />
                </div>
              </CardContent>
            </Card>
          ) : deployments.length === 0 && !deploymentError ? (
            <Empty className="min-h-80 border md:max-h-[600px]">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <RocketIcon />
                </EmptyMedia>
                <EmptyTitle>No deployments yet</EmptyTitle>
                <EmptyDescription>
                  Dispatch your first release to stream live build and deploy
                  logs.
                </EmptyDescription>
              </EmptyHeader>
              <EmptyContent>
                <Button
                  variant="outline"
                  onClick={() => setDeployReview({})}
                  disabled={!canDeploy || deploying}
                >
                  {deploying ? (
                    <Spinner data-icon="inline-start" />
                  ) : (
                    <PlayIcon data-icon="inline-start" />
                  )}
                  {deploying ? "Deploying…" : "Deploy now"}
                </Button>
              </EmptyContent>
            </Empty>
          ) : (
            <Card className="overflow-hidden p-0 lg:min-h-64 lg:flex-1">
              <CardContent className="grid grid-cols-1 gap-0 p-0 lg:h-full lg:grid-cols-[15rem_minmax(0,1fr)] lg:grid-rows-[minmax(0,1fr)]">
                {/* Releases rail */}
                <div className="flex flex-col border-b lg:border-r lg:border-b-0">
                  <div className="flex h-12 shrink-0 items-center justify-between border-b px-4 text-xs text-muted-foreground">
                    <span className="font-medium text-foreground">
                      Releases
                    </span>
                    <Badge variant="secondary" className="font-mono">
                      {deployments.length}
                    </Badge>
                  </div>
                  <ScrollArea className="max-h-96 overflow-hidden lg:h-auto lg:max-h-none lg:min-h-0 lg:flex-1">
                    <div className="flex flex-col divide-y">
                      {deployments.map((dep) => {
                        const isSelected = selectedDep?.id === dep.id
                        const isActiveRelease =
                          dep.id === effectiveActiveDeploymentId
                        const canRollback = Boolean(
                          canDeploy &&
                          dep.image_tag &&
                          !dep.image_tag.startsWith("compose:")
                        )
                        return (
                          <div
                            key={dep.id}
                            className={cn(
                              "flex items-center gap-1 pr-2 transition-colors hover:bg-muted/50",
                              isSelected && "bg-accent"
                            )}
                          >
                            <button
                              type="button"
                              onClick={() => selectDeployment(dep.id)}
                              aria-current={isSelected ? "true" : undefined}
                              className="flex min-w-0 flex-1 flex-col gap-1.5 px-4 py-3 text-left focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
                            >
                              <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1">
                                <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1">
                                  <span className="font-mono text-xs font-medium">
                                    {dep.commit_sha
                                      ? dep.commit_sha.slice(0, 7)
                                      : dep.id.slice(0, 8)}
                                  </span>
                                  {isActiveRelease && (
                                    <Badge variant="secondary">Active</Badge>
                                  )}
                                  {dep.rollback_from_id && (
                                    <Badge variant="outline">rollback</Badge>
                                  )}
                                  {dep.preview_pr_number && (
                                    <Badge variant="outline">
                                      PR #{dep.preview_pr_number}
                                    </Badge>
                                  )}
                                </div>
                                <StatusIndicator
                                  status={dep.status}
                                  label={
                                    dep.status.toLowerCase() === "running"
                                      ? "Success"
                                      : undefined
                                  }
                                />
                              </div>
                              <span className="truncate font-mono text-xs text-muted-foreground tabular-nums">
                                {formatShortTime(dep.created_at)}
                              </span>
                            </button>
                            {canRollback && (
                              <Tooltip>
                                <TooltipTrigger
                                  render={
                                    <Button
                                      type="button"
                                      size="icon-sm"
                                      variant="ghost"
                                      disabled={Boolean(rollingBackId)}
                                      onClick={() => setRollbackTargetDep(dep)}
                                      aria-label={`Rollback to ${dep.id.slice(0, 8)}`}
                                    >
                                      {rollingBackId === dep.id ? (
                                        <Spinner />
                                      ) : (
                                        <HistoryIcon />
                                      )}
                                    </Button>
                                  }
                                />
                                <TooltipContent>
                                  Rollback to this release
                                </TooltipContent>
                              </Tooltip>
                            )}
                          </div>
                        )
                      })}
                    </div>
                  </ScrollArea>
                </div>

                {/* Live log console */}
                <div className="flex min-w-0 flex-col">
                  <div className="flex h-12 shrink-0 items-center justify-between gap-2 border-b px-4">
                    <div className="flex min-w-0 items-center gap-2">
                      <span className="shrink-0 text-sm font-medium whitespace-nowrap">
                        Build &amp; Deploy Logs
                      </span>
                      {selectedDep && (
                        <span className="truncate font-mono text-xs text-muted-foreground">
                          {selectedDep.id.slice(0, 8)}
                        </span>
                      )}
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      {logs.length > 0 && (
                        <CopyUrlButton
                          value={logs.map((l) => l.line).join("\n")}
                          label="Deployment logs"
                        />
                      )}
                    </div>
                  </div>

                  <ScrollArea className="h-96 overflow-hidden p-4 text-xs leading-relaxed lg:h-auto lg:min-h-0 lg:flex-1">
                    {logs.length === 0 ? (
                      <div className="text-muted-foreground">
                        {selectedDep
                          ? "Waiting for log events"
                          : "Select a listed release to view its logs."}
                      </div>
                    ) : (
                      <div className="flex flex-col gap-0.5 font-mono">
                        {logs.map((entry, idx) => {
                          const line = stripLogColors(entry.line)
                          return (
                            <div
                              key={`${entry.sequence}-${entry.timestamp}`}
                              className="grid grid-cols-[2rem_1fr] gap-2"
                            >
                              <span className="text-right text-muted-foreground tabular-nums select-none">
                                {idx + 1}
                              </span>
                              <span
                                className={cn(
                                  "wrap-break-word whitespace-pre-wrap",
                                  logTextColor(line, entry.stream === "system")
                                )}
                              >
                                {line}
                              </span>
                            </div>
                          )
                        })}
                      </div>
                    )}
                  </ScrollArea>
                </div>
              </CardContent>
            </Card>
          )}
        </TabsContent>

        {/* RUNTIME LOGS TAB */}
        <TabsContent value="logs" className="flex flex-col gap-4">
          {isCompose && effectiveActiveDeploymentId ? (
            serviceError ||
            (composeServices.length ? (
              <ComposeRuntimeLogs
                fetchUrl={`/api/upberth/applications/${app.id}/container/logs`}
                services={composeServices}
              />
            ) : currentServices ? (
              <Empty className="min-h-80 border md:max-h-[600px]">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <ScrollTextIcon />
                  </EmptyMedia>
                  <EmptyTitle role="status">
                    No Compose services found
                  </EmptyTitle>
                </EmptyHeader>
              </Empty>
            ) : (
              <Card>
                <CardContent>
                  <LogLinesSkeleton rows={8} />
                </CardContent>
              </Card>
            ))
          ) : (
            <ContainerLogsConsole
              fillHeight
              fetchUrl={`/api/upberth/applications/${app.id}/container/logs`}
              containerLabel={activeRelease?.container_name ?? app.slug}
              disabled={
                isCompose ||
                (!effectiveActiveDeploymentId && !activeRelease?.container_name)
              }
              disabledMessage="Deploy this application first to inspect runtime container logs."
            />
          )}
        </TabsContent>

        {/* ENVIRONMENT TAB (promoted to top-level!) */}
        <TabsContent value="env" className="flex flex-col gap-4">
          <AppEnvPanel
            key={app.id}
            appId={app.id}
            appDataLoaded={appDataLoaded}
            canDetectEnv={canDetectEnv}
            envVars={envVars}
            envSuggestions={envSuggestions}
            onRetrySuggestions={() => {
              setEnvSuggestions(null)
              setEnvRetry((value) => value + 1)
            }}
            revealSecrets={revealSecrets}
            onToggleRevealSecrets={() => setRevealSecrets((value) => !value)}
            savingEnv={savingEnv}
            savingEnvKey={savingEnvKey}
            onPersistEnv={persistEnv}
            onBulkSaved={async (saved) => {
              const savedKeySet = new Set(saved.map((variable) => variable.key))
              setEnvVars((vars) =>
                [
                  ...vars.filter((variable) => !savedKeySet.has(variable.key)),
                  ...saved,
                ].sort((a, b) => a.key.localeCompare(b.key))
              )
              await loadAppData()
            }}
            onOpenEnvEditor={(variable) => openEnvEditor(variable)}
            onRequestDeleteEnv={(key) => setEnvToDelete(key)}
          />
        </TabsContent>

        {/* DOMAINS TAB (promoted to top-level!) */}
        <TabsContent value="domains" className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <h3 className="text-sm font-medium">Domains &amp; Routes</h3>
              {appDataLoaded && routes.length > 0 && (
                <Badge variant="secondary" className="font-mono">
                  {routes.length}
                </Badge>
              )}
            </div>
            <Button
              type="button"
              size="sm"
              onClick={() => {
                setAddRouteMode("domain")
                setAddRouteOpen(true)
              }}
            >
              <PlusIcon data-icon="inline-start" />
              Add Route
            </Button>
          </div>
          {isCompose && serviceError}

          {!appDataLoaded ? (
            <TableCardSkeleton
              headers={
                isCompose
                  ? [
                      "Mode",
                      "URL / Target",
                      "Service",
                      "TLS / Port",
                      "Status",
                      "",
                    ]
                  : ["Mode", "URL / Target", "TLS / Port", "Status", ""]
              }
              columns={
                isCompose
                  ? ["badge", "mono", "text", "badge", "status", "action"]
                  : ["badge", "mono", "badge", "status", "action"]
              }
              rows={2}
              label="Loading routes…"
            />
          ) : routes.length === 0 ? (
            <Empty className="min-h-80 border md:max-h-[600px]">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <GlobeIcon />
                </EmptyMedia>
                <EmptyTitle>No routes yet</EmptyTitle>
                <EmptyDescription>
                  Expose this app via a public domain, LAN address, or
                  Tailscale.
                </EmptyDescription>
              </EmptyHeader>
              <EmptyContent className="flex-row flex-wrap justify-center gap-2">
                <Button
                  type="button"
                  onClick={() => {
                    setAddRouteMode("domain")
                    setAddRouteOpen(true)
                  }}
                >
                  <GlobeIcon data-icon="inline-start" />
                  Domain
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => {
                    setAddRouteMode("tailscale")
                    setAddRouteOpen(true)
                  }}
                >
                  <ShieldIcon data-icon="inline-start" />
                  Tailscale
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => {
                    setAddRouteMode("local_port")
                    setAddRouteOpen(true)
                  }}
                >
                  <NetworkIcon data-icon="inline-start" />
                  LAN Port
                </Button>
              </EmptyContent>
            </Empty>
          ) : (
            <Card className="@container">
              <CardContent>
                <Table className="block @2xl:table">
                  <TableHeader className="sr-only @2xl:not-sr-only @2xl:table-header-group">
                    <TableRow>
                      <TableHead className="w-24 whitespace-nowrap">
                        Mode
                      </TableHead>
                      <TableHead>URL / Target</TableHead>
                      {isCompose && (
                        <TableHead className="whitespace-nowrap">
                          Service
                        </TableHead>
                      )}
                      <TableHead className="whitespace-nowrap">
                        TLS / Port
                      </TableHead>
                      <TableHead className="whitespace-nowrap">
                        Status
                      </TableHead>
                      <TableHead className="w-24 text-right">
                        <span className="sr-only">Actions</span>
                      </TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody className="block divide-y @2xl:table-row-group">
                    {routes.map((r) => {
                      const mode = getRouteMode(r)
                      const badge = getRouteBadge(r)
                      const url = getRouteUrl(r, node)
                      const isTcp = r.tailscale_protocol === "tcp"
                      const tailscaleOffline =
                        mode === "tailscale" &&
                        node?.metrics != null &&
                        !node.metrics.tailscale?.connected
                      const tailscaleHttpsMissing =
                        mode === "tailscale" &&
                        !isTcp &&
                        node?.metrics?.tailscale?.connected &&
                        node.metrics.tailscale.https_enabled === false
                      const hasReconcileError = r.reconcile_status === "error"
                      const copyValueTarget =
                        url.href ??
                        (isTcp && url.display.startsWith("tcp://")
                          ? url.display
                          : null)
                      return (
                        <TableRow
                          key={r.id}
                          className="flex flex-wrap items-center gap-x-3 gap-y-2 py-3 @2xl:table-row @2xl:py-0"
                        >
                          <TableCell className="order-1 p-0 whitespace-nowrap @2xl:p-2">
                            <Badge variant={badge.variant}>{badge.label}</Badge>
                          </TableCell>
                          <TableCell className="order-4 w-full min-w-0 p-0 font-mono text-xs font-medium @2xl:w-auto @2xl:max-w-xs @2xl:p-2">
                            <div className="flex min-w-0 items-center gap-1">
                              {url.href ? (
                                <a
                                  href={url.href}
                                  target="_blank"
                                  rel="noopener noreferrer"
                                  title={url.display}
                                  className="inline-flex min-w-0 items-center gap-1 hover:underline"
                                >
                                  <span className="truncate">
                                    {url.display}
                                  </span>
                                  <ExternalLinkIcon className="size-3.5 shrink-0 text-muted-foreground" />
                                </a>
                              ) : (
                                <span className="truncate" title={url.display}>
                                  {url.display}
                                </span>
                              )}
                              {copyValueTarget && (
                                <CopyUrlButton
                                  value={copyValueTarget}
                                  label="URL"
                                />
                              )}
                              {url.href && (
                                <RouteQrButton
                                  url={url.href}
                                  label={`${app.name} (${badge.label})`}
                                />
                              )}
                            </div>
                          </TableCell>
                          {isCompose && (
                            <TableCell className="order-5 p-0 font-mono text-xs whitespace-nowrap text-muted-foreground @2xl:p-2">
                              {r.compose_service
                                ? `${r.compose_service}:${r.target_port}`
                                : "—"}
                            </TableCell>
                          )}
                          <TableCell className="order-6 p-0 font-mono text-xs whitespace-nowrap text-muted-foreground @2xl:p-2">
                            {mode === "local_port" ? (
                              <Badge variant="outline">
                                :{r.listen_port} → :{r.target_port}
                              </Badge>
                            ) : mode === "tailscale" ? (
                              <Badge variant="outline">
                                {isTcp ? "TCP" : "HTTPS"} :
                                {r.listen_port ?? 443}
                              </Badge>
                            ) : (
                              <Badge variant="outline">
                                {r.auto_https ? "Auto-HTTPS" : "HTTP"}
                              </Badge>
                            )}
                          </TableCell>
                          <TableCell className="order-2 p-0 whitespace-nowrap @2xl:p-2">
                            {mode === "domain" && r.host ? (
                              <DomainDnsStatus key={r.host} host={r.host} />
                            ) : hasReconcileError ? (
                              <Tooltip>
                                <TooltipTrigger
                                  render={
                                    <span className="inline-flex cursor-help items-center gap-1.5">
                                      <StatusIndicator
                                        status="degraded"
                                        label="Apply failed"
                                      />
                                    </span>
                                  }
                                />
                                <TooltipContent className="max-w-xs break-words">
                                  {r.reconcile_error ||
                                    "Failed to apply route on node"}
                                </TooltipContent>
                              </Tooltip>
                            ) : mode === "tailscale" ? (
                              tailscaleOffline ? (
                                <StatusIndicator
                                  status="degraded"
                                  label="Tailscale offline"
                                />
                              ) : tailscaleHttpsMissing ? (
                                <StatusIndicator
                                  status="degraded"
                                  label="HTTPS disabled"
                                />
                              ) : (
                                <StatusIndicator
                                  status="active"
                                  label={
                                    r.tailscale_funnel
                                      ? isTcp
                                        ? "Public TCP"
                                        : "Public Funnel"
                                      : isTcp
                                        ? "Tailnet TCP"
                                        : "Tailnet only"
                                  }
                                />
                              )
                            ) : (
                              <StatusIndicator
                                status="active"
                                label="Same LAN"
                              />
                            )}
                          </TableCell>
                          <TableCell className="order-3 ml-auto p-0 text-right @2xl:ml-0 @2xl:p-2">
                            <div className="inline-flex items-center justify-end gap-0.5">
                              {mode === "tailscale" && (
                                <>
                                  <Tooltip>
                                    <TooltipTrigger
                                      render={
                                        <Button
                                          size="icon-sm"
                                          variant="ghost"
                                          disabled={togglingRouteId === r.id}
                                          onClick={() => toggleRouteFunnel(r)}
                                          aria-label={
                                            r.tailscale_funnel
                                              ? "Switch to Tailnet Private"
                                              : "Switch to Public Funnel"
                                          }
                                        >
                                          {r.tailscale_funnel ? (
                                            <LockKeyholeIcon />
                                          ) : (
                                            <GlobeIcon />
                                          )}
                                        </Button>
                                      }
                                    />
                                    <TooltipContent>
                                      {r.tailscale_funnel
                                        ? "Switch to Tailnet Private"
                                        : "Switch to Public Funnel"}
                                    </TooltipContent>
                                  </Tooltip>
                                  <Button
                                    size="icon-sm"
                                    variant="ghost"
                                    onClick={() => openEditRoute(r)}
                                    aria-label={`Edit ${url.display}`}
                                  >
                                    <PencilIcon />
                                  </Button>
                                </>
                              )}
                              <Button
                                size="icon-sm"
                                variant="ghost"
                                disabled={removingRouteId === r.id}
                                onClick={() =>
                                  setRouteToDelete({
                                    id: r.id,
                                    label: url.display,
                                  })
                                }
                                aria-label={`Remove ${url.display}`}
                              >
                                {removingRouteId === r.id ? (
                                  <Spinner />
                                ) : (
                                  <Trash2Icon />
                                )}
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

          <AppTailscaleSidecarCard
            app={app}
            node={node}
            services={isCompose ? composeServices : undefined}
          />

          <Dialog open={addRouteOpen} onOpenChange={setAddRouteOpen}>
            <DialogContent className="sm:max-w-xl">
              <DialogHeader>
                <DialogTitle>Add Route</DialogTitle>
                <DialogDescription>
                  Choose how users reach this application.
                </DialogDescription>
              </DialogHeader>
              <DomainBindingForm
                key={`${addRouteMode}-${addRouteOpen}`}
                app={app}
                node={node}
                wildcardBase={wildcardBase}
                existingRoutes={routes}
                nodeRoutes={nodeRoutes}
                services={isCompose ? composeServices : undefined}
                servicePlaceholder={
                  currentServices?.services?.length === 0
                    ? "No services available"
                    : servicePlaceholder
                }
                initialMode={addRouteMode}
                onCancel={() => setAddRouteOpen(false)}
                onBound={(route) => {
                  addBoundRoute(route)
                  setAddRouteOpen(false)
                }}
              />
            </DialogContent>
          </Dialog>

          <Dialog
            open={editingRoute !== null}
            onOpenChange={(open) => {
              if (!open) setEditingRoute(null)
            }}
          >
            <DialogContent className="sm:max-w-md">
              <DialogHeader>
                <DialogTitle>Edit Tailscale route</DialogTitle>
                <DialogDescription>
                  Update port, path, protocol, or access scope without deleting
                  the route.
                </DialogDescription>
              </DialogHeader>
              <form onSubmit={saveRouteEdit} className="flex flex-col gap-4">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-sm font-medium">Protocol</span>
                  <Tabs
                    value={editProtocol}
                    onValueChange={(next) => {
                      if (typeof next !== "string") return
                      const picked = next as TailscaleProtocol
                      setEditProtocol(picked)
                      if (picked === "tcp") setEditPath("/")
                    }}
                  >
                    <TabsList
                      aria-label="Protocol"
                      className="p-0.5 group-data-horizontal/tabs:h-8"
                    >
                      <TabsTrigger value="https">HTTPS</TabsTrigger>
                      <TabsTrigger value="tcp">TCP</TabsTrigger>
                    </TabsList>
                  </Tabs>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-sm font-medium">Access scope</span>
                  <Tabs
                    value={editFunnel ? "funnel" : "private"}
                    onValueChange={(next) => {
                      if (typeof next !== "string") return
                      const wantFunnel = next === "funnel"
                      setEditFunnel(wantFunnel)
                      if (
                        wantFunnel &&
                        !(FUNNEL_PORTS as readonly number[]).includes(
                          Number(editPort)
                        )
                      ) {
                        setEditPort("443")
                      }
                    }}
                  >
                    <TabsList
                      aria-label="Access scope"
                      className="p-0.5 group-data-horizontal/tabs:h-8"
                    >
                      <TabsTrigger value="private">Tailnet Private</TabsTrigger>
                      <TabsTrigger value="funnel">Public Funnel</TabsTrigger>
                    </TabsList>
                  </Tabs>
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <Field>
                    <FieldLabel htmlFor="edit-ts-port">Port</FieldLabel>
                    {editFunnel ? (
                      <Tabs
                        value={editPort}
                        onValueChange={(next) => {
                          if (typeof next === "string") setEditPort(next)
                        }}
                      >
                        <TabsList
                          aria-label="Funnel port"
                          className="grid w-full grid-cols-3"
                        >
                          {FUNNEL_PORTS.map((port) => (
                            <TabsTrigger
                              key={port}
                              value={String(port)}
                              className="font-mono"
                            >
                              :{port}
                            </TabsTrigger>
                          ))}
                        </TabsList>
                      </Tabs>
                    ) : (
                      <Input
                        id="edit-ts-port"
                        type="number"
                        min={1}
                        max={65535}
                        step={1}
                        className="font-mono"
                        value={editPort}
                        onChange={(e) => setEditPort(e.target.value)}
                      />
                    )}
                  </Field>
                  {editProtocol === "https" && (
                    <Field>
                      <FieldLabel htmlFor="edit-ts-path">
                        Path prefix
                      </FieldLabel>
                      <Input
                        id="edit-ts-path"
                        placeholder="/"
                        className="font-mono"
                        value={editPath}
                        onChange={(e) => setEditPath(e.target.value)}
                      />
                    </Field>
                  )}
                </div>
                <DialogFooter>
                  <Button
                    type="button"
                    variant="outline"
                    onClick={() => setEditingRoute(null)}
                  >
                    Cancel
                  </Button>
                  <Button type="submit" disabled={savingRouteEdit}>
                    {savingRouteEdit && <Spinner data-icon="inline-start" />}
                    {savingRouteEdit ? "Saving…" : "Save changes"}
                  </Button>
                </DialogFooter>
              </form>
            </DialogContent>
          </Dialog>
        </TabsContent>

        {/* SETTINGS TAB */}
        <TabsContent value="settings" className="flex flex-col gap-4">
          <Tabs
            value={setting}
            onValueChange={(value) => {
              if (typeof value === "string") setActiveTab(value)
            }}
            className="gap-4"
          >
            <TabsList
              aria-label="Application settings"
              className="w-fit flex-wrap justify-start"
            >
              {Object.entries(SETTINGS)
                .filter(
                  ([value]) =>
                    value !== "docker-preview" ||
                    app.build_strategy !== "prebuilt_image"
                )
                .map(([value, label]) => (
                  <TabsTrigger key={value} value={value}>
                    {label}
                  </TabsTrigger>
                ))}
            </TabsList>

            <TabsContent value="general" className="flex flex-col gap-4">
              <Card>
                <CardHeader>
                  <CardTitle>General</CardTitle>
                  <CardDescription>
                    Core metadata for this application.
                  </CardDescription>
                </CardHeader>
                <CardContent>
                  <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-3 text-sm [&_dt]:text-muted-foreground">
                    <dt>Application</dt>
                    <dd className="min-w-0 font-medium break-words">
                      {app.name}
                    </dd>
                    <dt>Environment</dt>
                    <dd>{environmentName ?? "Unknown"}</dd>
                    <dt>Node</dt>
                    <dd>{nodeName ?? "Unassigned"}</dd>
                    <dt>Build strategy</dt>
                    <dd className="font-mono text-xs">{app.build_strategy}</dd>
                    <dt>Container port</dt>
                    <dd className="font-mono text-xs tabular-nums">
                      :{app.container_port}
                    </dd>
                  </dl>
                  {!isCompose && (
                    <HealthcheckPathForm
                      key={`${app.id}:${app.healthcheck_path ?? ""}`}
                      applicationId={app.id}
                      currentPath={app.healthcheck_path}
                      canManage={canDeploy}
                      onSaved={onRefreshApps}
                    />
                  )}
                </CardContent>
              </Card>
              <AppPortsAndNodeCard
                app={app}
                nodes={nodes}
                canManage={canDeploy}
                onAppUpdated={() => onRefreshApps?.()}
              />
            </TabsContent>

            {app.build_strategy !== "prebuilt_image" && (
              <TabsContent
                value="docker-preview"
                className="flex min-w-0 flex-col"
              >
                <DockerPreview
                  key={app.id}
                  appId={app.id}
                  language={
                    app.build_strategy === "compose" ? "yaml" : "dockerfile"
                  }
                />
              </TabsContent>
            )}

            <TabsContent value="metrics" className="flex flex-1 flex-col gap-4">
              {!effectiveActiveDeploymentId ? (
                <Empty className="min-h-80 border md:max-h-[600px]">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <ActivityIcon />
                    </EmptyMedia>
                    <EmptyTitle>No telemetry samples yet</EmptyTitle>
                    <EmptyDescription>
                      Deploy this application to collect container metrics.
                    </EmptyDescription>
                  </EmptyHeader>
                </Empty>
              ) : isCompose ? (
                serviceError ||
                (composeServices.length ? (
                  <ComposeMetrics
                    key={effectiveActiveDeploymentId}
                    url={metricsUrl}
                    services={composeServices}
                    active={activeTab === "metrics"}
                  />
                ) : currentServices ? (
                  <Empty className="min-h-80 border md:max-h-[600px]">
                    <EmptyHeader>
                      <EmptyMedia variant="icon">
                        <ActivityIcon />
                      </EmptyMedia>
                      <EmptyTitle role="status">
                        No Compose services found
                      </EmptyTitle>
                    </EmptyHeader>
                  </Empty>
                ) : (
                  <MetricsGridSkeleton count={4} label="Loading services…" />
                ))
              ) : (
                <ApplicationMetrics
                  key={effectiveActiveDeploymentId}
                  url={metricsUrl}
                  active={activeTab === "metrics"}
                />
              )}
            </TabsContent>

            {/* PR PREVIEWS & WEBHOOK TAB */}
            <TabsContent value="previews" className="flex flex-col gap-4">
              <Card>
                <CardHeader>
                  <CardTitle className="flex flex-wrap items-center gap-2.5 text-base">
                    <span>GitHub Webhook</span>
                    <StatusIndicator
                      status={
                        automaticWebhook || webhookConfigured
                          ? "active"
                          : "idle"
                      }
                      label={
                        automaticWebhook
                          ? "Managed by GitHub App"
                          : webhookConfigured
                            ? "Manual credentials created"
                            : automaticWebhook === null
                              ? "Connection status unavailable"
                              : "Not configured"
                      }
                    />
                  </CardTitle>
                  {automaticWebhook && (
                    <CardDescription>
                      Pushes and merges into {app.git_branch ?? "main"} trigger
                      a deployment.
                    </CardDescription>
                  )}
                  {automaticWebhook === false && (
                    <CardAction>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={rotatingWebhook}
                        onClick={() =>
                          webhookConfigured
                            ? setConfirmRotateWebhookOpen(true)
                            : void rotateWebhook()
                        }
                      >
                        {rotatingWebhook ? (
                          <Spinner data-icon="inline-start" />
                        ) : (
                          <WebhookIcon data-icon="inline-start" />
                        )}
                        {rotatingWebhook
                          ? "Generating…"
                          : webhookConfigured
                            ? "Rotate Secret"
                            : "Enable Webhook"}
                      </Button>
                    </CardAction>
                  )}
                </CardHeader>
              </Card>

              <form onSubmit={savePreviewSettings}>
                <Card>
                  <CardHeader>
                    <CardTitle
                      id="pr-preview-heading"
                      className="flex items-center gap-2 text-base"
                    >
                      <GitPullRequestIcon className="size-4 text-muted-foreground" />
                      Automatic PR previews
                    </CardTitle>
                    <CardDescription>
                      Deploy a preview when a pull request opens or updates.
                    </CardDescription>
                    <CardAction>
                      <Switch
                        aria-labelledby="pr-preview-heading"
                        checked={prEnabled}
                        onCheckedChange={setPrEnabled}
                      />
                    </CardAction>
                  </CardHeader>
                  <CardContent className="grid items-start gap-4 xl:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="preview-base">
                        Base domain
                      </FieldLabel>
                      <Input
                        id="preview-base"
                        aria-describedby="preview-domain-example"
                        placeholder="preview.example.com"
                        className="font-mono"
                        value={previewDomain}
                        onChange={(e) => setPreviewDomain(e.target.value)}
                      />
                    </Field>
                    <Field id="preview-domain-example" className="min-w-0">
                      <FieldLabel>Example for PR #42</FieldLabel>
                      <code className="flex min-h-9 items-center overflow-x-auto rounded-md bg-muted px-3 py-2 font-mono text-xs whitespace-nowrap">
                        {previewExample}
                      </code>
                    </Field>
                  </CardContent>
                  <CardFooter className="justify-end">
                    <Button
                      type="submit"
                      disabled={!previewDirty || savingPreview}
                    >
                      {savingPreview && <Spinner data-icon="inline-start" />}
                      {savingPreview ? "Saving…" : "Save Preview Settings"}
                    </Button>
                  </CardFooter>
                </Card>
              </form>

              {!appDataLoaded ? (
                <TableCardSkeleton
                  headers={["PR", "Branch", "Preview Domain", "Status"]}
                  columns={["short", "mono", "mono", "status"]}
                  rows={2}
                  label="Loading PR previews…"
                />
              ) : previews.length === 0 ? (
                <Empty className="min-h-64 border">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <GitPullRequestIcon />
                    </EmptyMedia>
                    <EmptyTitle>No PR previews yet</EmptyTitle>
                    <EmptyDescription>
                      {automaticWebhook
                        ? "Enable PR previews above to deploy pull requests automatically."
                        : "Enable the webhook and PR previews above to deploy pull requests automatically."}
                    </EmptyDescription>
                  </EmptyHeader>
                </Empty>
              ) : (
                <Card>
                  <CardContent>
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>PR</TableHead>
                          <TableHead>Branch</TableHead>
                          <TableHead>Preview Domain</TableHead>
                          <TableHead>Status</TableHead>
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {previews.map((p) => (
                          <TableRow key={p.id}>
                            <TableCell className="font-mono text-xs">
                              #{p.pr_number}
                            </TableCell>
                            <TableCell className="font-mono text-xs">
                              {p.branch}
                            </TableCell>
                            <TableCell className="font-mono text-xs">
                              <div className="flex items-center gap-1.5">
                                <span className="truncate">{p.domain}</span>
                                {p.domain && (
                                  <CopyUrlButton
                                    value={`https://${p.domain}`}
                                    label="preview URL"
                                  />
                                )}
                              </div>
                            </TableCell>
                            <TableCell>
                              <StatusIndicator status={p.status} />
                            </TableCell>
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  </CardContent>
                </Card>
              )}
            </TabsContent>

            {/* RUNTIME TAB */}
            <TabsContent value="runtime" className="flex flex-col gap-4">
              <AppRuntimePanel
                key={`${app.id}-${app.environment_id}-${app.registry_id ?? ""}-${app.memory_limit_mb ?? ""}-${app.cpu_limit ?? ""}-${app.pids_limit ?? ""}-${app.base_dir ?? ""}-${(app.watch_paths ?? []).join(",")}`}
                app={app}
                onRefreshApps={onRefreshApps}
              />
            </TabsContent>

            {/* OPS TAB */}
            <TabsContent value="ops" className="flex flex-col gap-4">
              <AppOpsPanel
                key={`${app.id}-${app.node_id ?? ""}-${app.gpu_passthrough ? 1 : 0}-${app.gpu_device_path ?? ""}`}
                app={app}
                nodes={nodes}
                onRefreshApps={onRefreshApps}
              />
            </TabsContent>
          </Tabs>
        </TabsContent>
      </Tabs>
      {/* TERMINAL TAB */}
      <Dialog
        open={activeTab === "terminal"}
        onOpenChange={(open) => {
          if (!open) {
            termWsRef.current?.close()
            setActiveTab("deployments")
          }
        }}
      >
        <DialogContent className="max-h-[90dvh] overflow-auto sm:max-w-4xl">
          <DialogTitle>Terminal</DialogTitle>
          {activeTab === "terminal" && (
            <div className="flex flex-col">
              <div className="flex flex-col border bg-card md:min-h-0 md:flex-1">
                <div className="flex flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2.5">
                  <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
                    {isCompose && (
                      <Select
                        value={
                          (termConnecting || termConnected
                            ? terminalChoice
                            : terminalService) || null
                        }
                        onValueChange={(value) => {
                          setTerminalChoice(value ?? "")
                          setTermOutput([])
                          setTermInput("")
                        }}
                      >
                        <SelectTrigger
                          aria-label="Terminal service"
                          className="w-44 max-w-full"
                          disabled={
                            termConnecting ||
                            termConnected ||
                            !runningServices.length
                          }
                        >
                          <SelectValue
                            placeholder={
                              !currentServices ? (
                                <SelectLoadingLabel label="Loading services…" />
                              ) : runningServices.length ||
                                currentServices.error ? (
                                servicePlaceholder
                              ) : (
                                "Select service"
                              )
                            }
                          />
                        </SelectTrigger>
                        <SelectContent>
                          <SelectGroup>
                            {runningServices.map((service) => (
                              <SelectItem
                                key={service.name}
                                value={service.name}
                              >
                                {service.name}
                              </SelectItem>
                            ))}
                          </SelectGroup>
                        </SelectContent>
                      </Select>
                    )}
                    <StatusIndicator
                      status={
                        termConnected
                          ? "connected"
                          : termConnecting
                            ? "pending"
                            : "offline"
                      }
                      label={
                        termConnected
                          ? "Connected"
                          : termConnecting
                            ? "Connecting…"
                            : "Disconnected"
                      }
                    />
                    <span className="font-mono text-xs text-muted-foreground">
                      /bin/sh
                    </span>
                  </div>
                  <div className="flex items-center gap-2">
                    {termOutput.length > 0 && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() => setTermOutput([])}
                      >
                        Clear
                      </Button>
                    )}
                    {termConnected ? (
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => termWsRef.current?.close()}
                      >
                        Disconnect
                      </Button>
                    ) : (
                      <Button
                        size="sm"
                        onClick={connectTerminal}
                        disabled={
                          termConnecting || (isCompose && !terminalService)
                        }
                      >
                        {termConnecting ? (
                          <Spinner data-icon="inline-start" />
                        ) : (
                          <TerminalIcon data-icon="inline-start" />
                        )}
                        {termConnecting ? "Connecting…" : "Connect Shell"}
                      </Button>
                    )}
                  </div>
                </div>

                {isCompose && serviceError && (
                  <div className="px-3.5 pt-3.5">{serviceError}</div>
                )}

                {termOutput.length > 0 ? (
                  <ScrollArea className="h-80 overflow-hidden bg-background/40 p-3.5 font-mono text-xs leading-relaxed md:h-auto md:min-h-0 md:flex-1">
                    <pre className="break-all whitespace-pre-wrap">
                      {termOutput.join("\n")}
                    </pre>
                  </ScrollArea>
                ) : isCompose && !currentServices ? (
                  <div className="min-h-56 flex-1 bg-background/40 p-3.5">
                    <LogLinesSkeleton rows={8} />
                  </div>
                ) : (
                  <Empty className="min-h-56 flex-1 bg-background/40">
                    <EmptyHeader>
                      <EmptyMedia variant="icon">
                        <TerminalIcon />
                      </EmptyMedia>
                      {isCompose && currentServices?.error ? (
                        <EmptyTitle>Shell unavailable</EmptyTitle>
                      ) : isCompose && !runningServices.length ? (
                        <>
                          <EmptyTitle>No running services</EmptyTitle>
                          <EmptyDescription>
                            Deploy this application to open a shell.
                          </EmptyDescription>
                        </>
                      ) : (
                        <>
                          <EmptyTitle>
                            {isCompose && !terminalService
                              ? "Select a service to connect"
                              : "Shell disconnected"}
                          </EmptyTitle>
                          {(!isCompose || terminalService) && (
                            <EmptyDescription>
                              Click Connect Shell to open /bin/sh
                              {isCompose && terminalService
                                ? ` inside ${terminalService}.`
                                : " inside the container."}
                            </EmptyDescription>
                          )}
                        </>
                      )}
                    </EmptyHeader>
                  </Empty>
                )}

                {(termConnected || termOutput.length > 0) && (
                  <form
                    onSubmit={sendTerminalCommand}
                    className="flex items-center gap-2 border-t p-2.5"
                  >
                    <span className="pl-1 font-mono text-xs text-muted-foreground">
                      $
                    </span>
                    <Input
                      placeholder="ls -la, env, uname -a..."
                      className="font-mono"
                      disabled={!termConnected}
                      value={termInput}
                      onChange={(e) => setTermInput(e.target.value)}
                    />
                    <Button
                      type="submit"
                      size="sm"
                      variant="outline"
                      disabled={!termConnected}
                    >
                      Send
                    </Button>
                  </form>
                )}
              </div>
            </div>
          )}
        </DialogContent>
      </Dialog>

      <AlertDialog open={restartReview} onOpenChange={setRestartReview}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Restart {app.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              {environmentName ?? "The current environment"} may be briefly
              unavailable while the running container restarts.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => void runContainerAction("restart")}
            >
              Restart application
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      <AlertDialog
        open={deployReview !== null}
        onOpenChange={(open) => {
          if (!open) setDeployReview(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Deploy {app.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              {environmentName ?? "Current environment"} on{" "}
              {nodeName ?? "the configured node"}.
              {deployReview?.noCache &&
                " This build will run without the cache."}
            </AlertDialogDescription>
          </AlertDialogHeader>
          {diff ? (
            <div className="flex max-h-48 flex-col gap-2 overflow-auto border p-3 text-sm">
              <p>
                {diff.has_changes
                  ? "Saved configuration changes"
                  : "No changes detected in the saved configuration"}
              </p>
              {diff.changed_fields.length > 0 && (
                <ul className="list-inside list-disc">
                  {diff.changed_fields.map((field) => (
                    <li key={field.field}>
                      {field.field.replaceAll("_", " ")}
                    </li>
                  ))}
                </ul>
              )}
              {(diff.added_env_keys.length > 0 ||
                diff.removed_env_keys.length > 0) && (
                <p>
                  Environment keys added {diff.added_env_keys.length}, removed{" "}
                  {diff.removed_env_keys.length}.
                </p>
              )}
            </div>
          ) : (
            <p className="text-sm text-muted-foreground">
              Saved configuration comparison is unavailable.
            </p>
          )}
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => {
                const options = deployReview
                setDeployReview(null)
                if (options) void triggerDeploy(options)
              }}
            >
              Queue deployment
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      {/* One-time Webhook Credentials Modal */}
      <Dialog
        open={Boolean(webhookInfo)}
        onOpenChange={(open) => {
          if (!open) setWebhookInfo(null)
        }}
      >
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Webhook Credentials</DialogTitle>
            <DialogDescription>
              This signing secret is shown once. Copy both values into your
              GitHub repository webhook settings.
            </DialogDescription>
          </DialogHeader>
          {webhookInfo && (
            <div className="flex flex-col gap-3">
              <div className="flex flex-col gap-1">
                <span className="text-xs font-medium">Payload URL</span>
                <div className="flex items-center gap-2">
                  <pre className="min-w-0 flex-1 overflow-x-auto bg-muted p-2.5 font-mono text-xs break-all whitespace-pre-wrap">
                    {webhookInfo.webhook_url}
                  </pre>
                  <Tooltip>
                    <TooltipTrigger
                      render={
                        <Button
                          aria-label="Copy webhook URL"
                          size="icon-sm"
                          variant="outline"
                          onClick={() =>
                            copyValue(webhookInfo.webhook_url, "Webhook URL")
                          }
                        >
                          <CopyIcon aria-hidden="true" />
                        </Button>
                      }
                    />
                    <TooltipContent>Copy webhook URL</TooltipContent>
                  </Tooltip>
                </div>
              </div>
              <div className="flex flex-col gap-1">
                <span className="text-xs font-medium">Signing Secret</span>
                <div className="flex items-center gap-2">
                  <pre className="min-w-0 flex-1 overflow-x-auto bg-muted p-2.5 font-mono text-xs break-all whitespace-pre-wrap">
                    {webhookInfo.secret}
                  </pre>
                  <Tooltip>
                    <TooltipTrigger
                      render={
                        <Button
                          aria-label="Copy signing secret"
                          size="icon-sm"
                          variant="outline"
                          onClick={() =>
                            copyValue(webhookInfo.secret, "Webhook secret")
                          }
                        >
                          <CopyIcon aria-hidden="true" />
                        </Button>
                      }
                    />
                    <TooltipContent>Copy signing secret</TooltipContent>
                  </Tooltip>
                </div>
              </div>
            </div>
          )}
          <DialogFooter>
            <Button onClick={() => setWebhookInfo(null)}>Done</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog
        open={envEditor !== null}
        onOpenChange={(open) => {
          if (!open && !savingEnv) {
            setEnvEditor(null)
            setEnvValue("")
          }
        }}
      >
        <DialogContent
          initialFocus={envEditor === "edit" ? envEditorValueRef : undefined}
        >
          <DialogHeader>
            <DialogTitle>
              {envEditor === "edit" ? "Edit variable" : "Add variable"}
            </DialogTitle>
          </DialogHeader>
          <form onSubmit={saveEnv} className="flex flex-col gap-4">
            <FieldGroup className="gap-3">
              <Field data-invalid={duplicateEnvKey || undefined}>
                <FieldLabel htmlFor="env-key">Key</FieldLabel>
                <Input
                  id="env-key"
                  required
                  readOnly={envEditor === "edit"}
                  pattern="[A-Za-z0-9_]+"
                  placeholder="DATABASE_URL"
                  autoComplete="off"
                  className="font-mono"
                  aria-invalid={duplicateEnvKey || undefined}
                  aria-describedby={
                    duplicateEnvKey ? "env-key-error" : undefined
                  }
                  value={envKey}
                  onChange={(event) => setEnvKey(event.target.value)}
                />
                {duplicateEnvKey && (
                  <FieldError id="env-key-error">
                    This key already exists. Edit its row to update it.
                  </FieldError>
                )}
              </Field>
              <Field>
                <FieldLabel htmlFor="env-val">Value</FieldLabel>
                <Input
                  ref={envEditorValueRef}
                  id="env-val"
                  required
                  type={envSecret ? "password" : "text"}
                  autoComplete={envSecret ? "new-password" : "off"}
                  placeholder={
                    envEditor === "edit" && envSecret
                      ? "Enter a new value"
                      : undefined
                  }
                  className="font-mono"
                  value={envValue}
                  onChange={(event) => setEnvValue(event.target.value)}
                />
              </Field>
              <Field orientation="horizontal">
                <Switch
                  id="env-secret"
                  checked={envSecret}
                  onCheckedChange={setEnvSecret}
                />
                <FieldLabel htmlFor="env-secret">Secret</FieldLabel>
              </Field>
              <Field orientation="horizontal">
                <Switch
                  id="env-build"
                  checked={envBuildTime}
                  onCheckedChange={setEnvBuildTime}
                />
                <FieldLabel htmlFor="env-build">Build-time arg</FieldLabel>
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                disabled={savingEnv}
                onClick={() => {
                  setEnvEditor(null)
                  setEnvValue("")
                }}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={savingEnv || duplicateEnvKey}>
                {savingEnv && <Spinner data-icon="inline-start" />}
                {savingEnv ? "Saving…" : "Save variable"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <AlertDialog
        open={envToDelete !== null}
        onOpenChange={(open) => {
          if (!open && !savingEnv) setEnvToDelete(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete environment variable?</AlertDialogTitle>
            <AlertDialogDescription className="wrap-anywhere">
              <code>{envToDelete}</code> will be removed from future
              deployments.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={savingEnv}>Cancel</AlertDialogCancel>
            <Button
              variant="destructive"
              disabled={savingEnv}
              onClick={() => {
                if (envToDelete) void removeEnv(envToDelete)
              }}
            >
              {savingEnv && <Spinner data-icon="inline-start" />}
              {savingEnv ? "Deleting…" : "Delete variable"}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={rollbackTargetDep !== null}
        onOpenChange={(open) => {
          if (!open && !rollingBackId) setRollbackTargetDep(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Rollback to release?</AlertDialogTitle>
            <AlertDialogDescription>
              This will redeploy{" "}
              <code className="font-mono">
                {rollbackTargetDep?.commit_sha
                  ? rollbackTargetDep.commit_sha.slice(0, 7)
                  : rollbackTargetDep?.id.slice(0, 8)}
              </code>{" "}
              as the active release for {app.name}
              {environmentName ? ` in ${environmentName}` : ""}.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={Boolean(rollingBackId)}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              disabled={Boolean(rollingBackId)}
              onClick={() => {
                if (rollbackTargetDep)
                  void triggerRollback(rollbackTargetDep.id)
              }}
            >
              {rollingBackId && <Spinner data-icon="inline-start" />}
              {rollingBackId ? "Rolling back…" : "Rollback Release"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={routeToDelete !== null}
        onOpenChange={(open) => {
          if (!open && !removingRouteId) setRouteToDelete(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove route?</AlertDialogTitle>
            <AlertDialogDescription className="wrap-anywhere">
              Traffic to{" "}
              <code className="font-mono">{routeToDelete?.label}</code> will
              stop being routed to {app.name}.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={Boolean(removingRouteId)}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={Boolean(removingRouteId)}
              onClick={() => {
                if (routeToDelete) void removeRoute(routeToDelete.id)
              }}
            >
              {removingRouteId && <Spinner data-icon="inline-start" />}
              {removingRouteId ? "Removing…" : "Remove Route"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={confirmRotateWebhookOpen}
        onOpenChange={(open) => {
          if (!open && !rotatingWebhook) setConfirmRotateWebhookOpen(false)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Rotate webhook secret?</AlertDialogTitle>
            <AlertDialogDescription>
              The current GitHub webhook signing secret will stop working
              immediately until you update your repository settings with the new
              secret.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={rotatingWebhook}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={rotatingWebhook}
              onClick={() => void rotateWebhook()}
            >
              {rotatingWebhook && <Spinner data-icon="inline-start" />}
              {rotatingWebhook ? "Rotating…" : "Rotate Secret"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      {/* Safe Delete Confirmation */}
      <AlertDialog open={deleteOpen} onOpenChange={setDeleteOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Delete application &ldquo;{app.name}&rdquo;?
            </AlertDialogTitle>
            <AlertDialogDescription>
              This permanently removes the application, environment variables,
              domains, and deployment history. This action cannot be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <Field>
            <FieldLabel htmlFor="delete-application-name">
              Type {app.name} to confirm
            </FieldLabel>
            <Input
              id="delete-application-name"
              value={deleteName}
              onChange={(event) => setDeleteName(event.target.value)}
              autoComplete="off"
            />
          </Field>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={deleting}>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deleting || deleteName !== app.name}
              onClick={() => void handleDeleteApp()}
            >
              {deleting && <Spinner data-icon="inline-start" />}
              {deleting ? "Deleting…" : "Delete Application"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
