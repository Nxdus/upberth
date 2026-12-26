"use client"

import * as React from "react"
import { useSearchParams } from "next/navigation"
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  CheckIcon,
  CopyIcon,
  DatabaseIcon,
  ExternalLinkIcon,
  GitBranchIcon,
  GlobeIcon,
  HardDriveIcon,
  LayersIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  RocketIcon,
  ServerIcon,
} from "lucide-react"

import { DomainSetup } from "@/components/domain-setup"
import { StatusIndicator } from "@/components/status-indicator"
import { UpberthLogo } from "@/components/upberth-logo"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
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
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { toast } from "@/components/ui/toast"
import type {
  AuthState,
  CreateGitHubManifestResponse,
  DomainSettingsPublic,
  EnrollTokenResponse,
  GitHubConnectionPublic,
  ManagedServiceKind,
  ManagedServiceRecord,
  ProxyControlResponse,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

export type OnboardingStep = "node" | "github" | "infra" | "ready"

const STEPS: Array<{
  id: OnboardingStep
  number: number
  label: string
  icon: React.ComponentType<{ className?: string }>
}> = [
  { id: "node", number: 1, label: "Node", icon: ServerIcon },
  { id: "github", number: 2, label: "GitHub", icon: GitBranchIcon },
  { id: "infra", number: 3, label: "Infrastructure", icon: DatabaseIcon },
  { id: "ready", number: 4, label: "Ready", icon: RocketIcon },
]

const VALID_STEPS = new Set<OnboardingStep>([
  "node",
  "github",
  "infra",
  "ready",
])

const DB_ENGINES: Array<{
  kind: ManagedServiceKind
  label: string
  tagline: string
  defaultPort: string
  defaultName: string
  icon: React.ComponentType<{ className?: string }>
}> = [
  {
    kind: "postgres",
    label: "PostgreSQL 17",
    tagline: "Relational SQL",
    defaultPort: "15432",
    defaultName: "primary-db",
    icon: DatabaseIcon,
  },
  {
    kind: "redis",
    label: "Redis 7",
    tagline: "In-memory cache",
    defaultPort: "16379",
    defaultName: "app-cache",
    icon: LayersIcon,
  },
  {
    kind: "seaweedfs",
    label: "SeaweedFS S3",
    tagline: "Object storage",
    defaultPort: "18333",
    defaultName: "object-storage",
    icon: HardDriveIcon,
  },
]

const ENGINE_LABELS: Record<ManagedServiceKind, string> = {
  postgres: "PostgreSQL 17",
  redis: "Redis 7",
  seaweedfs: "SeaweedFS S3",
  mysql: "MySQL 8.4",
  mariadb: "MariaDB 11",
  mongodb: "MongoDB 8",
  valkey: "Valkey 8",
  meilisearch: "Meilisearch",
}

export function OnboardingWizard({
  auth,
  nodes,
  services,
  refreshing,
  finishing,
  onRefreshWorkspace,
  onFinish,
  onSkip,
}: {
  auth: AuthState
  nodes: NodeSnapshot[]
  services: ManagedServiceRecord[]
  refreshing: boolean
  finishing: boolean
  onRefreshWorkspace: () => Promise<void> | void
  onFinish: (destination: "/" | "/applications?create_project=1") => void
  onSkip: () => void
}) {
  const requestedStep = useSearchParams().get("step") as OnboardingStep | null
  const step =
    requestedStep && VALID_STEPS.has(requestedStep) ? requestedStep : "node"

  // Step 1: Node enrollment
  const [showEnrollForm, setShowEnrollForm] = React.useState(false)
  const [nodeNameHint, setNodeNameHint] = React.useState("")
  const [enrolling, setEnrolling] = React.useState(false)
  const [enrollResult, setEnrollResult] =
    React.useState<EnrollTokenResponse | null>(null)
  const [enrollPlatform, setEnrollPlatform] = React.useState<
    "unix" | "windows" | "docker"
  >("unix")

  // Step 2: GitHub connections
  const [connections, setConnections] = React.useState<
    GitHubConnectionPublic[]
  >([])
  const [loadingGit, setLoadingGit] = React.useState(true)
  const [showGitForm, setShowGitForm] = React.useState(false)
  const [gitTab, setGitTab] = React.useState<"app" | "pat">("app")
  const [appName, setAppName] = React.useState("")
  const [appOrg, setAppOrg] = React.useState("")
  const [creatingApp, setCreatingApp] = React.useState(false)
  const [patToken, setPatToken] = React.useState("")
  const [patName, setPatName] = React.useState("")
  const [connectingPat, setConnectingPat] = React.useState(false)
  const [patError, setPatError] = React.useState<string | null>(null)

  // Step 3: Proxy, Domains & Managed Database
  const [domainSettings, setDomainSettings] =
    React.useState<DomainSettingsPublic | null>(null)
  const domainFormId = React.useId()
  const [domainStatus, setDomainStatus] = React.useState<
    "loading" | "checking" | "ready"
  >("loading")
  const [proxyStatus, setProxyStatus] =
    React.useState<ProxyControlResponse | null>(null)
  const [proxyBusy, setProxyBusy] = React.useState<"status" | "start" | null>(
    null
  )
  const [proxyError, setProxyError] = React.useState<string | null>(null)

  const [dbKind, setDbKind] = React.useState<ManagedServiceKind>("postgres")
  const [dbName, setDbName] = React.useState("primary-db")
  const [dbPort, setDbPort] = React.useState("15432")
  const [provisioningDb, setProvisioningDb] = React.useState(false)

  const onlineNodes = React.useMemo(
    () => nodes.filter((n) => n.status === "online"),
    [nodes]
  )
  const primaryNode = onlineNodes[0] ?? null
  const readyConnections = React.useMemo(
    () => connections.filter((c) => c.status === "ready"),
    [connections]
  )
  const pendingAppConn = React.useMemo(
    () =>
      connections.find(
        (c) => c.status === "pending_install" && Boolean(c.install_url)
      ) ?? null,
    [connections]
  )

  const setStep = React.useCallback((next: OnboardingStep) => {
    if (typeof window !== "undefined") {
      const url = new URL(window.location.href)
      url.searchParams.set("step", next)
      window.history.pushState(null, "", url)
    }
  }, [])

  const loadGitConnections = React.useCallback(async () => {
    try {
      const res = await fetch("/api/upberth/github/connections", {
        cache: "no-store",
      })
      if (res.ok) {
        const data = (await res.json()) as {
          connections: GitHubConnectionPublic[]
        }
        setConnections(data.connections)
      }
    } finally {
      setLoadingGit(false)
    }
  }, [])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      if (active) await loadGitConnections()
    })()
    return () => {
      active = false
    }
  }, [loadGitConnections])

  const checkProxyStatus = React.useCallback(async (nodeId: string) => {
    setProxyBusy("status")
    setProxyError(null)
    try {
      const res = await fetch(`/api/upberth/nodes/${nodeId}/proxy/status`, {
        method: "POST",
      })
      if (res.ok) {
        const data = (await res.json()) as ProxyControlResponse
        setProxyStatus(data)
      }
    } finally {
      setProxyBusy(null)
    }
  }, [])

  React.useEffect(() => {
    if (!primaryNode) return
    if (step !== "infra" && step !== "ready") return
    if (proxyStatus) return
    let active = true
    ;(async () => {
      if (active) await checkProxyStatus(primaryNode.node_id)
    })()
    return () => {
      active = false
    }
  }, [step, primaryNode, proxyStatus, checkProxyStatus])

  async function handleGenerateEnroll(e: React.FormEvent) {
    e.preventDefault()
    setEnrolling(true)
    try {
      const res = await fetch("/api/upberth/nodes/enroll-token", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          node_name_hint: nodeNameHint.trim() || null,
        }),
      })
      if (res.ok) {
        setEnrollResult((await res.json()) as EnrollTokenResponse)
        toast.add({ type: "success", title: "Enrollment command generated" })
      } else {
        toast.add({
          type: "error",
          title: "Failed to generate enrollment command",
        })
      }
    } finally {
      setEnrolling(false)
    }
  }

  async function handleStartGitHubApp(e: React.FormEvent) {
    e.preventDefault()
    setCreatingApp(true)
    try {
      const res = await fetch("/api/upberth/github/app/manifest", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          app_name: appName.trim() || null,
          organization: appOrg.trim() || null,
          frontend_origin: window.location.origin,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Could not start GitHub App setup",
          description: (data as { error?: string }).error,
        })
        return
      }
      const payload = data as CreateGitHubManifestResponse
      window.sessionStorage.setItem("upberth_github_return", "onboarding")

      const form = document.createElement("form")
      form.method = "POST"
      form.action = payload.action_url
      const input = document.createElement("input")
      input.type = "hidden"
      input.name = "manifest"
      input.value = JSON.stringify(payload.manifest)
      form.appendChild(input)
      document.body.appendChild(form)
      form.submit()
    } finally {
      setCreatingApp(false)
    }
  }

  async function handleConnectPat(e: React.FormEvent) {
    e.preventDefault()
    setConnectingPat(true)
    setPatError(null)
    try {
      const res = await fetch("/api/upberth/github/connections/pat", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          token: patToken.trim(),
          name: patName.trim() || null,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        setPatError(
          (data as { error?: string }).error ??
            "Could not verify token with GitHub"
        )
        return
      }
      setPatToken("")
      setPatName("")
      setShowGitForm(false)
      toast.add({ type: "success", title: "GitHub connected" })
      await loadGitConnections()
    } finally {
      setConnectingPat(false)
    }
  }

  async function handleStartProxy() {
    if (!primaryNode) return
    setProxyBusy("start")
    setProxyError(null)
    try {
      const res = await fetch(
        `/api/upberth/nodes/${primaryNode.node_id}/proxy/start`,
        { method: "POST" }
      )
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        const msg =
          (data as { error?: string }).error ?? "Failed to start Caddy proxy"
        setProxyError(msg)
        toast.add({
          type: "error",
          title: "Proxy start failed",
          description: msg,
        })
        return
      }
      const result = data as ProxyControlResponse
      setProxyStatus(result)
      if (result.running) {
        toast.add({ type: "success", title: "Caddy proxy started" })
      } else if (result.error) {
        setProxyError(result.error)
      }
    } finally {
      setProxyBusy(null)
    }
  }

  function selectDbEngine(kind: ManagedServiceKind) {
    const meta = DB_ENGINES.find((e) => e.kind === kind)
    setDbKind(kind)
    if (meta) {
      setDbPort(meta.defaultPort)
      setDbName(meta.defaultName)
    }
  }

  async function handleProvisionDb(e: React.FormEvent) {
    e.preventDefault()
    if (!primaryNode) {
      toast.add({
        type: "error",
        title: "No online node",
        description: "Connect a server node first to provision a database.",
      })
      return
    }
    setProvisioningDb(true)
    try {
      const res = await fetch("/api/upberth/services", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: dbName.trim(),
          kind: dbKind,
          node_id: primaryNode.node_id,
          host_port: Number(dbPort) || undefined,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to provision database",
          description: (data as { error?: string }).error,
        })
        return
      }
      toast.add({
        type: "success",
        title: "Database provisioned",
        description: `${dbName.trim()} (${ENGINE_LABELS[dbKind]})`,
      })
      await onRefreshWorkspace()
    } finally {
      setProvisioningDb(false)
    }
  }

  const stepDone: Record<OnboardingStep, boolean> = {
    node: onlineNodes.length > 0,
    github: readyConnections.length > 0,
    infra:
      Boolean(proxyStatus?.running) ||
      Boolean(domainSettings?.panel_domain) ||
      Boolean(domainSettings?.wildcard_domain) ||
      services.length > 0,
    ready: false,
  }

  return (
    <div className="flex min-h-svh flex-col bg-background">
      {/* Minimal top header */}
      <header className="sticky top-0 z-10 flex h-12 shrink-0 items-center justify-between border-b bg-background px-6">
        <div className="flex items-center gap-2 font-mono text-xs">
          <UpberthLogo className="size-4 text-foreground" />
          <span className="font-semibold text-foreground">upberth</span>
          <span className="text-muted-foreground">/</span>
          <span className="text-muted-foreground">
            {auth.workspace?.name ?? "Personal"}
          </span>
        </div>
        <Button
          size="sm"
          variant="ghost"
          disabled={finishing || domainStatus === "checking"}
          onClick={onSkip}
        >
          Skip setup
        </Button>
      </header>

      <main className="mx-auto flex w-full max-w-2xl flex-1 flex-col gap-8 px-6 py-10">
        {/* Stepper */}
        <Card size="sm" className="py-1.5">
          <CardContent className="px-1.5">
            <nav
              aria-label="Setup steps"
              className="grid grid-cols-2 gap-1 sm:grid-cols-4"
            >
              {STEPS.map((item) => {
                const active = step === item.id
                const done = stepDone[item.id]
                const submitDomains = step === "infra" && item.id === "ready"
                return (
                  <Button
                    key={item.id}
                    type={submitDomains ? "submit" : "button"}
                    variant={active ? "secondary" : "ghost"}
                    aria-current={active ? "step" : undefined}
                    form={submitDomains ? domainFormId : undefined}
                    disabled={
                      finishing ||
                      domainStatus === "checking" ||
                      (submitDomains && domainStatus !== "ready")
                    }
                    onClick={
                      submitDomains ? undefined : () => setStep(item.id)
                    }
                    className="w-full justify-center"
                  >
                    <span
                      className={cn(
                        "flex size-5 shrink-0 items-center justify-center rounded-full border font-mono text-xs",
                        done
                          ? "border-status-success bg-status-success text-background"
                          : active
                            ? "border-foreground text-foreground"
                            : "border-border text-muted-foreground"
                      )}
                    >
                      {done ? <CheckIcon className="size-3" /> : item.number}
                    </span>
                    <span className="truncate">{item.label}</span>
                  </Button>
                )
              })}
            </nav>
          </CardContent>
        </Card>

        {/* STEP 1: NODE */}
        {step === "node" && (
          <section className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
              <h1 className="text-xl font-semibold tracking-tight">
                Connect a server node
              </h1>
              <p className="text-sm text-muted-foreground">
                Upberth runs containers on any Linux or local Docker host
                connected via <code className="font-mono">upberth-agent</code>.
              </p>
            </div>

            {onlineNodes.length > 0 && (
              <div className="flex flex-col gap-3">
                <Card size="sm" className="py-0">
                  <CardContent className="gap-0 divide-y px-0">
                    {onlineNodes.map((n) => (
                      <div
                        key={n.node_id}
                        className="flex items-center justify-between gap-3 px-4 py-3"
                      >
                        <div className="flex min-w-0 items-center gap-3">
                          <ServerIcon className="size-4 shrink-0 text-muted-foreground" />
                          <div className="min-w-0">
                            <div className="truncate font-mono text-xs font-medium">
                              {n.node_name}
                            </div>
                            <div className="truncate font-mono text-xs text-muted-foreground">
                              {n.hostname} · {n.os}/{n.arch}
                            </div>
                          </div>
                        </div>
                        <StatusIndicator status="online" label="Online" />
                      </div>
                    ))}
                  </CardContent>
                </Card>

                {!showEnrollForm && (
                  <div className="flex items-center justify-between">
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => setShowEnrollForm(true)}
                    >
                      <PlusIcon data-icon="inline-start" />
                      Add another node
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={refreshing}
                      onClick={() => void onRefreshWorkspace()}
                    >
                      <RefreshCwIcon
                        data-icon="inline-start"
                        className={refreshing ? "animate-spin" : undefined}
                      />
                      Refresh
                    </Button>
                  </div>
                )}
              </div>
            )}

            {(onlineNodes.length === 0 || showEnrollForm) && (
              <Card>
                <CardContent className="gap-4">
                  <form
                    onSubmit={handleGenerateEnroll}
                    className="flex flex-col gap-3 sm:flex-row sm:items-end"
                  >
                    <Field className="flex-1">
                      <FieldLabel htmlFor="onboard-node-hint">
                        Node name (optional)
                      </FieldLabel>
                      <Input
                        id="onboard-node-hint"
                        placeholder="prod-sg-01"
                        value={nodeNameHint}
                        onChange={(e) => setNodeNameHint(e.target.value)}
                      />
                    </Field>
                    <Button
                      type="submit"
                      variant={onlineNodes.length === 0 ? "default" : "outline"}
                      disabled={enrolling}
                    >
                      {enrolling ? "Generating…" : "Generate Command"}
                    </Button>
                  </form>

                  {enrollResult &&
                    (() => {
                      const selectedCommand =
                        enrollPlatform === "windows" &&
                        enrollResult.windows_command
                          ? enrollResult.windows_command
                          : enrollPlatform === "docker" &&
                              enrollResult.docker_command
                            ? enrollResult.docker_command
                            : enrollResult.command
                      return (
                        <div className="flex flex-col gap-3">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex items-center gap-1.5">
                              {(
                                [
                                  ["unix", "Linux / macOS"],
                                  ["windows", "Windows"],
                                  ["docker", "Docker"],
                                ] as const
                              ).map(([id, label]) => (
                                <Button
                                  key={id}
                                  type="button"
                                  size="sm"
                                  variant={
                                    enrollPlatform === id
                                      ? "secondary"
                                      : "outline"
                                  }
                                  onClick={() => setEnrollPlatform(id)}
                                >
                                  {label}
                                </Button>
                              ))}
                            </div>
                            <Button
                              size="sm"
                              variant="outline"
                              onClick={() => {
                                void navigator.clipboard.writeText(
                                  selectedCommand
                                )
                                toast.add({
                                  type: "info",
                                  title: "Command copied",
                                })
                              }}
                            >
                              <CopyIcon data-icon="inline-start" />
                              Copy
                            </Button>
                          </div>
                          <pre className="overflow-x-auto rounded-lg bg-muted p-3 font-mono text-xs leading-relaxed break-all whitespace-pre-wrap">
                            {selectedCommand}
                          </pre>
                          <div className="flex items-center justify-between pt-1">
                            <span className="text-xs text-muted-foreground">
                              Waiting for agent heartbeat…
                            </span>
                            <Button
                              size="sm"
                              variant="outline"
                              disabled={refreshing}
                              onClick={() => void onRefreshWorkspace()}
                            >
                              <RefreshCwIcon
                                data-icon="inline-start"
                                className={
                                  refreshing ? "animate-spin" : undefined
                                }
                              />
                              Check Connection
                            </Button>
                          </div>
                        </div>
                      )
                    })()}
                </CardContent>
              </Card>
            )}

            <div className="flex items-center justify-between border-t pt-4">
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setStep("github")}
              >
                Skip for now
              </Button>
              <Button
                variant={onlineNodes.length > 0 ? "default" : "outline"}
                onClick={() => setStep("github")}
              >
                Continue
                <ArrowRightIcon data-icon="inline-end" />
              </Button>
            </div>
          </section>
        )}

        {/* STEP 2: GITHUB */}
        {step === "github" && (
          <section className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
              <h1 className="text-xl font-semibold tracking-tight">
                Connect GitHub
              </h1>
              <p className="text-sm text-muted-foreground">
                Import repositories directly when creating applications,
                including private repos.
              </p>
            </div>

            {pendingAppConn && pendingAppConn.install_url && (
              <Alert>
                <GitBranchIcon />
                <AlertTitle>Finish installing your GitHub App</AlertTitle>
                <AlertDescription className="flex flex-wrap items-center justify-between gap-3 pt-1">
                  <span>
                    Choose which repositories{" "}
                    <code className="font-mono">{pendingAppConn.name}</code> can
                    access.
                  </span>
                  <Button
                    size="sm"
                    onClick={() => {
                      window.sessionStorage.setItem(
                        "upberth_github_return",
                        "onboarding"
                      )
                      window.location.assign(pendingAppConn.install_url!)
                    }}
                  >
                    Install on GitHub
                    <ExternalLinkIcon data-icon="inline-end" />
                  </Button>
                </AlertDescription>
              </Alert>
            )}

            {readyConnections.length > 0 && (
              <div className="flex flex-col gap-3">
                <Card size="sm" className="py-0">
                  <CardContent className="gap-0 divide-y px-0">
                    {readyConnections.map((conn) => (
                      <div
                        key={conn.id}
                        className="flex items-center justify-between gap-3 px-4 py-3"
                      >
                        <div className="flex min-w-0 items-center gap-3">
                          <Avatar className="size-7">
                            {conn.account_avatar_url && (
                              <AvatarImage
                                src={conn.account_avatar_url}
                                alt={conn.account_login}
                              />
                            )}
                            <AvatarFallback className="text-xs">
                              {(conn.account_login || conn.name)
                                .slice(0, 2)
                                .toUpperCase()}
                            </AvatarFallback>
                          </Avatar>
                          <div className="min-w-0">
                            <div className="flex items-center gap-2">
                              <span className="truncate font-mono text-xs font-medium">
                                {conn.account_login || conn.name}
                              </span>
                              <Badge variant="outline">
                                {conn.kind === "github_app"
                                  ? "GitHub App"
                                  : "Token"}
                              </Badge>
                            </div>
                            <div className="truncate text-xs text-muted-foreground">
                              {conn.name}
                            </div>
                          </div>
                        </div>
                        <StatusIndicator status="online" label="Connected" />
                      </div>
                    ))}
                  </CardContent>
                </Card>

                {!showGitForm && (
                  <div>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => setShowGitForm(true)}
                    >
                      <PlusIcon data-icon="inline-start" />
                      Connect another account
                    </Button>
                  </div>
                )}
              </div>
            )}

            {!loadingGit && (readyConnections.length === 0 || showGitForm) && (
              <Card>
                <CardContent>
                  <Tabs
                    value={gitTab}
                    onValueChange={(v) => setGitTab(v as "app" | "pat")}
                  >
                    <TabsList variant="line" className="mb-4 w-full border-b">
                      <TabsTrigger value="app">GitHub App</TabsTrigger>
                      <TabsTrigger value="pat">
                        Personal Access Token
                      </TabsTrigger>
                    </TabsList>

                    <TabsContent value="app">
                      <form
                        onSubmit={handleStartGitHubApp}
                        className="flex flex-col gap-4"
                      >
                        <FieldGroup>
                          <div className="grid gap-3 sm:grid-cols-2">
                            <Field>
                              <FieldLabel htmlFor="onboard-gh-name">
                                App Name (optional)
                              </FieldLabel>
                              <Input
                                id="onboard-gh-name"
                                placeholder="upberth-personal"
                                value={appName}
                                onChange={(e) => setAppName(e.target.value)}
                              />
                            </Field>
                            <Field>
                              <FieldLabel htmlFor="onboard-gh-org">
                                Organization (optional)
                              </FieldLabel>
                              <Input
                                id="onboard-gh-org"
                                placeholder="Leave blank for personal"
                                value={appOrg}
                                onChange={(e) => setAppOrg(e.target.value)}
                              />
                            </Field>
                          </div>
                          <FieldDescription>
                            Creates a private GitHub App, lets you select
                            repositories, and brings you right back here.
                          </FieldDescription>
                        </FieldGroup>
                        <div className="flex justify-end">
                          <Button
                            type="submit"
                            variant={
                              readyConnections.length === 0
                                ? "default"
                                : "outline"
                            }
                            disabled={creatingApp}
                          >
                            {creatingApp
                              ? "Redirecting to GitHub…"
                              : "Connect GitHub App"}
                            <ExternalLinkIcon data-icon="inline-end" />
                          </Button>
                        </div>
                      </form>
                    </TabsContent>

                    <TabsContent value="pat">
                      <form
                        onSubmit={handleConnectPat}
                        className="flex flex-col gap-4"
                      >
                        {patError && (
                          <Alert variant="destructive">
                            <AlertTitle>Token verification failed</AlertTitle>
                            <AlertDescription>{patError}</AlertDescription>
                          </Alert>
                        )}
                        <FieldGroup>
                          <Field>
                            <FieldLabel htmlFor="onboard-pat-token">
                              Personal Access Token
                            </FieldLabel>
                            <Input
                              id="onboard-pat-token"
                              type="password"
                              required
                              placeholder="ghp_... or github_pat_..."
                              className="font-mono"
                              value={patToken}
                              onChange={(e) => setPatToken(e.target.value)}
                            />
                          </Field>
                          <Field>
                            <FieldLabel htmlFor="onboard-pat-name">
                              Label (optional)
                            </FieldLabel>
                            <Input
                              id="onboard-pat-name"
                              placeholder="Personal GitHub"
                              value={patName}
                              onChange={(e) => setPatName(e.target.value)}
                            />
                          </Field>
                        </FieldGroup>
                        <div className="flex justify-end">
                          <Button
                            type="submit"
                            variant={
                              readyConnections.length === 0
                                ? "default"
                                : "outline"
                            }
                            disabled={connectingPat}
                          >
                            {connectingPat ? "Verifying…" : "Connect Token"}
                          </Button>
                        </div>
                      </form>
                    </TabsContent>
                  </Tabs>
                </CardContent>
              </Card>
            )}

            <div className="flex items-center justify-between border-t pt-4">
              <Button variant="ghost" size="sm" onClick={() => setStep("node")}>
                <ArrowLeftIcon data-icon="inline-start" />
                Back
              </Button>
              <div className="flex items-center gap-2">
                {readyConnections.length === 0 && (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => setStep("infra")}
                  >
                    Skip
                  </Button>
                )}
                <Button
                  variant={readyConnections.length > 0 ? "default" : "outline"}
                  onClick={() => setStep("infra")}
                >
                  Continue
                  <ArrowRightIcon data-icon="inline-end" />
                </Button>
              </div>
            </div>
          </section>
        )}

        {/* STEP 3: PROXY & MANAGED DATABASE */}
        {step === "infra" && (
          <section className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
              <h1 className="text-xl font-semibold tracking-tight">
                Proxy, Domains &amp; Database
              </h1>
              <p className="text-sm text-muted-foreground">
                Start Caddy, set up Upberth &amp; wildcard app domains, or
                provision a managed database. Everything here is optional.
              </p>
            </div>

            {/* Reverse Proxy Block */}
            <Card>
              <CardHeader>
                <CardTitle className="flex items-center gap-2">
                  <GlobeIcon className="size-4 text-muted-foreground" />
                  <span>Reverse Proxy (Caddy)</span>
                </CardTitle>
                <CardDescription className="font-mono text-xs">
                  {primaryNode
                    ? `Target node: ${primaryNode.node_name}`
                    : "Requires an online server node"}
                </CardDescription>
                <CardAction>
                  {primaryNode ? (
                    <div className="flex items-center gap-2">
                      {proxyStatus ? (
                        <StatusIndicator
                          status={proxyStatus.running ? "online" : "stopped"}
                          label={proxyStatus.running ? "Running" : "Stopped"}
                        />
                      ) : (
                        <span className="font-mono text-xs text-muted-foreground">
                          {proxyBusy === "status" ? "Checking…" : "Unknown"}
                        </span>
                      )}
                      {!proxyStatus?.running && (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={proxyBusy !== null}
                          onClick={() => void handleStartProxy()}
                        >
                          <PlayIcon data-icon="inline-start" />
                          {proxyBusy === "start" ? "Starting…" : "Start Proxy"}
                        </Button>
                      )}
                    </div>
                  ) : (
                    <Badge variant="outline">No node</Badge>
                  )}
                </CardAction>
              </CardHeader>

              {proxyError && (
                <CardContent>
                  <Alert variant="destructive">
                    <AlertTitle>Proxy error</AlertTitle>
                    <AlertDescription>{proxyError}</AlertDescription>
                  </Alert>
                </CardContent>
              )}
            </Card>

            {/* Upberth & Wildcard Domains */}
            <DomainSetup
              nodeId={primaryNode?.node_id}
              compact
              onChanged={setDomainSettings}
              onboarding={{
                formId: domainFormId,
                onContinue: () => setStep("ready"),
                onStatusChange: setDomainStatus,
              }}
            />

            {/* Managed Database Block */}
            <Card>
              <CardHeader>
                <CardTitle className="flex items-center gap-2">
                  <DatabaseIcon className="size-4 text-muted-foreground" />
                  <span>Managed Database (Optional)</span>
                </CardTitle>
                <CardDescription>
                  Provision a PostgreSQL, Redis, or S3 container for your apps.
                </CardDescription>
              </CardHeader>

              <CardContent className="gap-4">
                {services.length > 0 && (
                  <Card size="sm" className="py-0">
                    <CardContent className="gap-0 divide-y px-0">
                      {services.map((svc) => (
                        <div
                          key={svc.id}
                          className="flex items-center justify-between gap-3 px-3 py-2 text-xs"
                        >
                          <div className="flex items-center gap-2">
                            <span className="font-mono font-medium">
                              {svc.name}
                            </span>
                            <Badge variant="outline">
                              {ENGINE_LABELS[svc.kind]}
                            </Badge>
                            <span className="font-mono text-xs text-muted-foreground">
                              :{svc.host_port}
                            </span>
                          </div>
                          <StatusIndicator status={svc.status} />
                        </div>
                      ))}
                    </CardContent>
                  </Card>
                )}

                <form
                  onSubmit={handleProvisionDb}
                  className="flex flex-col gap-4"
                >
                  <div className="grid grid-cols-3 gap-2">
                    {DB_ENGINES.map((engine) => {
                      const Icon = engine.icon
                      const selected = dbKind === engine.kind
                      return (
                        <Button
                          key={engine.kind}
                          type="button"
                          variant={selected ? "secondary" : "outline"}
                          onClick={() => selectDbEngine(engine.kind)}
                          className="h-auto flex-col items-start gap-1 p-3 text-left whitespace-normal"
                        >
                          <Icon className="text-muted-foreground" />
                          <span className="text-xs font-medium">
                            {engine.label}
                          </span>
                          <span className="text-xs font-normal text-muted-foreground">
                            {engine.tagline}
                          </span>
                        </Button>
                      )
                    })}
                  </div>

                  <div className="grid gap-3 sm:grid-cols-[1fr_120px_auto] sm:items-end">
                    <Field>
                      <FieldLabel htmlFor="onboard-db-name">Name</FieldLabel>
                      <Input
                        id="onboard-db-name"
                        required
                        value={dbName}
                        onChange={(e) => setDbName(e.target.value)}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="onboard-db-port">
                        Host Port
                      </FieldLabel>
                      <Input
                        id="onboard-db-port"
                        type="number"
                        min={1024}
                        max={65535}
                        value={dbPort}
                        onChange={(e) => setDbPort(e.target.value)}
                      />
                    </Field>
                    <Button
                      type="submit"
                      variant="outline"
                      disabled={!primaryNode || provisioningDb}
                    >
                      {provisioningDb ? "Provisioning…" : "Provision"}
                    </Button>
                  </div>
                </form>
              </CardContent>
            </Card>

            <div className="flex flex-wrap items-center justify-between gap-2 border-t pt-4">
              <Button
                variant="ghost"
                size="sm"
                disabled={domainStatus === "checking"}
                onClick={() => setStep("github")}
              >
                <ArrowLeftIcon data-icon="inline-start" />
                Back
              </Button>
              <div className="ml-auto flex flex-wrap items-center justify-end gap-2">
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={domainStatus === "checking"}
                  onClick={() => setStep("ready")}
                >
                  Skip for now
                </Button>
                <Button
                  type="submit"
                  form={domainFormId}
                  disabled={domainStatus !== "ready"}
                >
                  {domainStatus === "checking" ? "Checking DNS…" : "Continue"}
                  <ArrowRightIcon data-icon="inline-end" />
                </Button>
              </div>
            </div>
          </section>
        )}

        {/* STEP 4: READY */}
        {step === "ready" && (
          <section className="flex flex-col gap-6">
            <div className="flex flex-col gap-1">
              <h1 className="text-xl font-semibold tracking-tight">
                You&apos;re ready to deploy
              </h1>
              <p className="text-sm text-muted-foreground">
                Here&apos;s what&apos;s configured for{" "}
                <span className="font-medium text-foreground">
                  {auth.workspace?.name ?? "Personal"}
                </span>
                . Anything skipped can be set up anytime.
              </p>
            </div>

            <Card size="sm" className="py-0">
              <CardContent className="gap-0 divide-y px-0 text-xs">
                <div className="flex items-center justify-between gap-3 px-4 py-3">
                  <div className="flex items-center gap-2.5">
                    <ServerIcon className="size-4 text-muted-foreground" />
                    <span className="font-medium">Server Node</span>
                  </div>
                  <div className="flex items-center gap-3">
                    {onlineNodes.length > 0 ? (
                      <StatusIndicator
                        status="online"
                        label={
                          onlineNodes.length === 1
                            ? onlineNodes[0]!.node_name
                            : `${onlineNodes.length} nodes online`
                        }
                      />
                    ) : (
                      <Button
                        type="button"
                        variant="link"
                        size="sm"
                        className="h-auto p-0 text-xs text-muted-foreground hover:text-foreground"
                        onClick={() => setStep("node")}
                      >
                        Not connected
                      </Button>
                    )}
                  </div>
                </div>

                <div className="flex items-center justify-between gap-3 px-4 py-3">
                  <div className="flex items-center gap-2.5">
                    <GitBranchIcon className="size-4 text-muted-foreground" />
                    <span className="font-medium">GitHub</span>
                  </div>
                  <div className="flex items-center gap-3">
                    {readyConnections.length > 0 ? (
                      <StatusIndicator
                        status="online"
                        label={
                          readyConnections[0]!.account_login ||
                          readyConnections[0]!.name
                        }
                      />
                    ) : (
                      <Button
                        type="button"
                        variant="link"
                        size="sm"
                        className="h-auto p-0 text-xs text-muted-foreground hover:text-foreground"
                        onClick={() => setStep("github")}
                      >
                        Skipped
                      </Button>
                    )}
                  </div>
                </div>

                <div className="flex items-center justify-between gap-3 px-4 py-3">
                  <div className="flex items-center gap-2.5">
                    <GlobeIcon className="size-4 text-muted-foreground" />
                    <span className="font-medium">Reverse Proxy</span>
                  </div>
                  <div className="flex items-center gap-3">
                    {proxyStatus?.running ? (
                      <StatusIndicator status="online" label="Caddy running" />
                    ) : (
                      <Button
                        type="button"
                        variant="link"
                        size="sm"
                        className="h-auto p-0 text-xs text-muted-foreground hover:text-foreground"
                        onClick={() => setStep("infra")}
                      >
                        Not started
                      </Button>
                    )}
                  </div>
                </div>

                <div className="flex items-center justify-between gap-3 px-4 py-3">
                  <div className="flex items-center gap-2.5">
                    <GlobeIcon className="size-4 text-muted-foreground" />
                    <span className="font-medium">Domains &amp; Wildcard</span>
                  </div>
                  <div className="flex items-center gap-3">
                    {domainSettings?.panel_domain ||
                    domainSettings?.wildcard_domain ? (
                      <StatusIndicator
                        status="online"
                        label={[
                          domainSettings.panel_domain,
                          domainSettings.wildcard_domain
                            ? `*.${domainSettings.wildcard_domain}`
                            : null,
                        ]
                          .filter(Boolean)
                          .join(" · ")}
                      />
                    ) : (
                      <Button
                        type="button"
                        variant="link"
                        size="sm"
                        className="h-auto p-0 text-xs text-muted-foreground hover:text-foreground"
                        onClick={() => setStep("infra")}
                      >
                        Skipped
                      </Button>
                    )}
                  </div>
                </div>

                <div className="flex items-center justify-between gap-3 px-4 py-3">
                  <div className="flex items-center gap-2.5">
                    <DatabaseIcon className="size-4 text-muted-foreground" />
                    <span className="font-medium">Managed Database</span>
                  </div>
                  <div className="flex items-center gap-3">
                    {services.length > 0 ? (
                      <StatusIndicator
                        status="online"
                        label={`${services.length} ${services.length === 1 ? "service" : "services"}`}
                      />
                    ) : (
                      <Button
                        type="button"
                        variant="link"
                        size="sm"
                        className="h-auto p-0 text-xs text-muted-foreground hover:text-foreground"
                        onClick={() => setStep("infra")}
                      >
                        Skipped
                      </Button>
                    )}
                  </div>
                </div>
              </CardContent>
            </Card>

            <div className="flex items-center justify-between border-t pt-4">
              <Button
                variant="ghost"
                size="sm"
                disabled={finishing}
                onClick={() => setStep("infra")}
              >
                <ArrowLeftIcon data-icon="inline-start" />
                Back
              </Button>
              <div className="flex items-center gap-2">
                <Button
                  variant="outline"
                  disabled={finishing}
                  onClick={() => onFinish("/")}
                >
                  Go to Dashboard
                </Button>
                <Button
                  disabled={finishing}
                  onClick={() => onFinish("/applications?create_project=1")}
                >
                  Create First Project
                  <ArrowRightIcon data-icon="inline-end" />
                </Button>
              </div>
            </div>
          </section>
        )}
      </main>
    </div>
  )
}
