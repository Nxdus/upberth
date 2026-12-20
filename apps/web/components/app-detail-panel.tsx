"use client"

import * as React from "react"
import { Accordion } from "@base-ui/react/accordion"
import hljs from "highlight.js/lib/core"
import bash from "highlight.js/lib/languages/bash"
import dockerfile from "highlight.js/lib/languages/dockerfile"
import yaml from "highlight.js/lib/languages/yaml"
import {
  ActivityIcon,
  CheckIcon,
  ChevronDownIcon,
  ContainerIcon,
  CopyIcon,
  ExternalLinkIcon,
  EyeIcon,
  EyeOffIcon,
  FileCodeIcon,
  GitBranchIcon,
  GitPullRequestIcon,
  GlobeIcon,
  HistoryIcon,
  InfoIcon,
  KeyRoundIcon,
  LockKeyholeIcon,
  MoreHorizontalIcon,
  NetworkIcon,
  PencilIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  RocketIcon,
  RotateCcwIcon,
  SaveIcon,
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
import { ContainerLogsConsole } from "@/components/container-logs-console"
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
import {
  Card,
  CardAction,
  CardContent,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Button } from "@/components/ui/button"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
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
import { Field, FieldError, FieldGroup, FieldLabel } from "@/components/ui/field"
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
  EnvVarPublic,
  PreDeployDiffResponse,
  PreviewDeploymentRecord,
  RotateWebhookResponse,
  RouteExposureMode,
  RouteRecord,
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
  })
}

const DNS_STATUS = {
  checking: { status: "healthchecking", label: "Checking" },
  resolved: { status: "active", label: "Resolves" },
  missing: { status: "degraded", label: "No A/AAAA record" },
  unavailable: { status: "error", label: "Check unavailable" },
}

