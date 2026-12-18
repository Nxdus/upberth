"use client"

import * as React from "react"
import {
  CopyIcon,
  EyeIcon,
  EyeOffIcon,
  GlobeIcon,
  KeyRoundIcon,
  PlayIcon,
  PlusIcon,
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
  DeploymentLogRecord,
  DeploymentRecord,
  EnvVarPublic,
  RotateWebhookResponse,
  RouteRecord,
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
  const [webhookInfo, setWebhookInfo] =
    React.useState<RotateWebhookResponse | null>(null)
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

  const loadAppData = React.useCallback(async () => {
    const [depRes, envRes, routeRes] = await Promise.all([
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
        <CardAction className="flex items-center gap-2">
          <Button size="sm" onClick={triggerDeploy} disabled={deploying}>
            <PlayIcon data-icon="inline-start" />
            {deploying ? "Deploying..." : "Deploy"}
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

        <Tabs defaultValue="deployments">
          <TabsList>
            <TabsTrigger value="deployments">
              <TerminalIcon data-icon="inline-start" />
              Deployments &amp; Logs
            </TabsTrigger>
            <TabsTrigger value="env">
              <KeyRoundIcon data-icon="inline-start" />
              Env &amp; Secrets ({envVars.length})
            </TabsTrigger>
            <TabsTrigger value="domains">
              <GlobeIcon data-icon="inline-start" />
              Domains &amp; Caddy ({routes.length})
            </TabsTrigger>
          </TabsList>

          <TabsContent value="deployments" className="flex flex-col gap-4 pt-3">
            <div className="flex flex-wrap items-center justify-between gap-2 border p-3">
              <div className="flex flex-col gap-0.5">
                <span className="text-xs font-medium">
                  GitHub Push Webhook Auto-Deploy
                </span>
                <span className="text-xs text-muted-foreground">
                  {app.has_webhook_secret || webhookInfo
                    ? "Signed HMAC-SHA256 webhook is enabled for branch pushes."
                    : "Generate a signing secret to connect GitHub push webhooks."}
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
                    Click Deploy to dispatch a build and stream live logs from
                    the target agent.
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
                              {dep.commit_sha && (
                                <span className="text-muted-foreground">
                                  {dep.commit_sha.slice(0, 7)}
                                </span>
                              )}
                            </div>
                          </TableCell>
                          <TableCell>
                            <Badge variant={deploymentBadgeVariant(dep.status)}>
                              {dep.status}
                            </Badge>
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
            <form
              onSubmit={saveEnv}
              className="flex flex-col gap-3 border p-3"
            >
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
        </Tabs>
      </CardContent>
    </Card>
  )
}
