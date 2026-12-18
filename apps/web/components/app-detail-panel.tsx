"use client"

import * as React from "react"
import {
  CopyIcon,
  EyeIcon,
  EyeOffIcon,
  GitPullRequestIcon,
  GlobeIcon,
  HistoryIcon,
  KeyRoundIcon,
  PlayIcon,
  PlusIcon,
  RotateCcwIcon,
  SquareIcon,
  TerminalIcon,
  Trash2Icon,
  WebhookIcon,
} from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { ScrollArea } from "@/components/ui/scroll-area"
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
import type {
  ApplicationRecord,
  ContainerActionResponse,
  DeploymentLogRecord,
  DeploymentRecord,
  EnvVarPublic,
  PreDeployDiffResponse,
  PreviewDeploymentRecord,
  RotateWebhookResponse,
  RouteRecord,
  TerminalTicketResponse,
} from "@/lib/api-types"
import { cn } from "@/lib/utils"

function deploymentBadgeVariant(
  status: DeploymentRecord["status"]
): "default" | "secondary" | "destructive" | "outline" {
  if (status === "running") return "default"
  if (status === "failed") return "destructive"
  if (status === "queued" || status === "rolled_back") return "secondary"
  return "outline"
}

export function AppDetailPanel({
  app,
  onAppDeleted,
}: {
  app: ApplicationRecord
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
  const [actionNotice, setActionNotice] = React.useState<string | null>(null)
  const [error, setError] = React.useState<string | null>(null)
  const [deploying, setDeploying] = React.useState(false)

  // Env form state
  const [envKey, setEnvKey] = React.useState("")
  const [envValue, setEnvValue] = React.useState("")
  const [envBuildTime, setEnvBuildTime] = React.useState(false)
  const [envSecret, setEnvSecret] = React.useState(true)

  // Route form state
  const [routeHost, setRouteHost] = React.useState("")
  const [routePath, setRoutePath] = React.useState("/")
  const [routeAutoHttps, setRouteAutoHttps] = React.useState(true)

  // PR preview settings state
  const [prEnabled, setPrEnabled] = React.useState(app.pr_previews_enabled)
  const [previewDomain, setPreviewDomain] = React.useState(
    app.preview_base_domain ?? ""
  )

  // Interactive Web Terminal state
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
      if (active) await loadAppData()
    })()
    return () => {
      active = false
    }
  }, [loadAppData])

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

  async function triggerDeploy() {
    setDeploying(true)
    setError(null)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}/deploy`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({}),
      })
      const data = await res.json()
      if (!res.ok) {
        setError(data.error ?? "Failed to trigger deployment")
        return
      }
      const created = data as DeploymentRecord
      setDeployments((prev) => [created, ...prev])
      setSelectedDepId(created.id)
    } finally {
      setDeploying(false)
    }
  }

  async function triggerRollback(targetDepId: string) {
    setError(null)
    setActionNotice(null)
    const res = await fetch(
      `/api/upberth/applications/${app.id}/deployments/${targetDepId}/rollback`,
      { method: "POST" }
    )
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? "Rollback failed")
      return
    }
    const created = data as DeploymentRecord
    setDeployments((prev) => [created, ...prev])
    setSelectedDepId(created.id)
    setActionNotice(
      `Rollback dispatched from release ${targetDepId.slice(0, 8)}`
    )
  }

  async function runContainerAction(action: "restart" | "stop" | "start" | "inspect") {
    setError(null)
    setActionNotice(null)
    const res = await fetch(
      `/api/upberth/applications/${app.id}/container/${action}`,
      { method: "POST" }
    )
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? `Container ${action} failed`)
      return
    }
    const result = data as ContainerActionResponse
    if (result.success) {
      setActionNotice(result.output)
    } else {
      setError(result.error ?? `Container ${action} returned an error`)
    }
  }

  async function connectTerminal() {
    setError(null)
    const res = await fetch(
      `/api/upberth/applications/${app.id}/terminal/ticket`,
      { method: "POST" }
    )
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? "Unable to mint terminal ticket")
      return
    }
    const ticket = data as TerminalTicketResponse
    termWsRef.current?.close()
    const ws = new WebSocket(ticket.ws_url)
    termWsRef.current = ws
    setTermOutput([
      `Connecting to container ${ticket.container_name} (/bin/sh)...`,
    ])
    ws.onopen = () => setTermConnected(true)
    ws.onmessage = (ev) => {
      setTermOutput((prev) => [...prev, String(ev.data)])
    }
    ws.onclose = () => {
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

  async function saveEnv(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
    const res = await fetch(`/api/upberth/applications/${app.id}/env`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        key: envKey.trim(),
        value: envValue,
        is_build_time: envBuildTime,
        is_secret: envSecret,
      }),
    })
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? "Failed to save env variable")
      return
    }
    setEnvKey("")
    setEnvValue("")
    await loadAppData()
  }

  async function removeEnv(key: string) {
    await fetch(
      `/api/upberth/applications/${app.id}/env/${encodeURIComponent(key)}`,
      { method: "DELETE" }
    )
    await loadAppData()
  }

  async function addRoute(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
    const res = await fetch(`/api/upberth/applications/${app.id}/routes`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        host: routeHost.trim(),
        path_prefix: routePath.trim() || "/",
        auto_https: routeAutoHttps,
      }),
    })
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? "Failed to bind domain")
      return
    }
    setRouteHost("")
    setRoutePath("/")
    await loadAppData()
  }

  async function removeRoute(routeId: string) {
    await fetch(`/api/upberth/applications/${app.id}/routes/${routeId}`, {
      method: "DELETE",
    })
    await loadAppData()
  }

  async function savePreviewSettings(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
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
      setError(data.error ?? "Failed to update PR preview settings")
      return
    }
    setActionNotice("PR preview settings saved.")
    await loadAppData()
  }

  async function rotateWebhook() {
    setError(null)
    const res = await fetch(
      `/api/upberth/applications/${app.id}/webhook-secret`,
      { method: "POST" }
    )
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? "Failed to generate webhook secret")
      return
    }
    setWebhookInfo(data as RotateWebhookResponse)
  }

  async function handleDeleteApp() {
    const res = await fetch(`/api/upberth/applications/${app.id}`, {
      method: "DELETE",
    })
    if (res.ok) onAppDeleted(app.id)
  }

  return (
    <Card>
      <CardHeader>
        <div className="flex flex-wrap items-center gap-2">
          <CardTitle>{app.name}</CardTitle>
          <Badge variant="outline">{app.build_strategy}</Badge>
          <Badge variant="secondary">:{app.container_port}</Badge>
        </div>
        <CardDescription>
          {app.git_repository
            ? `${app.git_repository} (${app.git_branch ?? "main"})`
            : (app.image ?? "No source configured")}
        </CardDescription>
        <CardAction className="flex flex-wrap items-center gap-1.5">
          <Button size="sm" onClick={triggerDeploy} disabled={deploying}>
            <PlayIcon data-icon="inline-start" />
            {deploying ? "Deploying..." : "Deploy"}
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => runContainerAction("restart")}
          >
            <RotateCcwIcon data-icon="inline-start" />
            Restart
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => runContainerAction("stop")}
          >
            <SquareIcon data-icon="inline-start" />
            Stop
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={handleDeleteApp}
            aria-label="Delete application"
          >
            <Trash2Icon />
          </Button>
        </CardAction>
      </CardHeader>

      <CardContent className="flex flex-col gap-4">
        {error && (
          <Alert variant="destructive">
            <AlertTitle>Action failed</AlertTitle>
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}

        {actionNotice && (
          <Alert>
            <AlertTitle>Result</AlertTitle>
            <AlertDescription className="font-mono text-xs break-all">
              {actionNotice}
            </AlertDescription>
          </Alert>
        )}

        {diff && diff.has_changes && (
          <div className="flex flex-col gap-2 border p-3">
            <div className="flex items-center justify-between gap-2">
              <span className="font-heading text-xs font-medium">
                Pre-Deploy Diff vs Active Release
              </span>
              <Badge variant="outline">
                {diff.changed_fields.length} config ·{" "}
                +{diff.added_env_keys.length} / -{diff.removed_env_keys.length}{" "}
                env
              </Badge>
            </div>
            <div className="flex flex-wrap gap-1.5 font-mono text-xs">
              {diff.changed_fields.map((f) => (
                <Badge key={f.field} variant="secondary">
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
        )}

        <Tabs defaultValue="deployments">
          <TabsList className="flex-wrap">
            <TabsTrigger value="deployments">
              <TerminalIcon data-icon="inline-start" />
              Deployments
            </TabsTrigger>
            <TabsTrigger value="env">
              <KeyRoundIcon data-icon="inline-start" />
              Env ({envVars.length})
            </TabsTrigger>
            <TabsTrigger value="domains">
              <GlobeIcon data-icon="inline-start" />
              Domains ({routes.length})
            </TabsTrigger>
            <TabsTrigger value="terminal">
              <TerminalIcon data-icon="inline-start" />
              Web Terminal
            </TabsTrigger>
            <TabsTrigger value="previews">
              <GitPullRequestIcon data-icon="inline-start" />
              PR Previews ({previews.length})
            </TabsTrigger>
          </TabsList>

          <TabsContent value="deployments" className="flex flex-col gap-4 pt-3">
            <div className="flex flex-wrap items-center justify-between gap-2 border p-3">
              <div className="flex flex-col gap-0.5">
                <span className="text-xs font-medium">
                  GitHub Webhook (Push &amp; PR Previews)
                </span>
                <span className="text-xs text-muted-foreground">
                  {app.has_webhook_secret || webhookInfo
                    ? "Signed HMAC-SHA256 webhook enabled."
                    : "Generate a signing secret to connect GitHub webhooks."}
                </span>
              </div>
              <Button size="sm" variant="outline" onClick={rotateWebhook}>
                <WebhookIcon data-icon="inline-start" />
                {app.has_webhook_secret || webhookInfo
                  ? "Rotate Secret"
                  : "Enable Webhook"}
              </Button>
            </div>

            {webhookInfo && (
              <Alert>
                <WebhookIcon />
                <AlertTitle>Webhook credentials (shown once)</AlertTitle>
                <AlertDescription className="flex flex-col gap-2 pt-1">
                  <div className="flex items-center justify-between gap-2 font-mono text-xs">
                    <span className="truncate">{webhookInfo.webhook_url}</span>
                    <Button
                      size="xs"
                      variant="outline"
                      onClick={() =>
                        navigator.clipboard.writeText(webhookInfo.webhook_url)
                      }
                    >
                      <CopyIcon data-icon="inline-start" />
                      URL
                    </Button>
                  </div>
                  <div className="flex items-center justify-between gap-2 font-mono text-xs">
                    <span className="truncate">{webhookInfo.secret}</span>
                    <Button
                      size="xs"
                      variant="outline"
                      onClick={() =>
                        navigator.clipboard.writeText(webhookInfo.secret)
                      }
                    >
                      <CopyIcon data-icon="inline-start" />
                      Secret
                    </Button>
                  </div>
                </AlertDescription>
              </Alert>
            )}

            {deployments.length === 0 ? (
              <Empty className="border">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <TerminalIcon />
                  </EmptyMedia>
                  <EmptyTitle>No deployments yet</EmptyTitle>
                  <EmptyDescription>
                    Click Deploy to dispatch a blue/green build and stream live
                    logs.
                  </EmptyDescription>
                </EmptyHeader>
              </Empty>
            ) : (
              <div className="grid gap-4 lg:grid-cols-5">
                <div className="lg:col-span-2">
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>Release</TableHead>
                        <TableHead>Status</TableHead>
                        <TableHead className="w-16" />
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {deployments.map((dep) => (
                        <TableRow
                          key={dep.id}
                          onClick={() => setSelectedDepId(dep.id)}
                          className={cn(
                            "cursor-pointer",
                            selectedDepId === dep.id && "bg-muted"
                          )}
                        >
                          <TableCell className="font-mono text-xs">
                            <div className="flex flex-col">
                              <span>{dep.id.slice(0, 8)}</span>
                              {dep.rollback_from_id && (
                                <span className="text-muted-foreground">
                                  rollback
                                </span>
                              )}
                              {dep.preview_pr_number && (
                                <span className="text-muted-foreground">
                                  PR #{dep.preview_pr_number}
                                </span>
                              )}
                            </div>
                          </TableCell>
                          <TableCell>
                            <Badge variant={deploymentBadgeVariant(dep.status)}>
                              {dep.status}
                            </Badge>
                          </TableCell>
                          <TableCell>
                            {dep.image_tag &&
                              !dep.image_tag.startsWith("compose:") && (
                                <Button
                                  size="xs"
                                  variant="ghost"
                                  onClick={(ev) => {
                                    ev.stopPropagation()
                                    void triggerRollback(dep.id)
                                  }}
                                  title="Rollback to this image"
                                >
                                  <HistoryIcon />
                                </Button>
                              )}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </div>

                <div className="flex flex-col gap-2 border p-3 lg:col-span-3">
                  <div className="flex items-center justify-between">
                    <span className="font-heading text-xs font-medium">
                      Live Build &amp; Deploy Logs
                    </span>
                    <Badge variant="outline">
                      SSE {selectedDepId ? selectedDepId.slice(0, 8) : ""}
                    </Badge>
                  </div>
                  <ScrollArea className="h-64 bg-muted/40 p-2 font-mono text-xs">
                    {logs.length === 0 ? (
                      <div className="text-muted-foreground">
                        Waiting for log events...
                      </div>
                    ) : (
                      <div className="flex flex-col gap-1">
                        {logs.map((entry) => (
                          <div
                            key={`${entry.sequence}-${entry.timestamp}`}
                            className={cn(
                              "break-all whitespace-pre-wrap",
                              entry.stream === "stderr" && "text-destructive",
                              entry.stream === "system" &&
                                "text-muted-foreground"
                            )}
                          >
                            {entry.line}
                          </div>
                        ))}
                      </div>
                    )}
                  </ScrollArea>
                </div>
              </div>
            )}
          </TabsContent>

          <TabsContent value="env" className="flex flex-col gap-4 pt-3">
            <form onSubmit={saveEnv} className="flex flex-col gap-3 border p-3">
              <FieldGroup className="grid gap-3 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="env-key">Key</FieldLabel>
                  <Input
                    id="env-key"
                    required
                    placeholder="DATABASE_URL"
                    className="font-mono"
                    value={envKey}
                    onChange={(e) => setEnvKey(e.target.value)}
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="env-val">Value (AES-256-GCM)</FieldLabel>
                  <Input
                    id="env-val"
                    required
                    type={envSecret ? "password" : "text"}
                    placeholder="postgres://..."
                    className="font-mono"
                    value={envValue}
                    onChange={(e) => setEnvValue(e.target.value)}
                  />
                </Field>
              </FieldGroup>

              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-4">
                  <label className="flex items-center gap-2 text-xs">
                    <Switch
                      checked={envSecret}
                      onCheckedChange={setEnvSecret}
                    />
                    Secret
                  </label>
                  <label className="flex items-center gap-2 text-xs">
                    <Switch
                      checked={envBuildTime}
                      onCheckedChange={setEnvBuildTime}
                    />
                    Build-time arg
                  </label>
                </div>
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    onClick={() => setRevealSecrets((v) => !v)}
                  >
                    {revealSecrets ? (
                      <EyeOffIcon data-icon="inline-start" />
                    ) : (
                      <EyeIcon data-icon="inline-start" />
                    )}
                    {revealSecrets ? "Hide Secrets" : "Reveal Secrets"}
                  </Button>
                  <Button type="submit" size="sm">
                    <PlusIcon data-icon="inline-start" />
                    Save Variable
                  </Button>
                </div>
              </div>
            </form>

            {envVars.length > 0 && (
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Key</TableHead>
                    <TableHead>Value</TableHead>
                    <TableHead>Scope</TableHead>
                    <TableHead className="w-12" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {envVars.map((v) => (
                    <TableRow key={v.id}>
                      <TableCell className="font-mono text-xs font-medium">
                        {v.key}
                      </TableCell>
                      <TableCell className="font-mono text-xs text-muted-foreground">
                        {v.value ?? "••••••••••••"}
                      </TableCell>
                      <TableCell>
                        <div className="flex gap-1">
                          <Badge variant="outline">runtime</Badge>
                          {v.is_build_time && (
                            <Badge variant="secondary">build</Badge>
                          )}
                        </div>
                      </TableCell>
                      <TableCell>
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          onClick={() => removeEnv(v.key)}
                          aria-label={`Delete ${v.key}`}
                        >
                          <Trash2Icon />
                        </Button>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )}
          </TabsContent>

          <TabsContent value="domains" className="flex flex-col gap-4 pt-3">
            <form
              onSubmit={addRoute}
              className="flex flex-col gap-3 border p-3"
            >
              <FieldGroup className="grid gap-3 sm:grid-cols-3">
                <Field className="sm:col-span-2">
                  <FieldLabel htmlFor="route-host">Domain</FieldLabel>
                  <Input
                    id="route-host"
                    required
                    placeholder="app.example.com"
                    className="font-mono"
                    value={routeHost}
                    onChange={(e) => setRouteHost(e.target.value)}
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="route-path">Path prefix</FieldLabel>
                  <Input
                    id="route-path"
                    placeholder="/"
                    className="font-mono"
                    value={routePath}
                    onChange={(e) => setRoutePath(e.target.value)}
                  />
                </Field>
              </FieldGroup>
              <div className="flex items-center justify-between gap-2">
                <label className="flex items-center gap-2 text-xs">
                  <Switch
                    checked={routeAutoHttps}
                    onCheckedChange={setRouteAutoHttps}
                  />
                  Automatic HTTPS (Caddy Let&apos;s Encrypt)
                </label>
                <Button type="submit" size="sm">
                  <PlusIcon data-icon="inline-start" />
                  Add Domain
                </Button>
              </div>
            </form>

            {routes.length > 0 && (
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Domain</TableHead>
                    <TableHead>Path</TableHead>
                    <TableHead>TLS</TableHead>
                    <TableHead className="w-12" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {routes.map((r) => (
                    <TableRow key={r.id}>
                      <TableCell className="font-mono text-xs font-medium">
                        {r.host}
                      </TableCell>
                      <TableCell className="font-mono text-xs">
                        {r.path_prefix}
                      </TableCell>
                      <TableCell>
                        <Badge variant={r.auto_https ? "default" : "secondary"}>
                          {r.auto_https ? "Auto-HTTPS" : "HTTP"}
                        </Badge>
                      </TableCell>
                      <TableCell>
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          onClick={() => removeRoute(r.id)}
                          aria-label={`Remove ${r.host}`}
                        >
                          <Trash2Icon />
                        </Button>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )}
          </TabsContent>

          <TabsContent value="terminal" className="flex flex-col gap-3 pt-3">
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs text-muted-foreground">
                Interactive shell (`docker exec -i /bin/sh`) multiplexed over
                the agent WebSocket.
              </span>
              <div className="flex items-center gap-2">
                <Badge variant={termConnected ? "default" : "secondary"}>
                  {termConnected ? "Connected" : "Disconnected"}
                </Badge>
                {termConnected ? (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => termWsRef.current?.close()}
                  >
                    Disconnect
                  </Button>
                ) : (
                  <Button size="sm" onClick={connectTerminal}>
                    <TerminalIcon data-icon="inline-start" />
                    Connect Shell
                  </Button>
                )}
              </div>
            </div>

            <ScrollArea className="h-64 border bg-muted/40 p-3 font-mono text-xs">
              {termOutput.length === 0 ? (
                <span className="text-muted-foreground">
                  Click Connect Shell to attach to the active running container.
                </span>
              ) : (
                <pre className="break-all whitespace-pre-wrap">
                  {termOutput.join("\n")}
                </pre>
              )}
            </ScrollArea>

            <form onSubmit={sendTerminalCommand} className="flex gap-2">
              <Input
                placeholder="Type a shell command (e.g. ls -la, env, uname -a)..."
                className="font-mono"
                disabled={!termConnected}
                value={termInput}
                onChange={(e) => setTermInput(e.target.value)}
              />
              <Button type="submit" size="sm" disabled={!termConnected}>
                Send
              </Button>
            </form>
          </TabsContent>

          <TabsContent value="previews" className="flex flex-col gap-4 pt-3">
            <form
              onSubmit={savePreviewSettings}
              className="flex flex-col gap-3 border p-3"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <label className="flex items-center gap-2 text-xs">
                  <Switch checked={prEnabled} onCheckedChange={setPrEnabled} />
                  Enable automatic PR Preview deployments via GitHub webhook
                </label>
                <Button type="submit" size="sm">
                  Save Preview Config
                </Button>
              </div>
              <Field>
                <FieldLabel htmlFor="preview-base">
                  Wildcard Base Domain
                </FieldLabel>
                <Input
                  id="preview-base"
                  placeholder="preview.example.com (generates pr-<num>.<slug>.preview.example.com)"
                  className="font-mono"
                  value={previewDomain}
                  onChange={(e) => setPreviewDomain(e.target.value)}
                />
              </Field>
            </form>

            {previews.length === 0 ? (
              <Empty className="border">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <GitPullRequestIcon />
                  </EmptyMedia>
                  <EmptyTitle>No PR previews yet</EmptyTitle>
                  <EmptyDescription>
                    Enable PR previews above and send GitHub pull_request
                    events to the application webhook.
                  </EmptyDescription>
                </EmptyHeader>
              </Empty>
            ) : (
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
                        <Badge
                          variant={
                            p.status === "active" ? "default" : "secondary"
                          }
                        >
                          {p.status}
                        </Badge>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )}
          </TabsContent>
        </Tabs>
      </CardContent>
    </Card>
  )
}
