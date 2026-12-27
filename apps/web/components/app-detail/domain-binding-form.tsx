"use client"

import * as React from "react"
import {
  AlertTriangleIcon,
  ChevronDownIcon,
  CopyIcon,
  ExternalLinkIcon,
  GlobeIcon,
  InfoIcon,
  LockKeyholeIcon,
  NetworkIcon,
  PlusIcon,
  ShieldIcon,
  WifiIcon,
} from "lucide-react"

import {
  FUNNEL_ACL_SNIPPET,
  FUNNEL_PORTS,
  LAN_PORT_SUGGESTIONS,
  TAILNET_QUICK_PORTS,
  getRouteMode,
  getRouteUrl,
  normalizeRoutePath,
  type ComposeService,
} from "@/components/app-detail/app-helpers"
import { SelectLoadingLabel } from "@/components/loading-states"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
  InputGroupText,
} from "@/components/ui/input-group"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Separator } from "@/components/ui/separator"
import { Spinner } from "@/components/ui/spinner"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { toast } from "@/components/ui/toast"
import type {
  ApplicationRecord,
  NodeRouteItem,
  RouteExposureMode,
  RouteRecord,
  TailscaleProtocol,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

export function DomainBindingForm({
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
  const [advancedOpen, setAdvancedOpen] = React.useState(false)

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
    const allRoutes = [...existingRoutes, ...nodeRoutes]
    for (const r of allRoutes) {
      const mode = "exposure_mode" in r ? r.exposure_mode : getRouteMode(r)
      if (mode === "local_port" && r.listen_port) {
        used.add(r.listen_port)
      }
    }
    return used
  }, [existingRoutes, nodeRoutes])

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

  const trimmedDomainHost = routeHost.trim().toLowerCase()
  const previewProtocol = routeAutoHttps ? "https://" : "http://"
  const previewHost = trimmedDomainHost
    ? subdomainMode
      ? `${trimmedDomainHost}.${wildcardBase}`
      : trimmedDomainHost
    : subdomainMode
      ? `${app.slug}.${wildcardBase}`
      : "app.example.com"
  const livePreviewUrl = `${previewProtocol}${previewHost}${normalizeRoutePath(routePath)}`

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
      className="@container flex flex-col gap-5"
    >
      <Tabs
        value={exposureMode}
        onValueChange={(next) => {
          if (typeof next === "string") {
            selectExposureMode(next as RouteExposureMode)
          }
        }}
      >
        <TabsList
          aria-label="Exposure mode"
          className="grid w-full grid-cols-2 group-data-horizontal/tabs:h-auto sm:grid-cols-4"
        >
          <TabsTrigger
            value="domain"
            disabled={savingRoute}
            className="min-h-8"
          >
            <GlobeIcon />
            Domain
          </TabsTrigger>
          <TabsTrigger
            value="local_port"
            disabled={savingRoute}
            className="min-h-8"
          >
            <NetworkIcon />
            LAN Port
          </TabsTrigger>
          <TabsTrigger
            value="local_domain"
            disabled={savingRoute}
            className="min-h-8"
          >
            <WifiIcon />
            Local Host
          </TabsTrigger>
          <TabsTrigger
            value="tailscale"
            disabled={savingRoute}
            className="min-h-8"
          >
            <ShieldIcon />
            Tailscale
          </TabsTrigger>
        </TabsList>
      </Tabs>

      {exposureMode === "domain" && (
        <FieldGroup>
          <Field className="min-w-0">
            <div className="flex items-center justify-between gap-2">
              <FieldLabel htmlFor={hostId}>
                {subdomainMode ? "Subdomain" : "Domain"}
              </FieldLabel>
              {wildcardBase && (
                <Tabs
                  value={subdomainMode ? "subdomain" : "custom"}
                  onValueChange={(next) => {
                    if (typeof next !== "string") return
                    const wantCustom = next === "custom"
                    if (wantCustom === useCustomDomain) return
                    setUseCustomDomain(wantCustom)
                    setRouteHost("")
                  }}
                >
                  <TabsList
                    aria-label="Domain type"
                    className="p-0.5 group-data-horizontal/tabs:h-7"
                  >
                    <TabsTrigger
                      value="subdomain"
                      disabled={savingRoute}
                      className="px-2 text-xs"
                    >
                      Subdomain
                    </TabsTrigger>
                    <TabsTrigger
                      value="custom"
                      disabled={savingRoute}
                      className="px-2 text-xs"
                    >
                      Custom
                    </TabsTrigger>
                  </TabsList>
                </Tabs>
              )}
            </div>
            <InputGroup>
              <InputGroupAddon align="inline-start" className="gap-1.5 pr-1">
                <Select
                  value={routeAutoHttps ? "https" : "http"}
                  items={{ https: "https://", http: "http://" }}
                  onValueChange={(value) =>
                    setRouteAutoHttps(value === "https")
                  }
                  disabled={savingRoute}
                >
                  <SelectTrigger
                    aria-label="Protocol"
                    className="h-7 w-auto gap-1 border-0 bg-transparent px-1.5 font-mono text-xs text-muted-foreground shadow-none focus-visible:ring-0 dark:bg-transparent"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent align="start" alignItemWithTrigger={false}>
                    <SelectGroup>
                      <SelectItem value="https">https://</SelectItem>
                      <SelectItem value="http">http://</SelectItem>
                    </SelectGroup>
                  </SelectContent>
                </Select>
                <Separator orientation="vertical" className="h-4" />
              </InputGroupAddon>
              <InputGroupInput
                id={hostId}
                required
                disabled={savingRoute}
                placeholder={subdomainMode ? app.slug : "app.example.com"}
                className="font-mono"
                value={routeHost}
                onChange={(e) => setRouteHost(e.target.value)}
              />
              {subdomainMode && (
                <InputGroupAddon align="inline-end">
                  <InputGroupText className="font-mono text-xs whitespace-nowrap">
                    .{wildcardBase}
                  </InputGroupText>
                </InputGroupAddon>
              )}
            </InputGroup>
            <FieldDescription className="flex min-w-0 items-center gap-1.5 text-xs">
              <span className="shrink-0">Preview:</span>
              <span
                className={cn(
                  "truncate font-mono",
                  trimmedDomainHost
                    ? "text-foreground"
                    : "text-muted-foreground"
                )}
              >
                {livePreviewUrl}
              </span>
            </FieldDescription>
          </Field>

          {services ? (
            <div className="grid grid-cols-1 items-start gap-3 sm:grid-cols-[minmax(0,1fr)_7rem_7rem]">
              {composeServiceFields}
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
          ) : (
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
        </FieldGroup>
      )}

      {exposureMode === "local_port" && (
        <FieldGroup>
          <div
            className={
              services
                ? "grid grid-cols-1 items-start gap-3 sm:grid-cols-[9rem_minmax(0,1fr)_7rem]"
                : "grid grid-cols-1 items-start gap-3 sm:grid-cols-2"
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
                    size="sm"
                    variant={active ? "secondary" : "outline"}
                    aria-pressed={active}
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
        </FieldGroup>
      )}

      {exposureMode === "local_domain" && (
        <FieldGroup>
          <div className="grid grid-cols-1 items-start gap-3 sm:grid-cols-[minmax(0,1fr)_9rem]">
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
                size="sm"
                variant={
                  routeHost.trim().toLowerCase() === nipIoSuggestion
                    ? "secondary"
                    : "outline"
                }
                aria-pressed={
                  routeHost.trim().toLowerCase() === nipIoSuggestion
                }
                disabled={savingRoute}
                onClick={() => setRouteHost(nipIoSuggestion)}
              >
                <span>nip.io</span>
                <span className="font-mono opacity-75">{nipIoSuggestion}</span>
              </Button>
            )}
            <Button
              type="button"
              size="sm"
              variant={
                routeHost.trim().toLowerCase() === localSuggestion
                  ? "secondary"
                  : "outline"
              }
              aria-pressed={routeHost.trim().toLowerCase() === localSuggestion}
              disabled={savingRoute}
              onClick={() => setRouteHost(localSuggestion)}
            >
              <span>mDNS</span>
              <span className="font-mono opacity-75">{localSuggestion}</span>
            </Button>
          </div>
        </FieldGroup>
      )}

      {exposureMode === "tailscale" && (
        <div className="flex flex-col gap-3">
          {tailscale?.connected ? (
            <Alert>
              <ShieldIcon />
              <AlertTitle className="flex flex-wrap items-center justify-between gap-2">
                <span>Tailscale connected</span>
                {tailscale.tailscale_ip && (
                  <span className="font-mono text-xs font-normal text-muted-foreground">
                    {tailscale.tailscale_ip}
                  </span>
                )}
              </AlertTitle>
              {tailscaleDns && (
                <AlertDescription className="font-mono text-xs">
                  {tailscaleDns}
                </AlertDescription>
              )}
            </Alert>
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
                    <ExternalLinkIcon className="size-3.5" />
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
                  <ExternalLinkIcon className="size-3.5" />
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
                  <div className="flex items-start gap-2 rounded-md border bg-muted p-2.5">
                    <pre className="min-w-0 flex-1 overflow-x-auto font-mono text-xs">
                      {FUNNEL_ACL_SNIPPET}
                    </pre>
                    <Button
                      type="button"
                      size="sm"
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

          <Field>
            <FieldLabel>Access scope</FieldLabel>
            <Tabs
              value={tailscaleFunnel ? "funnel" : "private"}
              onValueChange={(next) => {
                if (typeof next === "string") {
                  selectTailscaleScope(next === "funnel")
                }
              }}
            >
              <TabsList
                aria-label="Tailscale access scope"
                className="grid w-full grid-cols-1 group-data-horizontal/tabs:h-auto sm:grid-cols-2"
              >
                <TabsTrigger
                  value="private"
                  disabled={savingRoute}
                  className="min-h-8"
                >
                  <LockKeyholeIcon />
                  Tailnet Private
                </TabsTrigger>
                <TabsTrigger
                  value="funnel"
                  disabled={savingRoute}
                  className="min-h-8"
                >
                  <GlobeIcon />
                  Public Funnel
                </TabsTrigger>
              </TabsList>
            </Tabs>
          </Field>

          {tailscaleFunnel ? (
            <Field className="min-w-0">
              <FieldLabel>
                Funnel {tailscaleProtocol === "tcp" ? "TCP" : "HTTPS"} port
              </FieldLabel>
              <Tabs
                value={String(effectiveTailscalePort)}
                onValueChange={(next) => {
                  if (typeof next === "string") setListenPort(next)
                }}
              >
                <TabsList
                  aria-label="Tailscale Funnel port"
                  className="grid w-full grid-cols-3"
                >
                  {FUNNEL_PORTS.map((port) => (
                    <TabsTrigger
                      key={port}
                      value={String(port)}
                      disabled={savingRoute}
                      className="font-mono"
                    >
                      :{port}
                    </TabsTrigger>
                  ))}
                </TabsList>
              </Tabs>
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

          <Collapsible
            open={advancedOpen}
            onOpenChange={setAdvancedOpen}
            className="rounded-lg border px-3 py-2"
          >
            <CollapsibleTrigger
              render={
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="w-full justify-between px-1 text-muted-foreground"
                />
              }
            >
              <span>Advanced options (protocol, path, ports)</span>
              <ChevronDownIcon
                className={cn(
                  "transition-transform",
                  advancedOpen && "rotate-180"
                )}
              />
            </CollapsibleTrigger>
            <CollapsibleContent className="flex flex-col gap-3 pt-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-xs font-medium text-muted-foreground">
                  Protocol
                </span>
                <Tabs
                  value={tailscaleProtocol}
                  onValueChange={(next) => {
                    if (typeof next !== "string") return
                    const picked = next as TailscaleProtocol
                    setTailscaleProtocol(picked)
                    if (picked === "tcp") setRoutePath("/")
                  }}
                >
                  <TabsList
                    aria-label="Tailscale protocol"
                    className="p-0.5 group-data-horizontal/tabs:h-8"
                  >
                    <TabsTrigger value="https" disabled={savingRoute}>
                      HTTPS
                    </TabsTrigger>
                    <TabsTrigger value="tcp" disabled={savingRoute}>
                      TCP
                    </TabsTrigger>
                  </TabsList>
                </Tabs>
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
                <div className="flex flex-wrap items-center gap-1.5 text-xs">
                  <span className="text-muted-foreground">Common ports:</span>
                  {TAILNET_QUICK_PORTS.map((port) => {
                    const selected = effectiveTailscalePort === port
                    return (
                      <Button
                        key={port}
                        type="button"
                        size="sm"
                        variant={selected ? "secondary" : "outline"}
                        aria-pressed={selected}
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
                    <Badge key={item.id} variant="outline" className="font-mono">
                      :{item.port}
                      {item.protocol === "tcp" ? " TCP" : item.path}{" "}
                      ({item.funnel ? "Funnel" : "Private"})
                    </Badge>
                  ))}
                </div>
              )}
            </CollapsibleContent>
          </Collapsible>
        </div>
      )}

      {services &&
        exposureMode !== "domain" &&
        exposureMode !== "local_port" && (
          <div className="grid grid-cols-1 items-start gap-3 sm:grid-cols-[minmax(0,1fr)_8rem]">
            {composeServiceFields}
          </div>
        )}

      <Separator />

      <div className="flex items-center justify-end gap-2">
        {onCancel && (
          <Button
            type="button"
            variant="outline"
            disabled={savingRoute}
            onClick={onCancel}
          >
            Cancel
          </Button>
        )}
        <Button type="submit" disabled={!canBindDomain}>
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
