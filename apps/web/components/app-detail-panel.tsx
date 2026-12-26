"use client"

import * as React from "react"
import { useSearchParams } from "next/navigation"
import { Accordion } from "@base-ui/react/accordion"
import hljs from "highlight.js/lib/core"
import bash from "highlight.js/lib/languages/bash"
import dockerfile from "highlight.js/lib/languages/dockerfile"
import yaml from "highlight.js/lib/languages/yaml"
import {
  ActivityIcon,
  AlertTriangleIcon,
  CheckIcon,
  ChevronDownIcon,
  ContainerIcon,
  CopyIcon,
  ExternalLinkIcon,
  FileCodeIcon,
  GitBranchIcon,
  GitPullRequestIcon,
  GlobeIcon,
  HistoryIcon,
  InfoIcon,
  LockKeyholeIcon,
  MoreHorizontalIcon,
  NetworkIcon,
  PencilIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  RocketIcon,
  RotateCcwIcon,
  ScrollTextIcon,
  ServerIcon,
  ShieldIcon,
  SquareIcon,
  TerminalIcon,
  Trash2Icon,
  WebhookIcon,
  WifiIcon,
} from "lucide-react"

import { ApplicationMetrics } from "@/components/application-metrics"
import {
  AppEnvPanel,
  type EnvSuggestionsState,
} from "@/components/app-env-panel"
import { AppOpsPanel } from "@/components/app-ops-panel"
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
import { logTextColor, stripLogColors } from "@/lib/log-colors"
import { StatusIndicator } from "@/components/status-indicator"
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
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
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
import { Skeleton } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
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
import { toast } from "@/components/ui/toast"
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

function formatShortTime(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return "—"
  return date.toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  })
}

const DNS_STATUS = {
  checking: { status: "healthchecking", label: "Checking" },
  resolved: { status: "active", label: "Resolves" },
  missing: { status: "degraded", label: "No A/AAAA record" },
  unavailable: { status: "error", label: "Check unavailable" },
}

function DomainDnsStatus({ host }: { host: string }) {
  const [status, setStatus] =
    React.useState<keyof typeof DNS_STATUS>("checking")
  const [attempt, setAttempt] = React.useState(0)

  React.useEffect(() => {
    const controller = new AbortController()
    const query = new URLSearchParams({ host })
    void fetch(`/api/upberth/domains/status?${query}`, {
      cache: "no-store",
      signal: controller.signal,
    })
      .then(async (response) => {
        if (!response.ok) throw new Error("DNS check failed")
        const { status } = (await response.json()) as { status: unknown }
        if (!controller.signal.aborted) {
          setStatus(
            status === "resolved" || status === "missing"
              ? status
              : "unavailable"
          )
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) setStatus("unavailable")
      })
    return () => controller.abort()
  }, [host, attempt])

  return (
    <div className="flex items-center gap-2">
      <span aria-live="polite">
        <StatusIndicator {...DNS_STATUS[status]} />
      </span>
      <Button
        type="button"
        size="icon-xs"
        variant="ghost"
        disabled={status === "checking"}
        aria-label={`Recheck DNS for ${host}`}
        onClick={() => {
          setStatus("checking")
          setAttempt((value) => value + 1)
        }}
      >
        <RefreshCwIcon />
      </Button>
    </div>
  )
}

hljs.registerLanguage("bash", bash)
hljs.registerLanguage("dockerfile", dockerfile)
hljs.registerLanguage("yaml", yaml)

async function copyValue(value: string, label: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(value)
    toast.add({ type: "success", title: `${label} copied` })
    return true
  } catch {
    toast.add({ type: "error", title: "Could not copy to clipboard" })
    return false
  }
}

function CopyUrlButton({
  value,
  label = "URL",
}: {
  value: string
  label?: string
}) {
  const [copied, setCopied] = React.useState(false)
  const timerRef = React.useRef<number | null>(null)

  React.useEffect(() => {
    return () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current)
    }
  }, [])

  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            type="button"
            size="icon-xs"
            variant="ghost"
            aria-label={`Copy ${label}`}
            onClick={async (event) => {
              event.stopPropagation()
              const ok = await copyValue(value, label)
              if (!ok) return
              setCopied(true)
              if (timerRef.current !== null) {
                window.clearTimeout(timerRef.current)
              }
              timerRef.current = window.setTimeout(() => setCopied(false), 1500)
            }}
          >
            {copied ? (
              <CheckIcon className="text-status-success" />
            ) : (
              <CopyIcon />
            )}
          </Button>
        }
      />
      <TooltipContent>{copied ? "Copied" : `Copy ${label}`}</TooltipContent>
    </Tooltip>
  )
}

function DockerPreview({
  appId,
  language,
}: {
  appId: string
  language: "dockerfile" | "yaml"
}) {
  const [result, setResult] = React.useState<
    | { path: string; git_ref: string; content: string }
    | { error: string }
    | null
  >(null)
  const [attempt, retry] = React.useReducer((count: number) => count + 1, 0)
  const file = result && "content" in result ? result : null
  const error = result && "error" in result ? result.error : null
  const content = file?.content
  const highlighted = React.useMemo(
    () =>
      content === undefined ? "" : hljs.highlight(content, { language }).value,
    [content, language]
  )

  React.useEffect(() => {
    const controller = new AbortController()

    async function load() {
      try {
        const response = await fetch(
          `/api/upberth/applications/${appId}/build-file`,
          {
            cache: "no-store",
            signal: controller.signal,
          }
        )
        const data = await response.json()
        if (!response.ok) {
          throw new Error(data.error ?? "Could not load the build file.")
        }
        if (!controller.signal.aborted) setResult(data)
      } catch (error) {
        if (!controller.signal.aborted) {
          setResult({
            error:
              error instanceof Error
                ? error.message
                : "Could not load the build file.",
          })
        }
      }
    }

    void load()
    return () => controller.abort()
  }, [appId, attempt])

  return (
    <div className="flex min-w-0 flex-col border bg-card md:min-h-0 md:flex-1">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2.5">
          <h2 className="inline-flex shrink-0 items-center gap-1.5 font-heading text-xs font-medium whitespace-nowrap">
            <FileCodeIcon
              aria-hidden="true"
              className="size-3.5 text-muted-foreground"
            />
            Docker Preview
          </h2>
          {file && (
            <span className="font-mono text-xs break-all text-muted-foreground">
              {file.path}
            </span>
          )}
        </div>
        <div className="flex min-w-0 items-center gap-3">
          {file && (
            <span className="flex items-center gap-1.5 font-mono text-xs break-all text-muted-foreground">
              <GitBranchIcon aria-hidden="true" className="size-3.5 shrink-0" />
              {file.git_ref}
            </span>
          )}
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="Copy build file"
                  disabled={!file}
                  onClick={() => file && copyValue(file.content, file.path)}
                >
                  <CopyIcon aria-hidden="true" />
                </Button>
              }
            />
            <TooltipContent>Copy build file</TooltipContent>
          </Tooltip>
        </div>
      </div>
      <div className="h-96 overflow-auto bg-background/40 p-3.5 font-mono text-xs leading-relaxed md:h-auto md:min-h-0 md:flex-1">
        {file ? (
          <pre tabIndex={0} aria-label={file.path} className="w-max min-w-full">
            <code
              className="docker-preview-code"
              dangerouslySetInnerHTML={{ __html: highlighted }}
            />
          </pre>
        ) : error ? (
          <div className="flex flex-col items-start gap-2 font-sans">
            <p role="status" className="text-muted-foreground">
              {error}
            </p>
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                setResult(null)
                retry()
              }}
            >
              Try again
            </Button>
          </div>
        ) : (
          <LogLinesSkeleton rows={12} />
        )}
      </div>
    </div>
  )
}

type ComposeService = {
  name: string
  container_id: string | null
  ports: number[]
}

function ComposeRuntimeLogs({
  fetchUrl,
  services,
}: {
  fetchUrl: string
  services: ComposeService[]
}) {
  const initialService = services.find((service) => service.container_id)

  return (
    <Accordion.Root
      multiple
      defaultValue={initialService ? [initialService.name] : []}
      className="flex flex-col gap-2 md:min-h-0 md:flex-1"
    >
      {services.map((service) => (
        <Accordion.Item
          key={service.name}
          value={service.name}
          disabled={!service.container_id}
          className="flex shrink-0 flex-col border bg-card md:data-open:min-h-44 md:data-open:flex-1"
        >
          <Accordion.Header className="shrink-0">
            <Accordion.Trigger className="group flex w-full items-center gap-2 px-3.5 py-2.5 text-left font-mono text-xs focus-visible:outline-2 focus-visible:-outline-offset-2 enabled:cursor-pointer enabled:hover:bg-muted/40">
              <ChevronDownIcon
                aria-hidden="true"
                className="size-3.5 shrink-0 -rotate-90 text-muted-foreground group-aria-expanded:rotate-0"
              />
              <span className="min-w-0 flex-1 break-all">{service.name}</span>
              <StatusIndicator
                status={service.container_id ? "running" : "offline"}
                label={service.container_id ? "Running" : "Not running"}
                className="font-sans"
              />
            </Accordion.Trigger>
          </Accordion.Header>
          <Accordion.Panel className="flex flex-col overflow-hidden border-t md:min-h-0 md:flex-1">
            {service.container_id && (
              <ContainerLogsConsole
                key={service.container_id}
                embedded
                fillHeight
                fetchUrl={`${fetchUrl}?service=${encodeURIComponent(service.name)}`}
              />
            )}
          </Accordion.Panel>
        </Accordion.Item>
      ))}
    </Accordion.Root>
  )
}

