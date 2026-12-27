"use client"

import * as React from "react"
import { Accordion } from "@base-ui/react/accordion"
import hljs from "highlight.js/lib/core"
import bash from "highlight.js/lib/languages/bash"
import dockerfile from "highlight.js/lib/languages/dockerfile"
import yaml from "highlight.js/lib/languages/yaml"
import {
  CheckIcon,
  ChevronDownIcon,
  CopyIcon,
  FileCodeIcon,
  GitBranchIcon,
  RefreshCwIcon,
} from "lucide-react"

import { ApplicationMetrics } from "@/components/application-metrics"
import { ContainerLogsConsole } from "@/components/container-logs-console"
import { LogLinesSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { useLiveInvalidation } from "@/components/live-events"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardTitle } from "@/components/ui/card"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { toast } from "@/components/ui/toast"
import type { RouteExposureMode, RouteRecord } from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"

hljs.registerLanguage("bash", bash)
hljs.registerLanguage("dockerfile", dockerfile)
hljs.registerLanguage("yaml", yaml)

export type ComposeService = {
  name: string
  container_id: string | null
  ports: number[]
}

export const FUNNEL_PORTS = [443, 8443, 10000] as const
export const TAILNET_QUICK_PORTS = [443, 8443] as const
export const LAN_PORT_SUGGESTIONS = [
  8081, 8082, 3001, 9000, 8083, 8084, 3002, 9001,
] as const

export const FUNNEL_ACL_SNIPPET = `{
  "nodeAttrs": [
    {
      "target": ["autogroup:member"],
      "attr": ["funnel"]
    }
  ]
}`

export function formatShortTime(iso: string): string {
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

export async function copyValue(
  value: string,
  label: string
): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(value)
    toast.add({ type: "success", title: `${label} copied` })
    return true
  } catch {
    toast.add({ type: "error", title: "Could not copy to clipboard" })
    return false
  }
}

const DNS_STATUS = {
  checking: { status: "healthchecking", label: "Checking" },
  resolved: { status: "active", label: "Resolves" },
  missing: { status: "degraded", label: "No A/AAAA record" },
  unavailable: { status: "error", label: "Check unavailable" },
}

export function DomainDnsStatus({ host }: { host: string }) {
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

  useLiveInvalidation(
    ["routes"],
    () => setAttempt((prev) => prev + 1),
    { fallbackIntervalMs: 60_000 }
  )

  return (
    <div className="flex items-center gap-1.5">
      <span aria-live="polite">
        <StatusIndicator {...DNS_STATUS[status]} />
      </span>
      <Button
        type="button"
        size="icon-sm"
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

export function CopyUrlButton({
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
            size="icon-sm"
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

export function DockerPreview({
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
      } catch (err) {
        if (!controller.signal.aborted) {
          setResult({
            error:
              err instanceof Error
                ? err.message
                : "Could not load the build file.",
          })
        }
      }
    }

    void load()
    return () => controller.abort()
  }, [appId, attempt])

  return (
    <Card className="min-w-0 gap-0 py-0 md:min-h-0 md:flex-1">
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-3 border-b px-4 py-2.5">
        <div className="flex min-w-0 flex-wrap items-center gap-2.5">
          <CardTitle className="inline-flex shrink-0 items-center gap-1.5 text-sm whitespace-nowrap">
            <FileCodeIcon
              aria-hidden="true"
              className="size-4 text-muted-foreground"
            />
            Docker Preview
          </CardTitle>
          {file && (
            <span className="font-mono text-xs break-all text-muted-foreground">
              {file.path}
            </span>
          )}
        </div>
        <div className="flex items-center gap-3">
          {file?.git_ref && (
            <span className="flex items-center gap-1.5 font-mono text-xs break-all text-muted-foreground">
              <GitBranchIcon aria-hidden="true" className="size-3.5 shrink-0" />
              {file.git_ref}
            </span>
          )}
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  size="icon-sm"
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
      <CardContent className="h-96 overflow-auto p-4 font-mono text-xs leading-relaxed md:h-auto md:min-h-0 md:flex-1">
        {file ? (
          <pre tabIndex={0} aria-label={file.path} className="w-max min-w-full">
            <code
              className="docker-preview-code"
              dangerouslySetInnerHTML={{ __html: highlighted }}
            />
          </pre>
        ) : error ? (
          <div className="flex flex-col items-start gap-2 font-sans">
            <p role="status" className="text-sm text-muted-foreground">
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
      </CardContent>
    </Card>
  )
}

export function ComposeRuntimeLogs({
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
      className="flex flex-col gap-3 md:min-h-0 md:flex-1"
    >
      {services.map((service) => (
        <Accordion.Item
          key={service.name}
          value={service.name}
          disabled={!service.container_id}
          className="flex shrink-0 flex-col overflow-hidden rounded-xl border bg-card md:data-open:min-h-44 md:data-open:flex-1"
        >
          <Accordion.Header className="shrink-0">
            <Accordion.Trigger className="group flex w-full items-center gap-2 px-4 py-3 text-left font-mono text-xs focus-visible:outline-2 focus-visible:-outline-offset-2 enabled:cursor-pointer enabled:hover:bg-muted/50">
              <ChevronDownIcon
                aria-hidden="true"
                className="size-4 shrink-0 -rotate-90 text-muted-foreground transition-transform group-aria-expanded:rotate-0"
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

export function ComposeMetrics({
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
      className="flex flex-col gap-3"
    >
      {services.map((service) => (
        <Accordion.Item
          key={service.name}
          value={service.name}
          disabled={!service.container_id}
          className="flex shrink-0 flex-col overflow-hidden rounded-xl border bg-card"
        >
          <Accordion.Header className="shrink-0">
            <Accordion.Trigger className="group flex w-full items-center gap-2 px-4 py-3 text-left font-mono text-xs focus-visible:outline-2 focus-visible:-outline-offset-2 enabled:cursor-pointer enabled:hover:bg-muted/50">
              <ChevronDownIcon
                aria-hidden="true"
                className="size-4 shrink-0 -rotate-90 text-muted-foreground transition-transform group-aria-expanded:rotate-0"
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
              <div className="flex min-w-0 flex-col gap-3 p-4">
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

export function getRouteMode(
  route: Pick<RouteRecord, "exposure_mode">
): RouteExposureMode {
  return route.exposure_mode ?? "domain"
}

export function normalizeRoutePath(path: string): string {
  const trimmed = path.trim()
  if (!trimmed || trimmed === "/") return "/"
  return trimmed.startsWith("/") ? trimmed : `/${trimmed}`
}

export function getRouteBadge(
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

export function getRouteUrl(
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