function DomainDnsStatus({ host }: { host: string }) {
  const [status, setStatus] = React.useState<keyof typeof DNS_STATUS>("checking")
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
            status === "resolved" || status === "missing" ? status : "unavailable"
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
    { path: string; git_ref: string; content: string } | { error: string } | null
  >(null)
  const [attempt, retry] = React.useReducer((count: number) => count + 1, 0)
  const file = result && "content" in result ? result : null
  const error = result && "error" in result ? result.error : null
  const content = file?.content
  const highlighted = React.useMemo(
    () => content === undefined ? "" : hljs.highlight(content, { language }).value,
    [content, language]
  )

  React.useEffect(() => {
    const controller = new AbortController()

    async function load() {
      try {
        const response = await fetch(`/api/upberth/applications/${appId}/build-file`, {
          cache: "no-store",
          signal: controller.signal,
        })
        const data = await response.json()
        if (!response.ok) {
          throw new Error(data.error ?? "Could not load the build file.")
        }
        if (!controller.signal.aborted) setResult(data)
      } catch (error) {
        if (!controller.signal.aborted) {
          setResult({
            error: error instanceof Error ? error.message : "Could not load the build file.",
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
          <h2 className="inline-flex items-center gap-1.5 font-heading text-xs font-medium">
            <FileCodeIcon aria-hidden="true" className="size-3.5 text-muted-foreground" />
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
        ) : (
          <div className="flex flex-col items-start gap-2">
            <p role="status" className="text-muted-foreground">
              {error ?? "Loading build file…"}
            </p>
            {error && (
              <Button
                variant="outline"
                size="xs"
                onClick={() => {
                  setResult(null)
                  retry()
                }}
              >
                Try again
              </Button>
            )}
          </div>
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
}: {
  url: string
  services: ComposeService[]
}) {
  const firstRunning = services.find((service) => service.container_id)

  return (
    <Accordion.Root
      multiple
      defaultValue={firstRunning ? [firstRunning.name] : []}
      className="flex flex-col gap-2 md:min-h-0 md:flex-1"
    >
      {services.map((service) => (
        <Accordion.Item
          key={service.name}
          value={service.name}
          disabled={!service.container_id}
          className="flex shrink-0 flex-col border bg-card md:data-open:min-h-0 md:data-open:flex-1"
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
          <Accordion.Panel className="max-h-[60dvh] min-w-0 overflow-y-auto overscroll-y-contain border-t md:max-h-none md:min-h-0 md:flex-1">
            {service.container_id && (
              <div className="flex min-w-0 flex-col gap-3 p-3.5">
                <ApplicationMetrics
                  key={service.container_id}
                  url={`${url}?service=${encodeURIComponent(service.name)}`}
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
const LAN_PORT_SUGGESTIONS = [8081, 8082, 3001, 9000, 8083, 8084, 3002, 9001] as const

function getRouteMode(route: Pick<RouteRecord, "exposure_mode">): RouteExposureMode {
  return route.exposure_mode ?? "domain"
}

function getRouteBadge(route: Pick<RouteRecord, "exposure_mode" | "tailscale_funnel">): {
  label: string
  variant: "outline" | "secondary" | "default"
} {
  const mode = getRouteMode(route)
  switch (mode) {
    case "local_port":
      return { label: "LAN Port", variant: "secondary" }
    case "local_domain":
      return { label: "Local Host", variant: "secondary" }
    case "tailscale":
      return route.tailscale_funnel
        ? { label: "Tailscale Funnel", variant: "default" }
        : { label: "Tailscale", variant: "secondary" }
    default:
      return { label: "Domain", variant: "outline" }
  }
}

function getRouteUrl(
  route: Pick<
    RouteRecord,
    "exposure_mode" | "host" | "path_prefix" | "listen_port" | "auto_https"
  >,
  node?: NodeSnapshot | null
): { href: string | null; display: string } {
  const mode = getRouteMode(route)
  const path = route.path_prefix && route.path_prefix !== "/" ? route.path_prefix : ""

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
    const dns = rawDns ? rawDns.replace(/:\d+$/, "") : null
    const portSuffix =
      route.listen_port && route.listen_port !== 443 ? `:${route.listen_port}` : ""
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
  services,
  servicePlaceholder,
  onBound,
}: {
  app: Pick<ApplicationRecord, "id" | "slug" | "container_port">
  node?: NodeSnapshot | null
  wildcardBase: string | null
  existingRoutes: RouteRecord[]
  services?: ComposeService[]
  servicePlaceholder: string
  onBound: (route: RouteRecord) => void
}) {
  const hostId = React.useId()
  const pathId = React.useId()
  const listenPortId = React.useId()
  const targetPortId = React.useId()
  const serviceId = React.useId()
  const portId = React.useId()

  const [exposureMode, setExposureMode] = React.useState<RouteExposureMode>("domain")
  const [routeHost, setRouteHost] = React.useState("")
  const [useCustomDomain, setUseCustomDomain] = React.useState(false)
  const [routePath, setRoutePath] = React.useState("/")
  const [routeAutoHttps, setRouteAutoHttps] = React.useState(true)
  const [listenPort, setListenPort] = React.useState("")
  const [targetPort, setTargetPort] = React.useState(String(app.container_port))
  const [tailscaleFunnel, setTailscaleFunnel] = React.useState(false)
  const [serviceName, setServiceName] = React.useState("")
  const [domainPort, setDomainPort] = React.useState("")
  const [savingRoute, setSavingRoute] = React.useState(false)

  const lanIp = node?.metrics?.lan_ips?.[0] ?? null
  const tailscale = node?.metrics?.tailscale ?? null
  const tailscaleDns = tailscale?.dns_name?.replace(/\.$/, "") ?? null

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
      LAN_PORT_SUGGESTIONS.filter((port) => !usedLanPorts.has(port)).slice(0, 4),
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
            ? tailscaleDns ?? ""
            : ""

    const payload: Record<string, unknown> = {
      exposure_mode: exposureMode,
      host: fullHost,
      path_prefix: exposureMode === "local_port" ? "/" : routePath.trim() || "/",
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
      toast.add({
        type: "success",
        title: "Route bound",
        description: getRouteUrl(created, node).display,
      })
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
            <SelectValue placeholder={servicePlaceholder} />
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
    <form onSubmit={bindDomain} aria-label="Domain binding">
      <Card className="@container">
        <CardHeader className="items-center">
          <CardTitle className="flex items-center gap-2">
            <GlobeIcon className="size-4 text-muted-foreground" />
            Route &amp; Exposure
          </CardTitle>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          {/* 4-option Exposure Mode Selector Grid */}
          <div
            role="radiogroup"
            aria-label="Exposure mode"
            className="grid grid-cols-2 gap-2 @2xl:grid-cols-4"
          >
            <button
              type="button"
              role="radio"
              aria-checked={exposureMode === "domain"}
              disabled={savingRoute}
              onClick={() => selectExposureMode("domain")}
              className={cn(
                "flex min-w-0 flex-col gap-1 border px-3 py-2.5 text-left transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                exposureMode === "domain"
                  ? "border-foreground bg-muted/50 text-foreground"
                  : "border-border bg-card text-muted-foreground hover:border-foreground/40 hover:text-foreground"
              )}
            >
              <div className="flex items-center justify-between gap-1.5">
                <span className="inline-flex min-w-0 items-center gap-1.5 text-xs font-medium">
                  <GlobeIcon className="size-3.5 shrink-0" />
                  <span className="truncate">Domain</span>
                </span>
                {wildcardBase && (
                  <span className="shrink-0 border bg-background px-1 py-0 text-[10px] font-medium text-muted-foreground">
                    Wildcard
                  </span>
                )}
              </div>
              <span className="truncate text-[11px] text-muted-foreground">
                Public DNS &amp; HTTPS
              </span>
            </button>

            <button
              type="button"
              role="radio"
              aria-checked={exposureMode === "local_port"}
              disabled={savingRoute}
              onClick={() => selectExposureMode("local_port")}
              className={cn(
                "flex min-w-0 flex-col gap-1 border px-3 py-2.5 text-left transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                exposureMode === "local_port"
                  ? "border-foreground bg-muted/50 text-foreground"
                  : "border-border bg-card text-muted-foreground hover:border-foreground/40 hover:text-foreground"
              )}
            >
              <div className="flex items-center justify-between gap-1.5">
                <span className="inline-flex min-w-0 items-center gap-1.5 text-xs font-medium">
                  <NetworkIcon className="size-3.5 shrink-0" />
                  <span className="truncate">Local Port</span>
                </span>
                {lanIp && (
                  <span className="truncate font-mono text-[10px] text-muted-foreground">
                    {lanIp}
                  </span>
                )}
              </div>
              <span className="truncate text-[11px] text-muted-foreground">
                Direct LAN IP:Port
              </span>
            </button>

            <button
              type="button"
              role="radio"
              aria-checked={exposureMode === "local_domain"}
              disabled={savingRoute}
              onClick={() => selectExposureMode("local_domain")}
              className={cn(
                "flex min-w-0 flex-col gap-1 border px-3 py-2.5 text-left transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                exposureMode === "local_domain"
                  ? "border-foreground bg-muted/50 text-foreground"
                  : "border-border bg-card text-muted-foreground hover:border-foreground/40 hover:text-foreground"
              )}
            >
              <div className="flex items-center justify-between gap-1.5">
                <span className="inline-flex min-w-0 items-center gap-1.5 text-xs font-medium">
                  <WifiIcon className="size-3.5 shrink-0" />
                  <span className="truncate">Local Host</span>
                </span>
              </div>
              <span className="truncate text-[11px] text-muted-foreground">
                nip.io or .local
              </span>
            </button>

            <button
              type="button"
              role="radio"
              aria-checked={exposureMode === "tailscale"}
              disabled={savingRoute}
              onClick={() => selectExposureMode("tailscale")}
              className={cn(
                "flex min-w-0 flex-col gap-1 border px-3 py-2.5 text-left transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                exposureMode === "tailscale"
                  ? "border-foreground bg-muted/50 text-foreground"
                  : "border-border bg-card text-muted-foreground hover:border-foreground/40 hover:text-foreground"
              )}
            >
              <div className="flex items-center justify-between gap-1.5">
                <span className="inline-flex min-w-0 items-center gap-1.5 text-xs font-medium">
                  <ShieldIcon className="size-3.5 shrink-0" />
                  <span className="truncate">Tailscale</span>
                </span>
                <span
                  aria-label={
                    tailscale?.connected
                      ? "Tailscale connected"
                      : "Tailscale offline"
                  }
                  className={cn(
                    "size-2 shrink-0 rounded-full",
                    tailscale?.connected
                      ? "bg-[var(--status-success)]"
                      : "bg-muted-foreground/40"
                  )}
                />
              </div>
              <span className="truncate text-[11px] text-muted-foreground">
                Private *.ts.net
              </span>
            </button>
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
                    <Button
                      type="button"
                      size="xs"
                      variant={subdomainMode ? "default" : "ghost"}
                      disabled={savingRoute}
                      aria-pressed={subdomainMode}
                      onClick={() => {
                        if (subdomainMode) return
                        setUseCustomDomain(false)
                        setRouteHost("")
                      }}
                    >
                      Subdomain
                    </Button>
                    <Button
                      type="button"
                      size="xs"
                      variant={subdomainMode ? "ghost" : "default"}
                      disabled={savingRoute}
                      aria-pressed={!subdomainMode}
                      onClick={() => {
                        if (!subdomainMode) return
                        setUseCustomDomain(true)
                        setRouteHost("")
                      }}
                    >
                      Custom domain
                    </Button>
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
                  <FieldLabel htmlFor={listenPortId}>
                    Host listen port
                  </FieldLabel>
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
                  <span className="text-muted-foreground">
                    Available ports:
                  </span>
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
                    <span className="font-mono opacity-75">
                      {nipIoSuggestion}
                    </span>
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
                  <span className="font-mono opacity-75">
                    {localSuggestion}
                  </span>
                </Button>
              </div>
            </div>
          )}

          {exposureMode === "tailscale" && (
            <div className="flex flex-col gap-3">
              {tailscale?.connected ? (
                <div className="flex flex-wrap items-center justify-between gap-2 border bg-muted/30 px-3 py-2 text-xs">
                  <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <StatusIndicator
                      status="online"
                      label="Tailscale connected"
                    />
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
              ) : (
                <Alert>
                  <InfoIcon />
                  <AlertTitle>
                    {tailscale?.installed
                      ? "Tailscale is disconnected on this node"
                      : "Tailscale is not enabled on this node"}
                  </AlertTitle>
                  <AlertDescription>
                    Run{" "}
                    <code className="font-mono text-foreground">
                      tailscale up
                    </code>{" "}
                    on this host to connect it to your tailnet and serve{" "}
                    <code className="font-mono">*.ts.net</code> routes.
                  </AlertDescription>
                </Alert>
              )}

              {/* Access Scope segmented toggle */}
              <div className="flex flex-col gap-1.5">
                <span className="text-xs font-medium">Access scope</span>
                <div
                  role="radiogroup"
                  aria-label="Tailscale access scope"
                  className="grid grid-cols-1 gap-2 @md:grid-cols-2"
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
                    <span className="inline-flex items-center gap-1.5 text-xs font-medium">
                      <LockKeyholeIcon className="size-3.5 shrink-0" />
                      Tailnet Private
                    </span>
                    <span className="text-[11px] text-muted-foreground">
                      <code className="font-mono">tailscale serve</code> ·
                      devices in your tailnet only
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
                    <span className="inline-flex items-center gap-1.5 text-xs font-medium">
                      <GlobeIcon className="size-3.5 shrink-0" />
                      Public Funnel
                    </span>
                    <span className="text-[11px] text-muted-foreground">
                      <code className="font-mono">tailscale funnel</code> ·
                      exposed to public internet
                    </span>
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-1 items-start gap-3 @md:grid-cols-[minmax(0,1fr)_10rem]">
                {tailscaleFunnel ? (
                  <Field className="min-w-0">
                    <FieldLabel>Funnel HTTPS port</FieldLabel>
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
                    <FieldLabel htmlFor={listenPortId}>HTTPS port</FieldLabel>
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

              {!tailscaleFunnel && (
                <div className="flex flex-wrap items-center gap-1.5 text-xs">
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
            </div>
          )}

          {services && exposureMode !== "local_port" && (
            <div className="grid grid-cols-1 items-start gap-3 @md:grid-cols-[minmax(0,1fr)_10rem]">
              {composeServiceFields}
            </div>
          )}
        </CardContent>
        <CardFooter className="justify-end">
          <Button type="submit" size="sm" disabled={!canBindDomain}>
            <PlusIcon data-icon="inline-start" />
            {submitLabel}
          </Button>
        </CardFooter>
      </Card>
    </form>
  )
}

export function AppDetailPanel({
  app,
  node,
  nodeName,
  onAppDeleted,
}: {
  app: ApplicationRecord
  node?: NodeSnapshot | null
  nodeName?: string | null
  onAppDeleted: (appId: string) => void
}) {
  const [deployments, setDeployments] = React.useState<DeploymentRecord[]>([])
  const [selectedDepId, setSelectedDepId] = React.useState<string | null>(null)
  const [logsByDep, setLogsByDep] = React.useState<
    Record<string, DeploymentLogRecord[]>
  >({})
  const logs = selectedDepId ? (logsByDep[selectedDepId] ?? []) : []

  const [envVars, setEnvVars] = React.useState<EnvVarPublic[]>([])
  const [revealSecrets, setRevealSecrets] = React.useState(false)
  const [routes, setRoutes] = React.useState<RouteRecord[]>([])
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
  const [automaticWebhook, setAutomaticWebhook] = React.useState<boolean | null>(
    linkedConnectionId ? null : false
  )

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
  const [deleteOpen, setDeleteOpen] = React.useState(false)
  const [deleting, setDeleting] = React.useState(false)

  // Env form state
  const [envKey, setEnvKey] = React.useState("")
  const [envValue, setEnvValue] = React.useState("")
  const [envBuildTime, setEnvBuildTime] = React.useState(false)
  const [envSecret, setEnvSecret] = React.useState(true)
  const [savingEnv, setSavingEnv] = React.useState(false)
  const [envEditor, setEnvEditor] = React.useState<"add" | "edit" | null>(null)
  const envEditorValueRef = React.useRef<HTMLInputElement>(null)
  const duplicateEnvKey =
    envEditor === "add" && envVars.some((variable) => variable.key === envKey.trim())
  const [envToDelete, setEnvToDelete] = React.useState<string | null>(null)
  const [envRetry, setEnvRetry] = React.useState(0)

  const isCompose = app.build_strategy === "compose"
  const [activeTab, setActiveTab] = React.useState("deployments")
  const [envSuggestions, setEnvSuggestions] = React.useState<{
    keys: string[]
    error?: string
  } | null>(null)
  const canDetectEnv =
    Boolean(app.git_repository) && app.build_strategy !== "prebuilt_image"
  const missingEnvKeys =
    envSuggestions?.keys.filter(
      (key) => !envVars.some((variable) => variable.key === key)
    ) ?? []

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
          throw new Error(data.error || "Could not detect environment variables")
        }
        const keys: string[] = await response.json()
        if (!controller.signal.aborted) setEnvSuggestions({ keys })
      } catch (error) {
        if (!controller.signal.aborted) {
          setEnvSuggestions({
            keys: [],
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
    app.active_deployment_id,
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
      Boolean(app.active_deployment_id))
  const currentServices =
    serviceResult?.key === serviceKey ? serviceResult : null
  const composeServices = currentServices?.services ?? []
  const runningServices = composeServices.filter(
    (service) => service.container_id
  )
  const metricsUrl = `/api/upberth/applications/${app.id}/container/stats`
  const terminalService =
    runningServices.find((service) => service.name === terminalChoice)?.name ??
    (runningServices.length === 1 ? runningServices[0].name : "")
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
    const [depRes, envRes, routeRes, diffRes, prevRes] = await Promise.all([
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
      fetch(`/api/upberth/applications/${app.id}/diff`, { cache: "no-store" }),
      fetch(`/api/upberth/applications/${app.id}/previews`, {
        cache: "no-store",
      }),
    ])

    if (depRes.ok) {
      const d = (await depRes.json()) as { deployments: DeploymentRecord[] }
      setDeployments(d.deployments)
      setSelectedDepId((prev) => prev ?? d.deployments[0]?.id ?? null)
    }
    if (envRes.ok) {
      const e = (await envRes.json()) as { env_vars: EnvVarPublic[] }
      setEnvVars(e.env_vars)
    }
    if (routeRes.ok) {
      const r = (await routeRes.json()) as { routes: RouteRecord[] }
      setRoutes(r.routes)
    }
    if (diffRes.ok) {
      setDiff((await diffRes.json()) as PreDeployDiffResponse)
    }
    if (prevRes.ok) {
      const p = (await prevRes.json()) as {
        previews: PreviewDeploymentRecord[]
      }
      setPreviews(p.previews)
    }
  }, [app.id, revealSecrets])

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
        const d = (await res.json()) as { deployments: DeploymentRecord[] }
        if (!controller.signal.aborted) {
          setDeployments(d.deployments)
          setSelectedDepId((prev) => prev ?? d.deployments[0]?.id ?? null)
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
    return () => {
      termWsRef.current?.close()
    }
  }, [])

  // Subscribe to SSE live logs for the selected deployment
  React.useEffect(() => {
    if (!selectedDepId) return
    const depId = selectedDepId
    const es = new EventSource(
      `/api/upberth/deployments/${depId}/logs/stream`
    )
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
  }, [selectedDepId])

  async function triggerDeploy(options?: { noCache?: boolean }) {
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
      setSelectedDepId(created.id)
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
    setSelectedDepId(created.id)
    toast.add({
      type: "success",
      title: "Rollback dispatched",
      description: `Release ${targetDepId.slice(0, 8)}`,
    })
  }

  async function runContainerAction(
    action: "restart" | "stop" | "start" | "inspect"
  ) {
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
    } else {
      toast.add({
        type: "error",
        title: `Container ${action} failed`,
        description: result.error ?? undefined,
      })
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
  }

  async function removeRoute(routeId: string) {
    const res = await fetch(
      `/api/upberth/applications/${app.id}/routes/${routeId}`,
      { method: "DELETE" }
    )
    if (res.ok) {
      toast.add({ type: "success", title: "Domain removed" })
      await loadAppData()
    } else {
      toast.add({ type: "error", title: "Failed to remove domain" })
    }
  }

  async function savePreviewSettings(e: React.FormEvent) {
    e.preventDefault()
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
    await loadAppData()
  }

  async function rotateWebhook() {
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
    setWebhookConfigured(true)
    setWebhookInfo(data as RotateWebhookResponse)
    toast.add({ type: "success", title: "Webhook secret generated" })
  }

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

  const latestDep = deployments[0] ?? null
  const selectedDep =
    deployments.find((d) => d.id === selectedDepId) ?? latestDep
  const headerStatus = React.useMemo(() => {
    const depStatus = latestDep?.status ?? "idle"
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
    }
    return { status: depStatus, label: depStatus }
  }, [
    latestDep?.status,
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
            <h2 className="truncate font-heading text-base font-semibold tracking-tight">
              {app.name}
            </h2>
            <StatusIndicator
              status={headerStatus.status}
              label={headerStatus.label}
            />
          </div>

          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-xs text-muted-foreground">
            <span className="inline-flex min-w-0 items-center gap-1.5">
              {app.git_repository ? (
                <>
                  <GitBranchIcon className="size-3.5 shrink-0" />
                  <span className="truncate">
                    {app.git_repository} ({app.git_branch ?? "main"})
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
            <span className="text-border">·</span>
            <span>{app.build_strategy}</span>
            <span className="text-border">·</span>
            <span className="tabular-nums">:{app.container_port}</span>
            {nodeName && (
              <>
                <span className="text-border">·</span>
                <span className="inline-flex items-center gap-1">
                  <ServerIcon className="size-3 shrink-0" />
                  {nodeName}
                </span>
              </>
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {(() => {
            const normalizedStatus = headerStatus.status.toLowerCase()
            const isRunning =
              normalizedStatus === "running" || normalizedStatus === "degraded"
            const hasDeployed = deployments.length > 0

            return (
              <>
                <Button
                  size="sm"
                  onClick={() => void triggerDeploy()}
                  disabled={deploying}
                >
                  {hasDeployed ? (
                    <RotateCcwIcon data-icon="inline-start" />
                  ) : (
                    <PlayIcon data-icon="inline-start" />
                  )}
                  {deploying
                    ? "Deploying..."
                    : hasDeployed
                      ? "Redeploy"
                      : "Deploy"}
                </Button>

                {isRunning && (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => void runContainerAction("stop")}
                  >
                    <SquareIcon data-icon="inline-start" />
                    Stop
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
                                void triggerDeploy({ noCache: true })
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
                              onClick={() => void runContainerAction("restart")}
                            >
                              <RotateCcwIcon />
                              <span>Restart</span>
                            </DropdownMenuItem>
                          ) : hasDeployed ? (
                            <DropdownMenuItem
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
                        onClick={() => setDeleteOpen(true)}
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
      </div>

      {/* Underline tabs */}
      <Tabs
        value={activeTab}
        onValueChange={(value) => {
          if (typeof value === "string") setActiveTab(value)
        }}
        className="gap-4 md:min-h-0 md:flex-1 md:[&>[data-slot=tabs-content]]:min-h-0 md:[&>[data-slot=tabs-content]]:overflow-y-auto"
      >
        <div className="shrink-0 border-b">
          <TabsList variant="line" className="max-w-full flex-wrap justify-start gap-x-2 p-0 group-data-horizontal/tabs:h-auto [&>[role=tab]]:h-9">
            {app.build_strategy !== "prebuilt_image" && (
              <TabsTrigger value="docker-preview" className="px-2">
                <FileCodeIcon data-icon="inline-start" />
                Docker Preview
              </TabsTrigger>
            )}
            <TabsTrigger value="deployments" className="px-2">
              <RocketIcon data-icon="inline-start" />
              Deployments
            </TabsTrigger>
            <TabsTrigger value="logs" className="px-2">
              <ScrollTextIcon data-icon="inline-start" />
              Runtime Logs
            </TabsTrigger>
            <TabsTrigger value="metrics" className="px-2">
              <ActivityIcon data-icon="inline-start" />
              Metrics
            </TabsTrigger>
            <TabsTrigger value="env" className="px-2">
              <KeyRoundIcon data-icon="inline-start" />
              Environment
              {envVars.length > 0 && (
                <span className="font-mono text-muted-foreground tabular-nums">
                  {envVars.length}
                </span>
              )}
            </TabsTrigger>
            <TabsTrigger value="domains" className="px-2">
              <GlobeIcon data-icon="inline-start" />
              Domains
              {routes.length > 0 && (
                <span className="font-mono text-muted-foreground tabular-nums">
                  {routes.length}
                </span>
              )}
            </TabsTrigger>
            <TabsTrigger value="terminal" className="px-2">
              <TerminalIcon data-icon="inline-start" />
              Terminal
            </TabsTrigger>
            <TabsTrigger value="previews" className="px-2">
              <GitPullRequestIcon data-icon="inline-start" />
              PR Previews
              {previews.length > 0 && (
                <span className="font-mono text-muted-foreground tabular-nums">
                  {previews.length}
                </span>
              )}
            </TabsTrigger>
          </TabsList>
        </div>

        {app.build_strategy !== "prebuilt_image" && (
          <TabsContent value="docker-preview" className="flex min-w-0 flex-col">
            <DockerPreview
              key={app.id}
              appId={app.id}
              language={app.build_strategy === "compose" ? "yaml" : "dockerfile"}
            />
          </TabsContent>
        )}

        {/* DEPLOYMENTS TAB */}
        <TabsContent value="deployments" className="flex flex-col gap-4">
          {diff && diff.has_changes && (
            <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-l-2 border-status-warning bg-muted/40 px-3 py-2 text-xs">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-medium text-foreground">
                  Pending changes
                </span>
                <div className="flex flex-wrap items-center gap-1.5 font-mono">
                  {diff.changed_fields.map((f) => (
                    <Badge key={f.field} variant="outline">
                      {f.field}: {f.previous ?? "∅"} → {f.current ?? "∅"}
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

          {deployments.length === 0 ? (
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
                  onClick={() => void triggerDeploy()}
                  disabled={deploying}
                >
                  <PlayIcon data-icon="inline-start" />
                  {deploying ? "Deploying..." : "Deploy now"}
                </Button>
              </EmptyContent>
            </Empty>
          ) : (
            <div className="grid grid-cols-1 border bg-card lg:min-h-64 lg:flex-1 lg:grid-cols-[16rem_minmax(0,1fr)] lg:grid-rows-[minmax(0,1fr)]">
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
                <ScrollArea className="h-96 overflow-hidden lg:h-auto lg:min-h-0 lg:flex-1">
                  <div className="flex flex-col divide-y">
                    {deployments.map((dep) => {
                      const isSelected = selectedDep?.id === dep.id
                      const canRollback = Boolean(
                        dep.image_tag && !dep.image_tag.startsWith("compose:")
                      )
                      return (
                        <div
                          key={dep.id}
                          role="button"
                          tabIndex={0}
                          onClick={() => setSelectedDepId(dep.id)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault()
                              setSelectedDepId(dep.id)
                            }
                          }}
                          className={cn(
                            "flex cursor-pointer flex-col gap-1.5 px-3.5 py-2.5 text-left transition-colors hover:bg-muted/50",
                            isSelected &&
                              "border-l-2 border-l-primary bg-accent/60"
                          )}
                        >
                          <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1">
                            <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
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

                          <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
                            <span className="truncate font-mono tabular-nums">
                              {formatShortTime(dep.created_at)}
                            </span>
                            {canRollback && (
                              <Button
                                size="icon-xs"
                                variant="ghost"
                                onClick={(ev) => {
                                  ev.stopPropagation()
                                  void triggerRollback(dep.id)
                                }}
                                title="Rollback to this release"
                                aria-label={`Rollback to ${dep.id.slice(0, 8)}`}
                              >
                                <HistoryIcon />
                              </Button>
                            )}
                          </div>
                        </div>
                      )
                    })}
                  </div>
                </ScrollArea>
              </div>

              {/* Live log console */}
              <div className="flex min-w-0 flex-col">
                <div className="flex shrink-0 items-center justify-between gap-2 border-b px-3.5 py-2">
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span className="font-heading text-xs font-medium">
                      Build &amp; Deploy Logs
                    </span>
                    {selectedDep && (
                      <span className="font-mono text-xs text-muted-foreground">
                        {selectedDep.id.slice(0, 8)}
                      </span>
                    )}
                  </div>
                  <div className="flex items-center gap-2">
                    <Button
                      size="xs"
                      variant="ghost"
                      disabled={logs.length === 0}
                      onClick={() =>
                        copyValue(
                          logs.map((l) => l.line).join("\n"),
                          "Deployment logs"
                        )
                      }
                    >
                      <CopyIcon data-icon="inline-start" />
                      Copy
                    </Button>
                  </div>
                </div>

                <ScrollArea className="h-96 overflow-hidden bg-background/40 p-3.5 font-mono text-xs leading-relaxed lg:h-auto lg:min-h-0 lg:flex-1">
                  {logs.length === 0 ? (
                    <div className="text-muted-foreground">
                      Waiting for log events...
                    </div>
                  ) : (
                    <div className="flex flex-col gap-0.5">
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
                                "break-all whitespace-pre-wrap",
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
          {isCompose && app.active_deployment_id ? (
            serviceError || (composeServices.length ? (
              <ComposeRuntimeLogs
                fetchUrl={`/api/upberth/applications/${app.id}/container/logs`}
                services={composeServices}
              />
            ) : (
              <p role="status" className="border bg-card p-3.5 text-muted-foreground">
                {currentServices ? "No Compose services found." : "Loading services…"}
              </p>
            ))
          ) : (
            <ContainerLogsConsole
              fillHeight
              fetchUrl={`/api/upberth/applications/${app.id}/container/logs`}
              containerLabel={latestDep?.container_name ?? app.slug}
              disabled={isCompose || (!app.active_deployment_id && !latestDep?.container_name)}
              disabledMessage="Deploy this application first to inspect runtime container logs."
            />
          )}
        </TabsContent>

        {activeTab === "metrics" && (
          <TabsContent value="metrics" className="flex flex-col gap-3">
            {!app.active_deployment_id ? (
              <Empty className="border bg-card py-12">
                <EmptyHeader>
                  <EmptyMedia variant="icon"><ActivityIcon /></EmptyMedia>
                  <EmptyTitle>No telemetry samples yet</EmptyTitle>
                  <EmptyDescription>Deploy this application to collect container metrics.</EmptyDescription>
                </EmptyHeader>
              </Empty>
            ) : isCompose ? (
              serviceError || (composeServices.length ? (
                <ComposeMetrics
                  key={app.active_deployment_id}
                  url={metricsUrl}
                  services={composeServices}
                />
              ) : (
                <Empty className="border bg-card py-12">
                  <EmptyHeader>
                    <EmptyMedia variant="icon"><ActivityIcon /></EmptyMedia>
                    <EmptyTitle role="status">
                      {currentServices ? "No Compose services found" : "Loading services…"}
                    </EmptyTitle>
                  </EmptyHeader>
                </Empty>
              ))
            ) : (
              <ApplicationMetrics key={app.active_deployment_id} url={metricsUrl} />
            )}
          </TabsContent>
        )}

        {/* ENVIRONMENT TAB */}
        <TabsContent value="env" className="flex flex-col gap-4">
          <div className="flex justify-end">
            <div className="flex flex-wrap items-center gap-2">
              {envVars.some((variable) => variable.is_secret) && (
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => setRevealSecrets((value) => !value)}
                >
                  {revealSecrets ? (
                    <EyeOffIcon data-icon="inline-start" />
                  ) : (
                    <EyeIcon data-icon="inline-start" />
                  )}
                  {revealSecrets ? "Hide values" : "Reveal values"}
                </Button>
              )}
              <Button size="sm" disabled={savingEnv} onClick={() => openEnvEditor()}>
                <PlusIcon data-icon="inline-start" />
                Add variable
              </Button>
            </div>
          </div>

          {canDetectEnv && (!envSuggestions || envSuggestions.error) && (
            <div className="flex flex-wrap items-center gap-2">
              <p className="text-xs text-muted-foreground" role="status">
                {envSuggestions?.error ?? "Checking the repository for variables…"}
              </p>
              {envSuggestions?.error && (
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => {
                    setEnvSuggestions(null)
                    setEnvRetry((value) => value + 1)
                  }}
                >
                  Retry
                </Button>
              )}
            </div>
          )}
          {envVars.length > 0 || missingEnvKeys.length > 0 ? (
            <div className="min-w-0 border bg-card">
              <Table
                className="table-fixed max-sm:block"
                aria-label="Environment variables"
              >
                <TableHeader className="bg-muted/40 max-sm:sr-only">
                  <TableRow>
                    <TableHead scope="col" className="w-[32%] pl-4">
                      Key
                    </TableHead>
                    <TableHead scope="col">Value</TableHead>
                    <TableHead scope="col" className="w-32">
                      Scope
                    </TableHead>
                    <TableHead scope="col" className="w-16 pr-4 text-right">
                      <span className="sr-only">Actions</span>
                    </TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody className="sm:[&_tr>*]:py-2.5 sm:[&_tr>:first-child]:pl-4 sm:[&_tr>:last-child]:pr-4 max-sm:block max-sm:[&_tr]:grid max-sm:[&_tr]:grid-cols-[minmax(0,1fr)_auto] max-sm:[&_tr]:items-center max-sm:[&_tr]:gap-2 max-sm:[&_tr]:p-3 max-sm:[&_tr>*]:p-0">
                  {missingEnvKeys.map((key) => {
                    const formId = `env-${app.id}-${key}`
                    return (
                      <TableRow key={key}>
                        <th
                          scope="row"
                          className="px-2 text-left font-mono font-semibold wrap-anywhere max-sm:col-span-2"
                        >
                          {key}
                        </th>
                        <TableCell className="max-sm:col-span-2">
                          <Input
                            aria-label={`Value for ${key}`}
                            className="font-mono"
                            form={formId}
                            name="value"
                            type="password"
                            autoComplete="new-password"
                            required
                          />
                        </TableCell>
                        <TableCell>
                          <Badge variant="outline">Runtime</Badge>
                        </TableCell>
                        <TableCell className="text-right">
                          <form
                            id={formId}
                            onSubmit={(event) => {
                              event.preventDefault()
                              const value = new FormData(event.currentTarget).get(
                                "value"
                              )
                              if (typeof value === "string") {
                                void persistEnv(key, value, false, true)
                              }
                            }}
                          >
                            <Button
                              type="submit"
                              size="icon-sm"
                              variant="outline"
                              disabled={savingEnv}
                              aria-label={`Save ${key}`}
                              title="Save variable"
                            >
                              <SaveIcon />
                            </Button>
                          </form>
                        </TableCell>
                      </TableRow>
                    )
                  })}
                  {envVars.map((v) => (
                    <TableRow key={v.id}>
                      <th
                        scope="row"
                        className="px-2 text-left font-mono font-semibold wrap-anywhere max-sm:col-span-2"
                      >
                        {v.key}
                      </th>
                      <TableCell className="whitespace-pre-wrap font-mono text-muted-foreground wrap-anywhere max-sm:col-span-2">
                        {v.value ?? (
                          <span className="inline-flex items-center gap-2">
                            <LockKeyholeIcon
                              aria-hidden="true"
                              className="size-3.5"
                            />
                            <span aria-hidden="true">••••••••</span>
                            <span className="sr-only">Hidden value</span>
                          </span>
                        )}
                      </TableCell>
                      <TableCell>
                        <div className="flex gap-1">
                          <Badge variant="outline">Runtime</Badge>
                          {v.is_build_time && (
                            <Badge variant="secondary">Build</Badge>
                          )}
                        </div>
                      </TableCell>
                      <TableCell className="text-right">
                        <DropdownMenu>
                          <DropdownMenuTrigger
                            disabled={savingEnv}
                            render={
                              <Button
                                size="icon-sm"
                                variant="ghost"
                                aria-label={`Actions for ${v.key}`}
                                title="Variable actions"
                              />
                            }
                          >
                            <MoreHorizontalIcon />
                          </DropdownMenuTrigger>
                          <DropdownMenuContent align="end">
                            <DropdownMenuGroup>
                              <DropdownMenuItem onClick={() => openEnvEditor(v)}>
                                <PencilIcon />
                                Edit
                              </DropdownMenuItem>
                              <DropdownMenuItem
                                variant="destructive"
                                onClick={() => setEnvToDelete(v.key)}
                              >
                                <Trash2Icon />
                                Delete
                              </DropdownMenuItem>
                            </DropdownMenuGroup>
                          </DropdownMenuContent>
                        </DropdownMenu>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </div>
          ) : (
            (!canDetectEnv || (envSuggestions && !envSuggestions.error)) && (
              <Empty className="border">
                <EmptyHeader>
                  <EmptyTitle>No environment variables</EmptyTitle>
                  <EmptyDescription>Add a variable to configure this application.</EmptyDescription>
                </EmptyHeader>
              </Empty>
            )
          )}
        </TabsContent>

        {/* DOMAINS TAB */}
        <TabsContent value="domains" className="flex flex-col gap-4">
          <DomainBindingForm
            app={app}
            node={node}
            wildcardBase={wildcardBase}
            existingRoutes={routes}
            services={isCompose ? composeServices : undefined}
            servicePlaceholder={currentServices?.services?.length === 0 ? "No services available" : servicePlaceholder}
            onBound={addBoundRoute}
          />
          {isCompose && serviceError}

          {routes.length === 0 ? (
            <Empty className="border bg-card py-10">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <GlobeIcon />
                </EmptyMedia>
                <EmptyTitle>No routes bound yet</EmptyTitle>
                <EmptyDescription>
                  Expose this application using a custom domain, a direct LAN
                  port (no domain required), or Tailscale.
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <div className="border bg-card">
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Mode</TableHead>
                    <TableHead>URL / Target</TableHead>
                    {isCompose && <TableHead>Service</TableHead>}
                    <TableHead>TLS / Port</TableHead>
                    <TableHead>Status</TableHead>
                    <TableHead className="w-12" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {routes.map((r) => {
                    const mode = getRouteMode(r)
                    const badge = getRouteBadge(r)
                    const url = getRouteUrl(r, node)
                    const tailscaleOffline =
                      mode === "tailscale" &&
                      node?.metrics != null &&
                      !node.metrics.tailscale?.connected
                    return (
                      <TableRow key={r.id}>
                        <TableCell>
                          <Badge variant={badge.variant}>{badge.label}</Badge>
                        </TableCell>
                        <TableCell className="font-mono text-xs font-medium">
                          <div className="flex items-center gap-1.5">
                            {url.href ? (
                              <a
                                href={url.href}
                                target="_blank"
                                rel="noopener noreferrer"
                                className="inline-flex min-w-0 items-center gap-1.5 hover:underline"
                              >
                                <span className="truncate">{url.display}</span>
                                <ExternalLinkIcon className="size-3 shrink-0 text-muted-foreground" />
                              </a>
                            ) : (
                              <span>{url.display}</span>
                            )}
                            {url.href && (
                              <CopyUrlButton value={url.href} label="URL" />
                            )}
                          </div>
                        </TableCell>
                        {isCompose && (
                          <TableCell className="font-mono text-xs text-muted-foreground">
                            {r.compose_service
                              ? `${r.compose_service}:${r.target_port}`
                              : "—"}
                          </TableCell>
                        )}
                        <TableCell className="font-mono text-xs text-muted-foreground">
                          {mode === "local_port" ? (
                            <Badge variant="outline">
                              :{r.listen_port} → :{r.target_port}
                            </Badge>
                          ) : mode === "tailscale" ? (
                            <Badge variant="outline">
                              HTTPS :{r.listen_port ?? 443}
                            </Badge>
                          ) : (
                            <Badge variant="outline">
                              {r.auto_https ? "Auto-HTTPS" : "HTTP"}
                            </Badge>
                          )}
                        </TableCell>
                        <TableCell>
                          {mode === "domain" && r.host ? (
                            <DomainDnsStatus key={r.host} host={r.host} />
                          ) : mode === "tailscale" ? (
                            tailscaleOffline ? (
                              <StatusIndicator
                                status="degraded"
                                label="Tailscale offline"
                              />
                            ) : (
                              <StatusIndicator
                                status="active"
                                label={
                                  r.tailscale_funnel
                                    ? "Public Funnel"
                                    : "Tailnet only"
                                }
                              />
                            )
                          ) : (
                            <StatusIndicator status="active" label="Same LAN" />
                          )}
                        </TableCell>
                        <TableCell className="text-right">
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            onClick={() => removeRoute(r.id)}
                            aria-label={`Remove ${url.display}`}
                          >
                            <Trash2Icon />
                          </Button>
                        </TableCell>
                      </TableRow>
                    )
                  })}
                </TableBody>
              </Table>
            </div>
          )}
        </TabsContent>

        {/* TERMINAL TAB */}
        <TabsContent value="terminal" className="flex flex-col">
          <div className="flex flex-col border bg-card md:min-h-0 md:flex-1">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2.5">
              <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
                {isCompose && (
                  <Select
                    value={(termConnecting || termConnected ? terminalChoice : terminalService) || null}
                    onValueChange={(value) => {
                      setTerminalChoice(value ?? "")
                      setTermOutput([])
                      setTermInput("")
                    }}
                  >
                    <SelectTrigger
                      aria-label="Terminal service"
                      className="w-44 max-w-full"
                      disabled={termConnecting || termConnected || !runningServices.length}
                    >
                      <SelectValue placeholder={runningServices.length || !currentServices || currentServices.error ? servicePlaceholder : "Select service"} />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        {runningServices.map((service) => (
                          <SelectItem key={service.name} value={service.name}>{service.name}</SelectItem>
                        ))}
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                )}
                <StatusIndicator
                  status={termConnected ? "connected" : termConnecting ? "pending" : "offline"}
                  label={termConnected ? "Connected" : termConnecting ? "Connecting…" : "Disconnected"}
                />
                <span className="font-mono text-xs text-muted-foreground">/bin/sh</span>
              </div>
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
                  disabled={termConnecting || (isCompose && !terminalService)}
                >
                  <TerminalIcon data-icon="inline-start" />
                  Connect Shell
                </Button>
              )}
            </div>

            {isCompose && serviceError && <div className="px-3.5 pt-3.5">{serviceError}</div>}

            {termOutput.length > 0 ? (
              <ScrollArea className="h-80 overflow-hidden bg-background/40 p-3.5 font-mono text-xs leading-relaxed md:h-auto md:min-h-0 md:flex-1">
                <pre className="break-all whitespace-pre-wrap">{termOutput.join("\n")}</pre>
              </ScrollArea>
            ) : (
              <Empty className="min-h-56 flex-1 bg-background/40">
                <EmptyHeader>
                  <EmptyMedia variant="icon"><TerminalIcon /></EmptyMedia>
                  {isCompose && !currentServices ? (
                    <EmptyTitle role="status">Loading services…</EmptyTitle>
                  ) : isCompose && currentServices?.error ? (
                    <EmptyTitle>Shell unavailable</EmptyTitle>
                  ) : isCompose && !runningServices.length ? (
                    <>
                      <EmptyTitle>No running services</EmptyTitle>
                      <EmptyDescription>Deploy this application to open a shell.</EmptyDescription>
                    </>
                  ) : (
                    <EmptyTitle>{isCompose && !terminalService ? "Select a service to connect" : "Shell disconnected"}</EmptyTitle>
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
                  status={automaticWebhook || webhookConfigured ? "active" : "idle"}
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
                <Button size="sm" variant="outline" onClick={rotateWebhook}>
                  <WebhookIcon data-icon="inline-start" />
                  {webhookConfigured ? "Rotate Secret" : "Enable Webhook"}
                </Button>
              )}
            </div>
            {automaticWebhook && (
              <p className="text-xs text-muted-foreground">
                Pushes and merges into {app.git_branch ?? "main"} trigger a deployment.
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
                  <h3 id="pr-preview-heading" className="text-sm font-medium">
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
            <div className="grid items-start gap-4 p-4 md:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="preview-base">
                  Base domain
                </FieldLabel>
                <Input
                  id="preview-base"
                  aria-describedby="preview-domain-example"
                  placeholder="preview.example.com"
                  className="h-9 font-mono"
                  value={previewDomain}
                  onChange={(e) => setPreviewDomain(e.target.value)}
                />
              </Field>
              <Field id="preview-domain-example">
                <span className="text-xs leading-snug font-medium text-muted-foreground">
                  Example for PR #42
                </span>
                <code className="flex min-h-9 items-center border border-transparent bg-muted/40 px-2.5 py-2 text-xs wrap-anywhere">
                  {previewExample}
                </code>
              </Field>
            </div>
            <div className="flex justify-end border-t bg-muted/20 px-4 py-2.5">
              <Button type="submit" size="sm">
                Save preview settings
              </Button>
            </div>
          </form>

          {previews.length === 0 ? (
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
                        {p.domain}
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
      </Tabs>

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
        <DialogContent initialFocus={envEditor === "edit" ? envEditorValueRef : undefined}>
          <DialogHeader>
            <DialogTitle>{envEditor === "edit" ? "Edit variable" : "Add variable"}</DialogTitle>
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
                  aria-describedby={duplicateEnvKey ? "env-key-error" : undefined}
                  value={envKey}
                  onChange={(event) => setEnvKey(event.target.value)}
                />
                {duplicateEnvKey && (
                  <FieldError id="env-key-error">This key already exists. Edit its row to update it.</FieldError>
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
                  placeholder={envEditor === "edit" && envSecret ? "Enter a new value" : undefined}
                  className="font-mono"
                  value={envValue}
                  onChange={(event) => setEnvValue(event.target.value)}
                />
              </Field>
              <Field orientation="horizontal">
                <Switch id="env-secret" checked={envSecret} onCheckedChange={setEnvSecret} />
                <FieldLabel htmlFor="env-secret">Secret</FieldLabel>
              </Field>
              <Field orientation="horizontal">
                <Switch id="env-build" checked={envBuildTime} onCheckedChange={setEnvBuildTime} />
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
              <code>{envToDelete}</code> will be removed from future deployments.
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
              {savingEnv ? "Deleting…" : "Delete variable"}
            </Button>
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
          <AlertDialogFooter>
            <AlertDialogCancel size="sm" disabled={deleting}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              size="sm"
              variant="destructive"
              disabled={deleting}
              onClick={() => void handleDeleteApp()}
            >
              {deleting ? "Deleting..." : "Delete Application"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