function ComposeMetrics({
  url,
  services,
  active,
}: {
  url: string
  services: ComposeService[]
  active: boolean
}) {
  const firstRunning = services.find((service) => service.container_id)

  return (
    <Accordion.Root
      multiple
      defaultValue={firstRunning ? [firstRunning.name] : []}
      className="flex flex-col gap-2"
    >
      {services.map((service) => (
        <Accordion.Item
          key={service.name}
          value={service.name}
          disabled={!service.container_id}
          className="flex shrink-0 flex-col border bg-card"
        >
          <Accordion.Header className="shrink-0">
            <Accordion.Trigger className="group flex w-full items-center gap-2 px-3.5 py-2.5 text-left font-mono text-xs focus-visible:outline-2 focus-visible:-outline-offset-2 enabled:cursor-pointer enabled:hover:bg-muted/40">
              <ChevronDownIcon
                aria-hidden="true"
                className="size-3.5 shrink-0 -rotate-90 text-muted-foreground group-aria-expanded:rotate-0"
              />
              <span className="min-w-0 flex-1 break-all">{service.name}</span>
              <StatusIndicator
                status={service.container_id ? "running" : "offline"}
                label={service.container_id ? "Running" : "Not running"}
                className="font-sans"
              />
            </Accordion.Trigger>
          </Accordion.Header>
          <Accordion.Panel className="min-w-0 border-t">
            {service.container_id && (
              <div className="flex min-w-0 flex-col gap-3 p-3.5">
                <ApplicationMetrics
                  key={service.container_id}
                  url={`${url}?service=${encodeURIComponent(service.name)}`}
                  active={active}
                />
              </div>
            )}
          </Accordion.Panel>
        </Accordion.Item>
      ))}
    </Accordion.Root>
  )
}

const FUNNEL_PORTS = [443, 8443, 10000] as const
const TAILNET_QUICK_PORTS = [443, 8443] as const
const LAN_PORT_SUGGESTIONS = [
  8081, 8082, 3001, 9000, 8083, 8084, 3002, 9001,
] as const

function getRouteMode(
  route: Pick<RouteRecord, "exposure_mode">
): RouteExposureMode {
  return route.exposure_mode ?? "domain"
}

const FUNNEL_ACL_SNIPPET = `{
  "nodeAttrs": [
    {
      "target": ["autogroup:member"],
      "attr": ["funnel"]
    }
  ]
}`

function normalizeRoutePath(path: string): string {
  const trimmed = path.trim()
  if (!trimmed || trimmed === "/") return "/"
  return trimmed.startsWith("/") ? trimmed : `/${trimmed}`
}

function getRouteBadge(
  route: Pick<
    RouteRecord,
    "exposure_mode" | "tailscale_funnel" | "tailscale_protocol"
  >
): {
  label: string
  variant: "outline" | "secondary" | "default"
} {
  const mode = getRouteMode(route)
  switch (mode) {
    case "local_port":
      return { label: "LAN Port", variant: "secondary" }
    case "local_domain":
      return { label: "Local Host", variant: "secondary" }
    case "tailscale": {
      const isTcp = route.tailscale_protocol === "tcp"
      if (route.tailscale_funnel) {
        return {
          label: isTcp ? "Funnel TCP" : "Tailscale Funnel",
          variant: "default",
        }
      }
      return {
        label: isTcp ? "Tailscale TCP" : "Tailscale",
        variant: "secondary",
      }
    }
    default:
      return { label: "Domain", variant: "outline" }
  }
}

function getRouteUrl(
  route: Pick<
    RouteRecord,
    | "exposure_mode"
    | "host"
    | "path_prefix"
    | "listen_port"
    | "auto_https"
    | "tailscale_protocol"
  >,
  node?: NodeSnapshot | null
): { href: string | null; display: string } {
  const mode = getRouteMode(route)
  const path =
    route.path_prefix && route.path_prefix !== "/" ? route.path_prefix : ""

  if (mode === "local_port") {
    const ip = node?.metrics?.lan_ips?.[0] ?? node?.hostname ?? null
    const port = route.listen_port
    if (ip && port) {
      const url = `http://${ip}:${port}`
      return { href: url, display: url }
    }
    return { href: null, display: port ? `:${port}` : "—" }
  }

  if (mode === "tailscale") {
    const rawDns =
      node?.metrics?.tailscale?.dns_name?.replace(/\.$/, "") ||
      route.host ||
      null
    const dns =
      rawDns && rawDns !== "tailscale" ? rawDns.replace(/:\d+$/, "") : null
    if (route.tailscale_protocol === "tcp") {
      const port = route.listen_port ?? 443
      if (dns) {
        return { href: null, display: `tcp://${dns}:${port}` }
      }
      return { href: null, display: `Tailscale TCP :${port}` }
    }
    const portSuffix =
      route.listen_port && route.listen_port !== 443
        ? `:${route.listen_port}`
        : ""
    if (dns) {
      const url = `https://${dns}${portSuffix}${path}`
      return { href: url, display: url }
    }
    return { href: null, display: `Tailscale${portSuffix}${path}` }
  }

  if (mode === "local_domain") {
    if (!route.host) return { href: null, display: "—" }
    const url = `http://${route.host}${path}`
    return { href: url, display: url }
  }

  if (!route.host) return { href: null, display: "—" }
  const scheme = route.auto_https ? "https" : "http"
  const url = `${scheme}://${route.host}${path}`
  return { href: url, display: url }
}

function DomainBindingForm({
  app,
  node,
  wildcardBase,
  existingRoutes,
  nodeRoutes,
  services,
  servicePlaceholder,
  initialMode = "domain",
  onCancel,
  onBound,
}: {
  app: Pick<ApplicationRecord, "id" | "slug" | "container_port">
  node?: NodeSnapshot | null
  wildcardBase: string | null
  existingRoutes: RouteRecord[]
  nodeRoutes: NodeRouteItem[]
  services?: ComposeService[]
  servicePlaceholder: string
  initialMode?: RouteExposureMode
  onCancel?: () => void
  onBound: (route: RouteRecord) => void
}) {
  const hostId = React.useId()
  const pathId = React.useId()
  const listenPortId = React.useId()
  const targetPortId = React.useId()
  const serviceId = React.useId()
  const portId = React.useId()

  const [exposureMode, setExposureMode] =
    React.useState<RouteExposureMode>(initialMode)
  const [routeHost, setRouteHost] = React.useState("")
  const [useCustomDomain, setUseCustomDomain] = React.useState(false)
  const [routePath, setRoutePath] = React.useState("/")
  const [routeAutoHttps, setRouteAutoHttps] = React.useState(true)
  const [listenPort, setListenPort] = React.useState(
    initialMode === "tailscale" ? "443" : ""
  )
  const [targetPort, setTargetPort] = React.useState(String(app.container_port))
  const [tailscaleFunnel, setTailscaleFunnel] = React.useState(false)
  const [tailscaleProtocol, setTailscaleProtocol] =
    React.useState<TailscaleProtocol>("https")
  const [serviceName, setServiceName] = React.useState("")
  const [domainPort, setDomainPort] = React.useState("")
  const [savingRoute, setSavingRoute] = React.useState(false)

  const lanIp = node?.metrics?.lan_ips?.[0] ?? null
  const tailscale = node?.metrics?.tailscale ?? null
  const tailscaleDns = tailscale?.dns_name?.replace(/\.$/, "") ?? null

  const usedTailscaleRoutes = React.useMemo(() => {
    const source: Array<{
      id: string
      port: number
      path: string
      funnel: boolean
      protocol: TailscaleProtocol
      appName: string
    }> = []
    const seenIds = new Set<string>()
    for (const r of nodeRoutes) {
      if ((r.exposure_mode ?? "domain") === "tailscale") {
        seenIds.add(r.id)
        source.push({
          id: r.id,
          port: r.listen_port ?? 443,
          path: normalizeRoutePath(r.path_prefix),
          funnel: Boolean(r.tailscale_funnel),
          protocol: r.tailscale_protocol ?? "https",
          appName: r.application_name,
        })
      }
    }
    for (const r of existingRoutes) {
      if (getRouteMode(r) === "tailscale" && !seenIds.has(r.id)) {
        source.push({
          id: r.id,
          port: r.listen_port ?? 443,
          path: normalizeRoutePath(r.path_prefix),
          funnel: Boolean(r.tailscale_funnel),
          protocol: r.tailscale_protocol ?? "https",
          appName: app.slug,
        })
      }
    }
    return source.sort(
      (a, b) => a.port - b.port || a.path.localeCompare(b.path)
    )
  }, [nodeRoutes, existingRoutes, app.slug])

  const usedLanPorts = React.useMemo(() => {
    const used = new Set<number>()
    for (const r of existingRoutes) {
      if (getRouteMode(r) === "local_port" && r.listen_port) {
        used.add(r.listen_port)
      }
    }
    return used
  }, [existingRoutes])

  const suggestedLanPorts = React.useMemo(
    () =>
      LAN_PORT_SUGGESTIONS.filter((port) => !usedLanPorts.has(port)).slice(
        0,
        4
      ),
    [usedLanPorts]
  )

  const subdomainMode =
    exposureMode === "domain" && Boolean(wildcardBase) && !useCustomDomain
  const service = services?.find((item) => item.name === serviceName)
  const internalPort = Number(domainPort)
  const parsedListenPort = Number(listenPort)
  const parsedTargetPort = Number(targetPort)
  const effectiveTailscalePort =
    listenPort.trim() === "" ? 443 : parsedListenPort
  const normalizedTsPath =
    tailscaleProtocol === "tcp" ? "/" : normalizeRoutePath(routePath)

  const tailscaleConflict = React.useMemo(() => {
    if (exposureMode !== "tailscale") return null
    if (
      !Number.isInteger(effectiveTailscalePort) ||
      effectiveTailscalePort < 1 ||
      effectiveTailscalePort > 65535
    ) {
      return null
    }
    for (const r of usedTailscaleRoutes) {
      if (r.port !== effectiveTailscalePort) continue
      if (r.funnel !== tailscaleFunnel) {
        return `Port :${r.port} already has a ${
          r.funnel ? "Public Funnel" : "Tailnet Private"
        } route (${r.appName}). Funnel applies to the entire port — pick a different port.`
      }
      if (
        r.protocol === "tcp" ||
        tailscaleProtocol === "tcp" ||
        r.path === normalizedTsPath
      ) {
        return `Port :${r.port} (${
          r.protocol === "tcp" || tailscaleProtocol === "tcp"
            ? "TCP"
            : normalizedTsPath
        }) is already used by ${r.appName}.`
      }
    }
    return null
  }, [
    exposureMode,
    effectiveTailscalePort,
    usedTailscaleRoutes,
    tailscaleFunnel,
    tailscaleProtocol,
    normalizedTsPath,
  ])

  const composeReady =
    !services ||
    (Boolean(service) &&
      Number.isInteger(internalPort) &&
      internalPort >= 1 &&
      internalPort <= 65535)

  const modeReady = (() => {
    if (exposureMode === "domain" || exposureMode === "local_domain") {
      return Boolean(routeHost.trim())
    }
    if (exposureMode === "local_port") {
      const validListen =
        Number.isInteger(parsedListenPort) &&
        parsedListenPort >= 1024 &&
        parsedListenPort <= 65535
      const validTarget =
        Boolean(services) ||
        (Number.isInteger(parsedTargetPort) &&
          parsedTargetPort >= 1 &&
          parsedTargetPort <= 65535)
      return validListen && validTarget
    }
    if (exposureMode === "tailscale") {
      if (!tailscale?.connected || tailscaleConflict) return false
      if (tailscaleFunnel) {
        return (FUNNEL_PORTS as readonly number[]).includes(
          effectiveTailscalePort
        )
      }
      if (listenPort.trim() === "") return true
      return (
        Number.isInteger(parsedListenPort) &&
        parsedListenPort >= 1 &&
        parsedListenPort <= 65535
      )
    }
    return false
  })()

  const canBindDomain = modeReady && composeReady && !savingRoute

  const nipIoSuggestion = lanIp
    ? `${app.slug}.${lanIp.replaceAll(".", "-")}.nip.io`
    : null
  const localSuggestion = `${app.slug}.local`

  function selectExposureMode(next: RouteExposureMode) {
    if (next === exposureMode) return
    setExposureMode(next)
    setRouteHost("")
    setRoutePath("/")
    setListenPort(next === "tailscale" ? "443" : "")
    setTailscaleFunnel(false)
    setTailscaleProtocol("https")
  }

  function selectTailscaleScope(funnel: boolean) {
    setTailscaleFunnel(funnel)
    if (funnel) {
      const current = listenPort.trim() === "" ? 443 : Number(listenPort)
      if (!(FUNNEL_PORTS as readonly number[]).includes(current)) {
        setListenPort("443")
      }
    }
  }

  const submitLabel = (() => {
    if (savingRoute) {
      return exposureMode === "local_port" || exposureMode === "tailscale"
        ? "Exposing…"
        : "Binding…"
    }
    switch (exposureMode) {
      case "domain":
        return "Bind Domain"
      case "local_port":
        return "Expose LAN Port"
      case "local_domain":
        return "Bind Local Host"
      case "tailscale":
        return tailscaleFunnel ? "Expose via Funnel" : "Expose on Tailscale"
    }
  })()

  async function bindDomain(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canBindDomain) return

    const hostname = routeHost.trim().toLowerCase()
    const fullHost =
      exposureMode === "domain"
        ? subdomainMode
          ? `${hostname}.${wildcardBase}`
          : hostname
        : exposureMode === "local_domain"
          ? hostname
          : exposureMode === "tailscale"
            ? (tailscaleDns ?? "")
            : ""

    const payload: Record<string, unknown> = {
      exposure_mode: exposureMode,
      host: fullHost,
      path_prefix:
        exposureMode === "local_port" ? "/" : routePath.trim() || "/",
      auto_https:
        exposureMode === "domain"
          ? routeAutoHttps
          : exposureMode === "tailscale",
    }

    if (exposureMode === "local_port") {
      payload.listen_port = parsedListenPort
      if (!services && Number.isInteger(parsedTargetPort)) {
        payload.target_port = parsedTargetPort
      }
    } else if (exposureMode === "tailscale") {
      if (listenPort.trim() !== "") {
        payload.listen_port = parsedListenPort
      }
      payload.tailscale_funnel = tailscaleFunnel
      payload.tailscale_protocol = tailscaleProtocol
      if (tailscaleProtocol === "tcp") {
        payload.path_prefix = "/"
        payload.auto_https = false
      }
    }

    if (service) {
      payload.compose_service = service.name
      payload.target_port = internalPort
    }

    setSavingRoute(true)
    try {
      const response = await fetch(
        `/api/upberth/applications/${app.id}/routes`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
        }
      )
      const data = await response.json()
      if (!response.ok)
        throw new Error(data.error ?? "Could not save the route.")
      const created = data as RouteRecord
      onBound(created)
      setRouteHost("")
      setRoutePath("/")
      setListenPort(exposureMode === "tailscale" ? "443" : "")
      setTailscaleFunnel(false)
      setTailscaleProtocol("https")
      if (created.reconcile_status === "error") {
        toast.add({
          type: "error",
          title: "Route saved, but failed to apply on node",
          description:
            created.reconcile_error ?? getRouteUrl(created, node).display,
        })
      } else {
        toast.add({
          type: "success",
          title: "Route bound",
          description: getRouteUrl(created, node).display,
        })
      }
    } catch (error) {
      toast.add({
        type: "error",
        title: "Failed to bind route",
        description: error instanceof Error ? error.message : undefined,
      })
    } finally {
      setSavingRoute(false)
    }
  }

  const composeServiceFields = services && (
    <>
      <Field className="min-w-0">
        <FieldLabel htmlFor={serviceId}>Service</FieldLabel>
        <Select
          value={service?.name ?? null}
          onValueChange={(value) => {
            setServiceName(value ?? "")
            const ports = services.find((item) => item.name === value)?.ports
            setDomainPort(ports?.length === 1 ? String(ports[0]) : "")
          }}
        >
          <SelectTrigger
            id={serviceId}
            className="w-full"
            disabled={savingRoute || services.length === 0}
          >
            <SelectValue
              placeholder={
                servicePlaceholder === "Loading services…" ? (
                  <SelectLoadingLabel label="Loading services…" />
                ) : (
                  servicePlaceholder
                )
              }
            />
          </SelectTrigger>
          <SelectContent>
            <SelectGroup>
              {services.map((item) => (
                <SelectItem key={item.name} value={item.name}>
                  {item.name}
                </SelectItem>
              ))}
            </SelectGroup>
          </SelectContent>
        </Select>
      </Field>
      <Field className="min-w-0">
        <FieldLabel htmlFor={portId}>Internal port</FieldLabel>
        <Input
          id={portId}
          type="number"
          min={1}
          max={65535}
          step={1}
          required
          disabled={savingRoute}
          placeholder={String(app.container_port)}
          className="font-mono"
          value={domainPort}
          onChange={(event) => setDomainPort(event.target.value)}
        />
      </Field>
    </>
  )

  return (
    <form
      onSubmit={bindDomain}
      aria-label="Domain binding"
      className="@container flex flex-col gap-4"
    >
      {/* Compact single-row Exposure Mode Switcher */}
      <div
        role="radiogroup"
        aria-label="Exposure mode"
        className="grid grid-cols-2 gap-1 border bg-muted/40 p-1 sm:grid-cols-4"
      >
        {(
          [
            { id: "domain", label: "Domain", icon: GlobeIcon },
            { id: "local_port", label: "LAN Port", icon: NetworkIcon },
            { id: "local_domain", label: "Local Host", icon: WifiIcon },
            { id: "tailscale", label: "Tailscale", icon: ShieldIcon },
          ] as const
        ).map((item) => {
          const Icon = item.icon
          const active = exposureMode === item.id
          return (
            <button
              key={item.id}
              type="button"
              role="radio"
              aria-checked={active}
              disabled={savingRoute}
              onClick={() => selectExposureMode(item.id)}
              className={cn(
                "inline-flex min-w-0 items-center justify-center gap-1.5 px-2.5 py-1.5 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                active
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground"
              )}
            >
              <Icon className="size-3.5 shrink-0" />
              <span className="truncate">{item.label}</span>
              {item.id === "tailscale" && (
                <span
                  aria-label={
                    tailscale?.connected
                      ? "Tailscale connected"
                      : "Tailscale offline"
                  }
                  className={cn(
                    "size-1.5 shrink-0 rounded-full",
                    tailscale?.connected
                      ? "bg-[var(--status-success)]"
                      : "bg-muted-foreground/40"
                  )}
                />
              )}
            </button>
          )
        })}
      </div>

      {/* Per-mode fields */}
      {exposureMode === "domain" && (
        <>
          {wildcardBase && (
            <div className="flex items-center">
              <div
                role="group"
                aria-label="Domain type"
                className="inline-flex border bg-muted/40 p-0.5"
              >
                <button
                  type="button"
                  disabled={savingRoute}
                  aria-pressed={subdomainMode}
                  onClick={() => {
                    if (subdomainMode) return
                    setUseCustomDomain(false)
                    setRouteHost("")
                  }}
                  className={cn(
                    "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                    subdomainMode
                      ? "bg-background text-foreground shadow-xs"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  Subdomain
                </button>
                <button
                  type="button"
                  disabled={savingRoute}
                  aria-pressed={!subdomainMode}
                  onClick={() => {
                    if (!subdomainMode) return
                    setUseCustomDomain(true)
                    setRouteHost("")
                  }}
                  className={cn(
                    "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                    !subdomainMode
                      ? "bg-background text-foreground shadow-xs"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  Custom domain
                </button>
              </div>
            </div>
          )}
          <div className="grid grid-cols-1 items-start gap-3 @md:grid-cols-[minmax(0,1fr)_10rem]">
            <Field className="min-w-0">
              <FieldLabel htmlFor={hostId}>
                {subdomainMode ? "Subdomain" : "Domain"}
              </FieldLabel>
              <div className="flex items-center">
                <Select
                  value={routeAutoHttps ? "https" : "http"}
                  items={{ https: "HTTPS", http: "HTTP" }}
                  onValueChange={(value) =>
                    setRouteAutoHttps(value === "https")
                  }
                  disabled={savingRoute}
                >
                  <SelectTrigger
                    aria-label="Protocol"
                    className="w-20 shrink-0 border-r-0 focus-visible:z-10"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent align="start" alignItemWithTrigger={false}>
                    <SelectGroup>
                      <SelectItem value="https">HTTPS</SelectItem>
                      <SelectItem value="http">HTTP</SelectItem>
                    </SelectGroup>
                  </SelectContent>
                </Select>
                <div className="flex min-w-0 flex-1 items-center">
                  <Input
                    id={hostId}
                    required
                    disabled={savingRoute}
                    placeholder={subdomainMode ? app.slug : "app.example.com"}
                    className="font-mono"
                    value={routeHost}
                    onChange={(e) => setRouteHost(e.target.value)}
                  />
                  {subdomainMode && (
                    <span
                      className="flex h-8 max-w-[48%] min-w-0 shrink-0 items-center border border-l-0 bg-muted px-2 font-mono text-xs text-muted-foreground"
                      title={wildcardBase ?? undefined}
                    >
                      <span className="truncate">.{wildcardBase}</span>
                    </span>
                  )}
                </div>
              </div>
            </Field>
            <Field className="min-w-0">
              <FieldLabel htmlFor={pathId}>Path prefix</FieldLabel>
              <Input
                id={pathId}
                placeholder="/"
                disabled={savingRoute}
                className="font-mono"
                value={routePath}
                onChange={(e) => setRoutePath(e.target.value)}
              />
            </Field>
          </div>
        </>
      )}

      {exposureMode === "local_port" && (
        <div className="flex flex-col gap-3">
          <div
            className={
              services
                ? "grid grid-cols-1 items-start gap-3 @md:grid-cols-[10rem_minmax(0,1fr)_8rem]"
                : "grid grid-cols-1 items-start gap-3 @md:grid-cols-2"
            }
          >
            <Field className="min-w-0">
              <FieldLabel htmlFor={listenPortId}>Host listen port</FieldLabel>
              <Input
                id={listenPortId}
                type="number"
                min={1024}
                max={65535}
                step={1}
                required
                disabled={savingRoute}
                placeholder={String(suggestedLanPorts[0] ?? 8081)}
                className="font-mono"
                value={listenPort}
                onChange={(e) => setListenPort(e.target.value)}
              />
            </Field>
            {services ? (
              composeServiceFields
            ) : (
              <Field className="min-w-0">
                <FieldLabel htmlFor={targetPortId}>
                  Target container port
                </FieldLabel>
                <Input
                  id={targetPortId}
                  type="number"
                  min={1}
                  max={65535}
                  step={1}
                  required
                  disabled={savingRoute}
                  placeholder={String(app.container_port)}
                  className="font-mono"
                  value={targetPort}
                  onChange={(e) => setTargetPort(e.target.value)}
                />
              </Field>
            )}
          </div>

          {suggestedLanPorts.length > 0 && (
            <div className="flex flex-wrap items-center gap-1.5 text-xs">
              <span className="text-muted-foreground">Available ports:</span>
              {suggestedLanPorts.map((port) => {
                const active = listenPort === String(port)
                return (
                  <Button
                    key={port}
                    type="button"
                    size="xs"
                    variant={active ? "default" : "outline"}
                    disabled={savingRoute}
                    className="font-mono"
                    onClick={() => setListenPort(String(port))}
                  >
                    :{port}
                  </Button>
                )
              })}
            </div>
          )}
        </div>
      )}

      {exposureMode === "local_domain" && (
        <div className="flex flex-col gap-3">
          <div className="grid grid-cols-1 items-start gap-3 @md:grid-cols-[minmax(0,1fr)_10rem]">
            <Field className="min-w-0">
              <FieldLabel htmlFor={hostId}>Local hostname</FieldLabel>
              <Input
                id={hostId}
                required
                disabled={savingRoute}
                placeholder={nipIoSuggestion ?? localSuggestion}
                className="font-mono"
                value={routeHost}
                onChange={(e) => setRouteHost(e.target.value)}
              />
            </Field>
            <Field className="min-w-0">
              <FieldLabel htmlFor={pathId}>Path prefix</FieldLabel>
              <Input
                id={pathId}
                placeholder="/"
                disabled={savingRoute}
                className="font-mono"
                value={routePath}
                onChange={(e) => setRoutePath(e.target.value)}
              />
            </Field>
          </div>
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="text-muted-foreground">Quick-fill:</span>
            {nipIoSuggestion && (
              <Button
                type="button"
                size="xs"
                variant={
                  routeHost.trim().toLowerCase() === nipIoSuggestion
                    ? "default"
                    : "outline"
                }
                disabled={savingRoute}
                onClick={() => setRouteHost(nipIoSuggestion)}
              >
                <span>nip.io (LAN)</span>
                <span className="font-mono opacity-75">{nipIoSuggestion}</span>
              </Button>
            )}
            <Button
              type="button"
              size="xs"
              variant={
                routeHost.trim().toLowerCase() === localSuggestion
                  ? "default"
                  : "outline"
              }
              disabled={savingRoute}
              onClick={() => setRouteHost(localSuggestion)}
            >
              <span>mDNS (.local)</span>
              <span className="font-mono opacity-75">{localSuggestion}</span>
            </Button>
          </div>
        </div>
      )}

      {exposureMode === "tailscale" && (
        <div className="flex flex-col gap-3">
          {tailscale?.connected ? (
            <div className="flex flex-wrap items-center justify-between gap-2 border bg-muted/30 px-3 py-2 text-xs">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <StatusIndicator status="online" label="Tailscale connected" />
                {tailscaleDns && (
                  <span className="font-mono text-foreground">
                    {tailscaleDns}
                  </span>
                )}
              </div>
              {tailscale.tailscale_ip && (
                <span className="font-mono text-muted-foreground">
                  {tailscale.tailscale_ip}
                </span>
              )}
            </div>
          ) : tailscale?.installed ? (
            <Alert>
              <InfoIcon />
              <AlertTitle>
                Tailscale is disconnected
                {tailscale.backend_state ? ` (${tailscale.backend_state})` : ""}
              </AlertTitle>
              <AlertDescription className="flex flex-wrap items-center gap-2">
                <span>
                  Connect this node from <strong>Node → General</strong> or run{" "}
                  <code className="font-mono text-foreground">
                    tailscale up
                  </code>{" "}
                  on the host.
                </span>
                {tailscale.auth_url && (
                  <a
                    href={tailscale.auth_url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="inline-flex items-center gap-1 font-medium underline"
                  >
                    Open login URL
                    <ExternalLinkIcon className="size-3" />
                  </a>
                )}
              </AlertDescription>
            </Alert>
          ) : !node || node.status !== "online" || !node.metrics ? (
            <Alert>
              <InfoIcon />
              <AlertTitle>
                {!node || node.status !== "online"
                  ? "Target node is offline"
                  : "Waiting for node telemetry"}
              </AlertTitle>
              <AlertDescription>
                Reconnect the assigned node (or reassign this application to an
                active node) to check Tailscale status and bind{" "}
                <code className="font-mono">*.ts.net</code> routes.
              </AlertDescription>
            </Alert>
          ) : (
            <Alert>
              <InfoIcon />
              <AlertTitle>Tailscale is not installed on this node</AlertTitle>
              <AlertDescription className="flex flex-wrap items-center gap-2">
                <span>
                  Install Tailscale on the host and sign in to enable{" "}
                  <code className="font-mono">*.ts.net</code> routes.
                </span>
                <a
                  href="https://tailscale.com/download"
                  target="_blank"
                  rel="noopener noreferrer"
                  className="inline-flex items-center gap-1 font-medium underline"
                >
                  Download Tailscale
                  <ExternalLinkIcon className="size-3" />
                </a>
              </AlertDescription>
            </Alert>
          )}

          {tailscale?.connected &&
            tailscaleProtocol === "tcp" &&
            Boolean(services) && (
              <Alert>
                <InfoIcon />
                <AlertTitle>Compose TCP note</AlertTitle>
                <AlertDescription>
                  On Windows and macOS Docker Desktop, host-mode{" "}
                  <code className="font-mono">tailscale serve --tcp</code>{" "}
                  cannot reach internal Compose IPs directly. Use{" "}
                  <strong>Dedicated Hostname (Sidecar)</strong> below for
                  reliable Compose TCP access.
                </AlertDescription>
              </Alert>
            )}

          {tailscale?.connected &&
            tailscaleProtocol === "https" &&
            tailscale.https_enabled === false && (
              <Alert>
                <AlertTriangleIcon />
                <AlertTitle>HTTPS certificates not enabled</AlertTitle>
                <AlertDescription>
                  Enable MagicDNS and HTTPS Certificates in your Tailscale Admin
                  Console (DNS tab) before serving HTTPS routes.
                </AlertDescription>
              </Alert>
            )}

          {tailscale?.connected &&
            tailscaleFunnel &&
            tailscale.funnel_capable === false && (
              <Alert>
                <AlertTriangleIcon />
                <AlertTitle>Funnel is not enabled in tailnet ACL</AlertTitle>
                <AlertDescription className="flex flex-col gap-2">
                  <span>
                    Add this <code className="font-mono">nodeAttrs</code> block
                    to your Tailscale ACL policy to allow public Funnel:
                  </span>
                  <div className="flex items-start gap-2 border bg-muted/40 p-2">
                    <pre className="min-w-0 flex-1 overflow-x-auto font-mono text-xs">
                      {FUNNEL_ACL_SNIPPET}
                    </pre>
                    <Button
                      type="button"
                      size="xs"
                      variant="outline"
                      onClick={() => {
                        void navigator.clipboard.writeText(FUNNEL_ACL_SNIPPET)
                        toast.add({
                          type: "success",
                          title: "ACL snippet copied",
                        })
                      }}
                    >
                      <CopyIcon data-icon="inline-start" />
                      Copy
                    </Button>
                  </div>
                </AlertDescription>
              </Alert>
            )}

          {/* Access Scope (primary choice) */}
          <div className="flex flex-col gap-1.5">
            <span className="text-xs font-medium">Access scope</span>
            <div
              role="radiogroup"
              aria-label="Tailscale access scope"
              className="grid grid-cols-1 gap-2 sm:grid-cols-2"
            >
              <button
                type="button"
                role="radio"
                aria-checked={!tailscaleFunnel}
                disabled={savingRoute}
                onClick={() => selectTailscaleScope(false)}
                className={cn(
                  "flex min-w-0 flex-col gap-0.5 border px-3 py-2 text-left transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                  !tailscaleFunnel
                    ? "border-foreground bg-muted/50 text-foreground"
                    : "border-border bg-card text-muted-foreground hover:border-foreground/40 hover:text-foreground"
                )}
              >
                <span className="inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap">
                  <LockKeyholeIcon className="size-3.5 shrink-0" />
                  Tailnet Private
                </span>
                <span className="text-xs text-muted-foreground">
                  Devices in your tailnet only
                </span>
              </button>

              <button
                type="button"
                role="radio"
                aria-checked={tailscaleFunnel}
                disabled={savingRoute}
                onClick={() => selectTailscaleScope(true)}
                className={cn(
                  "flex min-w-0 flex-col gap-0.5 border px-3 py-2 text-left transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                  tailscaleFunnel
                    ? "border-foreground bg-muted/50 text-foreground"
                    : "border-border bg-card text-muted-foreground hover:border-foreground/40 hover:text-foreground"
                )}
              >
                <span className="inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap">
                  <GlobeIcon className="size-3.5 shrink-0" />
                  Public Funnel
                </span>
                <span className="text-xs text-muted-foreground">
                  Exposed to public internet
                </span>
              </button>
            </div>
          </div>

          {tailscaleFunnel ? (
            <Field className="min-w-0">
              <FieldLabel>
                Funnel {tailscaleProtocol === "tcp" ? "TCP" : "HTTPS"} port
              </FieldLabel>
              <div
                role="group"
                aria-label="Tailscale Funnel port"
                className="flex items-center gap-1.5"
              >
                {FUNNEL_PORTS.map((port) => {
                  const selected = effectiveTailscalePort === port
                  return (
                    <Button
                      key={port}
                      type="button"
                      size="default"
                      variant={selected ? "default" : "outline"}
                      disabled={savingRoute}
                      aria-pressed={selected}
                      className="flex-1 font-mono"
                      onClick={() => setListenPort(String(port))}
                    >
                      :{port}
                    </Button>
                  )
                })}
              </div>
            </Field>
          ) : (
            <Field className="min-w-0">
              <FieldLabel htmlFor={listenPortId}>
                {tailscaleProtocol === "tcp" ? "TCP port" : "HTTPS port"}
              </FieldLabel>
              <Input
                id={listenPortId}
                type="number"
                min={1}
                max={65535}
                step={1}
                disabled={savingRoute}
                placeholder="443"
                className="font-mono"
                value={listenPort}
                onChange={(e) => setListenPort(e.target.value)}
              />
            </Field>
          )}

          {tailscaleConflict && (
            <Alert variant="destructive">
              <AlertTriangleIcon />
              <AlertTitle>Port conflict</AlertTitle>
              <AlertDescription>{tailscaleConflict}</AlertDescription>
            </Alert>
          )}

          {/* Progressive disclosure for less-common Tailscale options */}
          <details className="border bg-muted/20 px-3 py-2 text-xs">
            <summary className="cursor-pointer font-medium text-muted-foreground select-none hover:text-foreground">
              Advanced options (protocol, path, ports)
            </summary>
            <div className="mt-3 flex flex-col gap-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-muted-foreground">Protocol</span>
                <div
                  role="group"
                  aria-label="Tailscale protocol"
                  className="inline-flex border bg-muted/40 p-0.5"
                >
                  <button
                    type="button"
                    disabled={savingRoute}
                    aria-pressed={tailscaleProtocol === "https"}
                    onClick={() => setTailscaleProtocol("https")}
                    className={cn(
                      "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                      tailscaleProtocol === "https"
                        ? "bg-background text-foreground shadow-xs"
                        : "text-muted-foreground hover:text-foreground"
                    )}
                  >
                    HTTPS
                  </button>
                  <button
                    type="button"
                    disabled={savingRoute}
                    aria-pressed={tailscaleProtocol === "tcp"}
                    onClick={() => {
                      setTailscaleProtocol("tcp")
                      setRoutePath("/")
                    }}
                    className={cn(
                      "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                      tailscaleProtocol === "tcp"
                        ? "bg-background text-foreground shadow-xs"
                        : "text-muted-foreground hover:text-foreground"
                    )}
                  >
                    TCP
                  </button>
                </div>
              </div>

              {tailscaleProtocol === "https" && (
                <Field className="min-w-0">
                  <FieldLabel htmlFor={pathId}>Path prefix</FieldLabel>
                  <Input
                    id={pathId}
                    placeholder="/"
                    disabled={savingRoute}
                    className="font-mono"
                    value={routePath}
                    onChange={(e) => setRoutePath(e.target.value)}
                  />
                </Field>
              )}

              {!tailscaleFunnel && (
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="text-muted-foreground">Common ports:</span>
                  {TAILNET_QUICK_PORTS.map((port) => {
                    const selected = effectiveTailscalePort === port
                    return (
                      <Button
                        key={port}
                        type="button"
                        size="xs"
                        variant={selected ? "default" : "outline"}
                        disabled={savingRoute}
                        className="font-mono"
                        onClick={() => setListenPort(String(port))}
                      >
                        :{port}
                      </Button>
                    )
                  })}
                </div>
              )}

              {usedTailscaleRoutes.length > 0 && (
                <div className="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
                  <span>Used on node:</span>
                  {usedTailscaleRoutes.map((item) => (
                    <Badge
                      key={item.id}
                      variant="outline"
                      className="font-mono text-xs"
                    >
                      :{item.port}
                      {item.protocol === "tcp" ? " TCP" : item.path} ·{" "}
                      {item.funnel ? "Funnel" : "Private"}
                    </Badge>
                  ))}
                </div>
              )}
            </div>
          </details>
        </div>
      )}

      {services && exposureMode !== "local_port" && (
        <div className="grid grid-cols-1 items-start gap-3 sm:grid-cols-[minmax(0,1fr)_8rem]">
          {composeServiceFields}
        </div>
      )}

      <div className="flex items-center justify-end gap-2 border-t pt-3">
        {onCancel && (
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={savingRoute}
            onClick={onCancel}
          >
            Cancel
          </Button>
        )}
        <Button type="submit" size="sm" disabled={!canBindDomain}>
          {savingRoute ? (
            <Spinner data-icon="inline-start" />
          ) : (
            <PlusIcon data-icon="inline-start" />
          )}
          {submitLabel}
        </Button>
      </div>
    </form>
  )
}

const VIEWS = {
  overview: "Overview",
  deployments: "Deployments",
  logs: "Logs",
  metrics: "Metrics",
  settings: "Settings",
}
const SETTINGS = {
  general: "General",
  "docker-preview": "Source & build",
  env: "Environment variables",
  domains: "Domains and networking",
  runtime: "Runtime and storage",
  ops: "Operations",
  previews: "PR previews",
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
  const requested = search.get("tab") ?? (wanted ? "deployments" : "overview")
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
      : "overview"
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
  React.useEffect(() => {
    if (!loadComposeServices) return
    let request: AbortController | undefined

    async function loadServices() {
      request?.abort()
      request = new AbortController()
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
    }

    void loadServices()
    window.addEventListener("focus", loadServices)
    return () => {
      request?.abort()
      window.removeEventListener("focus", loadServices)
    }
  }, [app.id, includeStoppedServices, loadComposeServices, serviceKey])

  const serviceError = currentServices?.error && (
    <Alert variant="destructive">
      <AlertTitle>Could not load services</AlertTitle>
      <AlertDescription>{currentServices.error}</AlertDescription>
      <AlertAction>
        <Button
          type="button"
          size="xs"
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

  // Auto-refresh deployment status (3s while deploying, 15s when idle; pauses in hidden tabs)
  React.useEffect(() => {
    const intervalMs = hasInProgressDeployment ? 3000 : 15000
    let inFlight = false
    let controller: AbortController | null = null

    async function pollDeployments() {
      if (inFlight || document.visibilityState !== "visible") return
      inFlight = true
      controller = new AbortController()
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
        // Ignore transient network/abort errors during background polling
      } finally {
        inFlight = false
      }
    }

    const timer = window.setInterval(() => {
      void pollDeployments()
    }, intervalMs)

    const onVisibilityOrFocus = () => {
      if (document.visibilityState === "visible") {
        void pollDeployments()
      }
    }

    document.addEventListener("visibilitychange", onVisibilityOrFocus)
    window.addEventListener("focus", onVisibilityOrFocus)

    return () => {
      window.clearInterval(timer)
      document.removeEventListener("visibilitychange", onVisibilityOrFocus)
      window.removeEventListener("focus", onVisibilityOrFocus)
      controller?.abort()
    }
  }, [app.id, hasInProgressDeployment])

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

  const latestDep = deployments.find((dep) => !dep.preview_pr_number)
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

  return (
    <div className="flex flex-col gap-5 md:min-h-0 md:flex-1">
      {/* Flat, clean application header */}
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="min-w-0 font-heading text-xl font-semibold tracking-tight break-words sm:text-2xl">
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

          <div className="flex flex-wrap items-center gap-x-2 gap-y-1 font-mono text-xs text-muted-foreground">
            <span className="inline-flex min-w-0 items-center gap-1.5">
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
            <span className="inline-flex items-center gap-2 whitespace-nowrap">
              <span aria-hidden="true" className="text-border">
                ·
              </span>
              <span>{app.build_strategy}</span>
            </span>
            <span className="inline-flex items-center gap-2 whitespace-nowrap">
              <span aria-hidden="true" className="text-border">
                ·
              </span>
              <span className="tabular-nums">:{app.container_port}</span>
            </span>
            {nodeName && (
              <span className="inline-flex items-center gap-2 whitespace-nowrap">
                <span aria-hidden="true" className="text-border">
                  ·
                </span>
                <span className="inline-flex items-center gap-1">
                  <ServerIcon className="size-3 shrink-0" />
                  {nodeName}
                </span>
              </span>
            )}
          </div>
        </div>

        {canDeploy && (
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              onClick={() => setActiveTab("terminal")}
            >
              <TerminalIcon data-icon="inline-start" /> Terminal
            </Button>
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
                    size="sm"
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

                  {isRunning && (
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={Boolean(busyContainerAction)}
                      onClick={() => void runContainerAction("stop")}
                    >
                      {busyContainerAction === "stop" ? (
                        <Spinner data-icon="inline-start" />
                      ) : (
                        <SquareIcon data-icon="inline-start" />
                      )}
                      {busyContainerAction === "stop" ? "Stopping…" : "Stop"}
                    </Button>
                  )}

                  <DropdownMenu>
                    <DropdownMenuTrigger
                      render={
                        <Button
                          size="icon-sm"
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
                              <DropdownMenuItem
                                disabled={Boolean(busyContainerAction)}
                                onClick={() => setRestartReview(true)}
                              >
                                <RotateCcwIcon />
                                <span>Restart</span>
                              </DropdownMenuItem>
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
        className="min-w-0 gap-4 md:min-h-0 md:flex-1 md:[&>[data-slot=tabs-content]]:min-h-0 md:[&>[data-slot=tabs-content]]:overflow-y-auto"
      >
        <TabsList
          aria-label="Application"
          variant="line"
          className="h-auto min-h-9 w-full flex-wrap justify-start border-b px-0"
        >
          {Object.entries(VIEWS).map(([value, label]) => (
            <TabsTrigger
              key={value}
              value={value}
              className="min-h-9 flex-none px-2 after:bottom-0"
            >
              {label}
            </TabsTrigger>
          ))}
        </TabsList>
        <TabsContent value="overview">
          <div className="grid grid-cols-1 gap-px border bg-border sm:grid-cols-2">
            <section className="flex min-w-0 flex-col items-start gap-2 bg-background p-4">
              <h3 className="text-sm font-semibold">Active release</h3>
              <p className="font-mono text-sm break-all">
                {activeRelease?.commit_sha?.slice(0, 7) ??
                  app.active_deployment_id ??
                  "No active release"}
              </p>
              <StatusIndicator
                status={headerStatus.status}
                label={headerStatus.label}
              />
              {app.active_deployment_id && (
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => setActiveTab("logs")}
                >
                  Runtime logs
                </Button>
              )}
            </section>
            <section className="flex min-w-0 flex-col items-start gap-2 bg-background p-4">
              <h3 className="text-sm font-semibold">Latest deployment</h3>
              <p className="font-mono text-sm break-all">
                {latestDep?.commit_sha?.slice(0, 7) ??
                  latestDep?.image_tag ??
                  (deploymentError
                    ? "Deployment history unavailable"
                    : appDataLoaded
                      ? "No deployments"
                      : "Loading")}
              </p>
              {latestDep && <StatusIndicator status={latestDep.status} />}
              {latestDep && (
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => selectDeployment(latestDep.id)}
                >
                  View build logs
                </Button>
              )}
            </section>
          </div>
        </TabsContent>
        {/* DEPLOYMENTS TAB */}
        <TabsContent value="deployments" className="flex flex-col gap-4">
          {deploymentError && (
            <Alert>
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
            <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-l-2 border-status-warning bg-muted/40 px-3 py-2 text-xs">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-medium text-foreground">
                  Pending changes
                </span>
                <div className="flex flex-wrap items-center gap-1.5 font-mono">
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
              </div>
              <span className="font-mono text-muted-foreground tabular-nums">
                {diff.changed_fields.length} config · +
                {diff.added_env_keys.length} / -{diff.removed_env_keys.length}{" "}
                env
              </span>
            </div>
          )}

          {!appDataLoaded ? (
            <div
              role="status"
              aria-label="Loading deployments…"
              className="grid grid-cols-1 border bg-card lg:min-h-64 lg:flex-1 lg:grid-cols-[13.5rem_minmax(0,1fr)] lg:grid-rows-[minmax(0,1fr)] xl:grid-cols-[15.5rem_minmax(0,1fr)]"
            >
              <div className="flex flex-col border-b lg:border-r lg:border-b-0">
                <div className="flex shrink-0 items-center justify-between border-b px-3.5 py-2">
                  <Skeleton className="h-3.5 w-16" />
                  <Skeleton className="h-3.5 w-6" />
                </div>
                <div className="flex flex-col divide-y">
                  {Array.from({ length: 3 }).map((_, idx) => (
                    <div
                      key={idx}
                      className="flex flex-col gap-1.5 px-3.5 py-3"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <Skeleton className="h-3.5 w-20" />
                        <Skeleton className="h-3 w-12" />
                      </div>
                      <Skeleton className="h-3 w-36 max-w-full" />
                    </div>
                  ))}
                </div>
              </div>
              <div className="p-3.5">
                <LogLinesSkeleton rows={10} />
              </div>
            </div>
          ) : deployments.length === 0 && !deploymentError ? (
            <Empty className="border bg-card py-10">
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
                  size="sm"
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
            <div className="grid grid-cols-1 border bg-card lg:min-h-64 lg:flex-1 lg:grid-cols-[13.5rem_minmax(0,1fr)] lg:grid-rows-[minmax(0,1fr)] xl:grid-cols-[15.5rem_minmax(0,1fr)]">
              {/* Releases rail */}
              <div className="flex flex-col border-b lg:border-r lg:border-b-0">
                <div className="flex shrink-0 items-center justify-between border-b px-3.5 py-2 text-xs text-muted-foreground">
                  <span className="font-heading font-medium text-foreground">
                    Releases
                  </span>
                  <span className="font-mono tabular-nums">
                    {deployments.length}
                  </span>
                </div>
                <ScrollArea className="max-h-96 overflow-hidden lg:h-auto lg:max-h-none lg:min-h-0 lg:flex-1">
                  <div className="flex flex-col divide-y">
                    {deployments.map((dep) => {
                      const isSelected = selectedDep?.id === dep.id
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
                            isSelected &&
                              "border-l-2 border-l-primary bg-accent/60"
                          )}
                        >
                          <button
                            type="button"
                            onClick={() => selectDeployment(dep.id)}
                            aria-current={isSelected ? "true" : undefined}
                            className="flex min-w-0 flex-1 flex-col gap-1.5 px-3 py-2.5 text-left focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-ring"
                          >
                            <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1">
                              <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1">
                                <span className="font-mono text-xs font-medium">
                                  {dep.commit_sha
                                    ? dep.commit_sha.slice(0, 7)
                                    : dep.id.slice(0, 8)}
                                </span>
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
                                    size="icon-xs"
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
                <div className="flex shrink-0 items-center justify-between gap-2 border-b px-3.5 py-2">
                  <div className="flex min-w-0 items-center gap-2">
                    <span className="shrink-0 font-heading text-xs font-medium whitespace-nowrap">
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

                <ScrollArea className="h-96 overflow-hidden bg-background/40 p-3.5 text-xs leading-relaxed lg:h-auto lg:min-h-0 lg:flex-1">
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
            </div>
          )}
        </TabsContent>

        {/* RUNTIME LOGS TAB */}
        <TabsContent value="logs" className="flex flex-col gap-3">
          {isCompose && effectiveActiveDeploymentId ? (
            serviceError ||
            (composeServices.length ? (
              <ComposeRuntimeLogs
                fetchUrl={`/api/upberth/applications/${app.id}/container/logs`}
                services={composeServices}
              />
            ) : currentServices ? (
              <Empty className="border bg-card py-12">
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
              <div className="border bg-card p-3.5">
                <LogLinesSkeleton rows={8} />
              </div>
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

        {activeTab === "metrics" && (
          <TabsContent
            value="metrics"
            keepMounted
            className="flex flex-col gap-3"
          >
            {!effectiveActiveDeploymentId ? (
              <Empty className="border bg-card py-12">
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
                <Empty className="border bg-card py-12">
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
        )}

        <TabsContent value="settings">
          <Tabs
            value={setting}
            onValueChange={(value) => {
              if (typeof value === "string") setActiveTab(value)
            }}
          >
            <TabsList
              aria-label="Application settings"
              className="h-auto w-full flex-wrap justify-start"
            >
              {Object.entries(SETTINGS)
                .filter(
                  ([value]) =>
                    value !== "docker-preview" ||
                    app.build_strategy !== "prebuilt_image"
                )
                .map(([value, label]) => (
                  <TabsTrigger
                    className="min-h-9 flex-none px-2"
                    key={value}
                    value={value}
                  >
                    {label}
                  </TabsTrigger>
                ))}
            </TabsList>
            <TabsContent value="general">
              <dl className="grid grid-cols-[max-content_1fr] gap-3 border p-4 text-sm">
                <dt>Application</dt>
                <dd className="min-w-0 font-medium break-words">{app.name}</dd>
                <dt>Environment</dt>
                <dd>{environmentName ?? "Unknown"}</dd>
                <dt>Node</dt>
                <dd>{nodeName ?? "Unassigned"}</dd>
              </dl>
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

            {/* ENVIRONMENT TAB */}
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
                onToggleRevealSecrets={() =>
                  setRevealSecrets((value) => !value)
                }
                savingEnv={savingEnv}
                savingEnvKey={savingEnvKey}
                onPersistEnv={persistEnv}
                onBulkSaved={async (saved) => {
                  const savedKeySet = new Set(
                    saved.map((variable) => variable.key)
                  )
                  setEnvVars((vars) =>
                    [
                      ...vars.filter(
                        (variable) => !savedKeySet.has(variable.key)
                      ),
                      ...saved,
                    ].sort((a, b) => a.key.localeCompare(b.key))
                  )
                  await loadAppData()
                }}
                onOpenEnvEditor={(variable) => openEnvEditor(variable)}
                onRequestDeleteEnv={(key) => setEnvToDelete(key)}
              />
            </TabsContent>

            {/* DOMAINS TAB */}
            <TabsContent value="domains" className="flex flex-col gap-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <h3 className="text-sm font-medium">Domains &amp; Routes</h3>
                  {appDataLoaded && routes.length > 0 && (
                    <Badge variant="secondary" className="font-mono text-xs">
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
                <Empty className="border bg-card py-10">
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
                      size="sm"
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
                      size="sm"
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
                      size="sm"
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
                <div className="@container border bg-card">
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
                        <TableHead className="w-20 text-right">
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
                        const copyValue =
                          url.href ??
                          (isTcp && url.display.startsWith("tcp://")
                            ? url.display
                            : null)
                        return (
                          <TableRow
                            key={r.id}
                            className="flex flex-wrap items-center gap-x-3 gap-y-2 p-3 @2xl:table-row @2xl:p-0"
                          >
                            <TableCell className="order-1 p-0 whitespace-nowrap @2xl:p-2">
                              <Badge variant={badge.variant}>
                                {badge.label}
                              </Badge>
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
                                    <ExternalLinkIcon className="size-3 shrink-0 text-muted-foreground" />
                                  </a>
                                ) : (
                                  <span
                                    className="truncate"
                                    title={url.display}
                                  >
                                    {url.display}
                                  </span>
                                )}
                                {copyValue && (
                                  <CopyUrlButton
                                    value={copyValue}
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
                                            size="icon-xs"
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
                                      size="icon-xs"
                                      variant="ghost"
                                      onClick={() => openEditRoute(r)}
                                      aria-label={`Edit ${url.display}`}
                                    >
                                      <PencilIcon />
                                    </Button>
                                  </>
                                )}
                                <Button
                                  size="icon-xs"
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
                </div>
              )}

              <AppTailscaleSidecarCard
                app={app}
                node={node}
                services={isCompose ? composeServices : undefined}
              />

              <Dialog open={addRouteOpen} onOpenChange={setAddRouteOpen}>
                <DialogContent className="sm:max-w-lg">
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
                      Update port, path, protocol, or access scope without
                      deleting the route.
                    </DialogDescription>
                  </DialogHeader>
                  <form
                    onSubmit={saveRouteEdit}
                    className="flex flex-col gap-4"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-medium">Protocol</span>
                      <div className="inline-flex border bg-muted/40 p-0.5">
                        <button
                          type="button"
                          aria-pressed={editProtocol === "https"}
                          onClick={() => setEditProtocol("https")}
                          className={cn(
                            "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring",
                            editProtocol === "https"
                              ? "bg-background text-foreground shadow-xs"
                              : "text-muted-foreground hover:text-foreground"
                          )}
                        >
                          HTTPS
                        </button>
                        <button
                          type="button"
                          aria-pressed={editProtocol === "tcp"}
                          onClick={() => {
                            setEditProtocol("tcp")
                            setEditPath("/")
                          }}
                          className={cn(
                            "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring",
                            editProtocol === "tcp"
                              ? "bg-background text-foreground shadow-xs"
                              : "text-muted-foreground hover:text-foreground"
                          )}
                        >
                          TCP
                        </button>
                      </div>
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-medium">Access scope</span>
                      <div className="inline-flex border bg-muted/40 p-0.5">
                        <button
                          type="button"
                          aria-pressed={!editFunnel}
                          onClick={() => setEditFunnel(false)}
                          className={cn(
                            "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring",
                            !editFunnel
                              ? "bg-background text-foreground shadow-xs"
                              : "text-muted-foreground hover:text-foreground"
                          )}
                        >
                          Tailnet Private
                        </button>
                        <button
                          type="button"
                          aria-pressed={editFunnel}
                          onClick={() => {
                            setEditFunnel(true)
                            if (
                              !(FUNNEL_PORTS as readonly number[]).includes(
                                Number(editPort)
                              )
                            ) {
                              setEditPort("443")
                            }
                          }}
                          className={cn(
                            "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring",
                            editFunnel
                              ? "bg-background text-foreground shadow-xs"
                              : "text-muted-foreground hover:text-foreground"
                          )}
                        >
                          Public Funnel
                        </button>
                      </div>
                    </div>
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="edit-ts-port">Port</FieldLabel>
                        {editFunnel ? (
                          <div className="flex items-center gap-1.5">
                            {FUNNEL_PORTS.map((port) => (
                              <Button
                                key={port}
                                type="button"
                                size="sm"
                                variant={
                                  Number(editPort) === port
                                    ? "default"
                                    : "outline"
                                }
                                className="flex-1 font-mono"
                                onClick={() => setEditPort(String(port))}
                              >
                                :{port}
                              </Button>
                            ))}
                          </div>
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
                        {savingRouteEdit && (
                          <Spinner data-icon="inline-start" />
                        )}
                        {savingRouteEdit ? "Saving…" : "Save changes"}
                      </Button>
                    </DialogFooter>
                  </form>
                </DialogContent>
              </Dialog>
            </TabsContent>

            {/* PR PREVIEWS & WEBHOOK TAB */}
            <TabsContent value="previews" className="flex flex-col gap-4">
              <div className="flex flex-col gap-4 border bg-card p-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="flex items-center gap-2.5">
                    <span className="font-heading text-xs font-medium">
                      GitHub Webhook
                    </span>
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
                  </div>
                  {automaticWebhook === false && (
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
                  )}
                </div>
                {automaticWebhook && (
                  <p className="text-xs text-muted-foreground">
                    Pushes and merges into {app.git_branch ?? "main"} trigger a
                    deployment.
                  </p>
                )}
              </div>

              <form onSubmit={savePreviewSettings} className="border bg-card">
                <div className="flex items-center justify-between gap-4 border-b px-4 py-3">
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="grid size-8 shrink-0 place-items-center border bg-muted/40">
                      <GitPullRequestIcon
                        aria-hidden="true"
                        className="size-4 text-muted-foreground"
                      />
                    </span>
                    <div className="flex flex-col gap-1">
                      <h3
                        id="pr-preview-heading"
                        className="text-sm font-medium"
                      >
                        Automatic PR previews
                      </h3>
                      <p className="text-xs text-muted-foreground">
                        Deploy a preview when a pull request opens or updates.
                      </p>
                    </div>
                  </div>
                  <Switch
                    aria-labelledby="pr-preview-heading"
                    checked={prEnabled}
                    onCheckedChange={setPrEnabled}
                  />
                </div>
                <div className="grid items-start gap-4 p-4 xl:grid-cols-2">
                  <Field>
                    <FieldLabel htmlFor="preview-base">Base domain</FieldLabel>
                    <Input
                      id="preview-base"
                      aria-describedby="preview-domain-example"
                      placeholder="preview.example.com"
                      className="h-9 font-mono"
                      value={previewDomain}
                      onChange={(e) => setPreviewDomain(e.target.value)}
                    />
                  </Field>
                  <Field id="preview-domain-example" className="min-w-0">
                    <span className="text-xs leading-snug font-medium text-muted-foreground">
                      Example for PR #42
                    </span>
                    <code className="flex min-h-9 items-center overflow-x-auto border border-transparent bg-muted/40 px-2.5 py-2 text-xs whitespace-nowrap">
                      {previewExample}
                    </code>
                  </Field>
                </div>
                <div className="flex justify-end border-t bg-muted/20 px-4 py-2.5">
                  <Button
                    type="submit"
                    size="sm"
                    disabled={!previewDirty || savingPreview}
                  >
                    {savingPreview && <Spinner data-icon="inline-start" />}
                    {savingPreview ? "Saving…" : "Save Preview Settings"}
                  </Button>
                </div>
              </form>

              {!appDataLoaded ? (
                <TableCardSkeleton
                  headers={["PR", "Branch", "Preview Domain", "Status"]}
                  columns={["short", "mono", "mono", "status"]}
                  rows={2}
                  label="Loading PR previews…"
                />
              ) : previews.length === 0 ? (
                <Empty className="border bg-card py-8">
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
                <div className="border bg-card">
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
                </div>
              )}
            </TabsContent>

            {/* RUNTIME TAB (Resource Limits, Volumes & Config Files, Linked Services) */}
            <TabsContent value="runtime" className="flex flex-col gap-4">
              <AppRuntimePanel
                key={`${app.id}-${app.environment_id}-${app.registry_id ?? ""}-${app.memory_limit_mb ?? ""}-${app.cpu_limit ?? ""}-${app.pids_limit ?? ""}-${app.base_dir ?? ""}-${(app.watch_paths ?? []).join(",")}`}
                app={app}
                onRefreshApps={onRefreshApps}
              />
            </TabsContent>
            {/* OPS TAB (Cron Jobs, Volume Backups, GPU Passthrough, Node Migration) */}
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
            setActiveTab("overview")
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
            <AlertDialogCancel size="sm">Cancel</AlertDialogCancel>
            <AlertDialogAction
              size="sm"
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
            <AlertDialogCancel size="sm">Cancel</AlertDialogCancel>
            <AlertDialogAction
              size="sm"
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
            <Button size="sm" onClick={() => setWebhookInfo(null)}>
              Done
            </Button>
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
            <AlertDialogCancel size="sm" disabled={Boolean(rollingBackId)}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              size="sm"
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
            <AlertDialogCancel size="sm" disabled={Boolean(removingRouteId)}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              size="sm"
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
            <AlertDialogCancel size="sm" disabled={rotatingWebhook}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              size="sm"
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
            <AlertDialogCancel size="sm" disabled={deleting}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              size="sm"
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
