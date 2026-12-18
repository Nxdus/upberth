"use client"

import * as React from "react"
import {
  ActivityIcon,
  BellIcon,
  BoxIcon,
  CopyIcon,
  CpuIcon,
  DatabaseIcon,
  FolderPlusIcon,
  GlobeIcon,
  HardDriveIcon,
  LogOutIcon,
  PlusIcon,
  RefreshCwIcon,
  ServerIcon,
  SettingsIcon,
  TerminalIcon,
  Trash2Icon,
} from "lucide-react"

import { AppDetailPanel } from "@/components/app-detail-panel"
import { AuthScreen } from "@/components/auth-screen"
import {
  BackupsPanel,
  ObservabilityPanel,
  ServicesPanel,
} from "@/components/ops-panels"
import { SettingsPanel } from "@/components/settings-panel"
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
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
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
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Separator } from "@/components/ui/separator"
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
  AuthState,
  BuildStrategy,
  EnrollTokenResponse,
  ProjectRecord,
  WorkspaceSummary,
} from "@/lib/api-types"
import type { ControlPlaneOverview, NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`
}

function formatUptime(secs: number): string {
  const days = Math.floor(secs / 86400)
  const hours = Math.floor((secs % 86400) / 3600)
  const mins = Math.floor((secs % 3600) / 60)
  if (days > 0) return `${days}d ${hours}h`
  if (hours > 0) return `${hours}h ${mins}m`
  return `${mins}m`
}

export function DashboardShell({
  initialOverview,
  initialAuth,
}: {
  initialOverview: ControlPlaneOverview
  initialAuth: AuthState
}) {
  const [overview, setOverview] =
    React.useState<ControlPlaneOverview>(initialOverview)
  const [auth, setAuth] = React.useState<AuthState>(initialAuth)
  const [nodes, setNodes] = React.useState<NodeSnapshot[]>(
    initialOverview.nodes
  )
  const [projects, setProjects] = React.useState<ProjectRecord[]>([])
  const [apps, setApps] = React.useState<ApplicationRecord[]>([])
  const [workspaces, setWorkspaces] = React.useState<WorkspaceSummary[]>([])
  const [newWsOpen, setNewWsOpen] = React.useState(false)
  const [newWsName, setNewWsName] = React.useState("")
  const [selectedAppId, setSelectedAppId] = React.useState<string | null>(null)
  const [refreshing, setRefreshing] = React.useState(false)

  // Dialog states
  const [enrollOpen, setEnrollOpen] = React.useState(false)
  const [enrollNameHint, setEnrollNameHint] = React.useState("")
  const [enrollResult, setEnrollResult] =
    React.useState<EnrollTokenResponse | null>(null)

  const [projectOpen, setProjectOpen] = React.useState(false)
  const [projectName, setProjectName] = React.useState("")
  const [projectDesc, setProjectDesc] = React.useState("")

  const [appOpen, setAppOpen] = React.useState(false)
  const [appName, setAppName] = React.useState("")
  const [appProjectId, setAppProjectId] = React.useState("")
  const [appNodeId, setAppNodeId] = React.useState("none")
  const [appStrategy, setAppStrategy] =
    React.useState<BuildStrategy>("dockerfile")
  const [appGitRepo, setAppGitRepo] = React.useState("")
  const [appGitBranch, setAppGitBranch] = React.useState("main")
  const [appImage, setAppImage] = React.useState("")
  const [appPort, setAppPort] = React.useState("3000")

  const fetchWorkspaceData = React.useCallback(async () => {
    const [ovRes, nodesRes, projRes, appsRes, wsRes] = await Promise.all([
      fetch("/api/overview", { cache: "no-store" }),
      fetch("/api/upberth/workspace/nodes", { cache: "no-store" }),
      fetch("/api/upberth/projects", { cache: "no-store" }),
      fetch("/api/upberth/applications", { cache: "no-store" }),
      fetch("/api/upberth/workspaces", { cache: "no-store" }),
    ])

    if (ovRes.ok) {
      const nextOv = (await ovRes.json()) as ControlPlaneOverview
      setOverview(nextOv)
    }
    if (nodesRes.ok) {
      const n = (await nodesRes.json()) as { nodes: NodeSnapshot[] }
      setNodes(n.nodes)
    }
    if (projRes.ok) {
      const p = (await projRes.json()) as { projects: ProjectRecord[] }
      setProjects(p.projects)
      setAppProjectId((prev) => prev || p.projects[0]?.id || "")
    }
    if (appsRes.ok) {
      const a = (await appsRes.json()) as {
        applications: ApplicationRecord[]
      }
      setApps(a.applications)
      setSelectedAppId((prev) => prev ?? a.applications[0]?.id ?? null)
    }
    if (wsRes.ok) {
      const w = (await wsRes.json()) as { workspaces: WorkspaceSummary[] }
      setWorkspaces(w.workspaces)
    }
  }, [])

  const loadWorkspaceData = React.useCallback(async () => {
    setRefreshing(true)
    try {
      await fetchWorkspaceData()
    } finally {
      setRefreshing(false)
    }
  }, [fetchWorkspaceData])

  React.useEffect(() => {
    if (!auth.user) return
    let active = true
    ;(async () => {
      if (active) await fetchWorkspaceData()
    })()
    return () => {
      active = false
    }
  }, [auth.user, fetchWorkspaceData])

  if (!overview.reachable) {
    return (
      <div className="mx-auto flex min-h-svh w-full max-w-2xl flex-col justify-center gap-4 px-6">
        <Alert variant="destructive">
          <ActivityIcon />
          <AlertTitle>Control Plane unreachable</AlertTitle>
          <AlertDescription>
            Start <code className="font-mono">cargo run -p upberth-server</code>{" "}
            so the dashboard can connect to{" "}
            <code className="font-mono">{overview.apiUrl}</code>.
          </AlertDescription>
        </Alert>
        <Button variant="outline" onClick={() => window.location.reload()}>
          <RefreshCwIcon data-icon="inline-start" />
          Retry connection
        </Button>
      </div>
    )
  }

  if (!auth.user) {
    return (
      <AuthScreen
        initialized={auth.initialized}
        onAuthenticated={(next) => setAuth(next)}
      />
    )
  }

  async function handleLogout() {
    await fetch("/api/upberth/auth/logout", { method: "POST" })
    setAuth({ initialized: true, user: null, workspace: null })
  }

  async function handleSwitchWorkspace(workspaceId: string) {
    const res = await fetch(`/api/upberth/workspaces/${workspaceId}/switch`, {
      method: "POST",
    })
    if (res.ok) {
      const nextAuth = (await res.json()) as AuthState
      setAuth(nextAuth)
      setSelectedAppId(null)
      await fetchWorkspaceData()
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
      await handleSwitchWorkspace(created.id)
    }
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
    }
  }

  async function handleCreateProject(e: React.FormEvent) {
    e.preventDefault()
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
    }
  }

  async function handleCreateApp(e: React.FormEvent) {
    e.preventDefault()
    const res = await fetch("/api/upberth/applications", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        project_id: appProjectId,
        node_id: appNodeId === "none" ? null : appNodeId,
        name: appName.trim(),
        build_strategy: appStrategy,
        git_repository:
          appStrategy === "prebuilt_image" ? null : appGitRepo.trim(),
        git_branch:
          appStrategy === "prebuilt_image" ? null : appGitBranch.trim(),
        image: appStrategy === "prebuilt_image" ? appImage.trim() : null,
        container_port: Number(appPort) || 3000,
      }),
    })
    if (res.ok) {
      const created = (await res.json()) as ApplicationRecord
      setApps((prev) => [created, ...prev])
      setSelectedAppId(created.id)
      setAppName("")
      setAppGitRepo("")
      setAppImage("")
      setAppOpen(false)
    }
  }

  const onlineNodes = nodes.filter((n) => n.status === "online").length
  const selectedApp = apps.find((a) => a.id === selectedAppId) ?? null

  return (
    <div className="mx-auto flex min-h-svh w-full max-w-6xl flex-col gap-6 px-6 py-8">
      <header className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-col gap-1">
          <div className="flex items-center gap-2">
            <h1 className="font-heading text-xl font-semibold tracking-tight">
              Upberth
            </h1>
            <Badge variant="outline">
              {auth.workspace?.name ?? "Personal"}
            </Badge>
            <Badge variant="secondary">v0.1.0</Badge>
          </div>
          <p className="text-xs text-muted-foreground">
            Signed in as {auth.user.email} ({auth.workspace?.role ?? "owner"})
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {workspaces.length > 0 && (
            <Select
              value={auth.workspace?.id ?? ""}
              onValueChange={(v) => {
                if (v && v !== auth.workspace?.id) {
                  void handleSwitchWorkspace(v)
                }
              }}
            >
              <SelectTrigger size="sm" className="w-44">
                <SelectValue placeholder="Workspace" />
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  {workspaces.map((w) => (
                    <SelectItem key={w.id} value={w.id}>
                      {w.name} ({w.role})
                    </SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
          )}
          <Dialog open={newWsOpen} onOpenChange={setNewWsOpen}>
            <DialogTrigger
              render={
                <Button variant="outline" size="sm">
                  <PlusIcon data-icon="inline-start" />
                  Workspace
                </Button>
              }
            />
            <DialogContent>
              <DialogHeader>
                <DialogTitle>Create Team Workspace</DialogTitle>
                <DialogDescription>
                  Isolate nodes, projects, secrets, and RBAC members per
                  workspace.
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
                  <Button type="submit" size="sm">
                    Create Workspace
                  </Button>
                </DialogFooter>
              </form>
            </DialogContent>
          </Dialog>
          <Button
            variant="outline"
            size="sm"
            onClick={() => void loadWorkspaceData()}
            disabled={refreshing}
          >
            <RefreshCwIcon data-icon="inline-start" />
            {refreshing ? "Syncing..." : "Refresh"}
          </Button>
          <Button variant="ghost" size="sm" onClick={handleLogout}>
            <LogOutIcon data-icon="inline-start" />
            Sign out
          </Button>
        </div>
      </header>

      <Separator />

      <section className="grid gap-4 sm:grid-cols-3">
        <Card>
          <CardHeader>
            <CardTitle>Control Plane</CardTitle>
            <CardDescription>Rust Axum API &amp; WS Hub</CardDescription>
            <CardAction>
              <Badge variant="default">Online</Badge>
            </CardAction>
          </CardHeader>
          <CardContent className="flex items-center justify-between text-xs">
            <span className="text-muted-foreground">Database</span>
            <Badge variant="outline">
              <DatabaseIcon data-icon="inline-start" />
              {overview.health?.database ?? "unknown"}
            </Badge>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>Managed Nodes</CardTitle>
            <CardDescription>Live WebSocket agents</CardDescription>
            <CardAction>
              <ServerIcon className="text-muted-foreground" />
            </CardAction>
          </CardHeader>
          <CardContent className="text-xl font-semibold tabular-nums">
            {onlineNodes}{" "}
            <span className="text-xs font-normal text-muted-foreground">
              / {nodes.length} online
            </span>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>Applications</CardTitle>
            <CardDescription>Caddy Auto-HTTPS &amp; Docker</CardDescription>
            <CardAction>
              <GlobeIcon className="text-muted-foreground" />
            </CardAction>
          </CardHeader>
          <CardContent className="text-xl font-semibold tabular-nums">
            {apps.length}{" "}
            <span className="text-xs font-normal text-muted-foreground">
              in {projects.length} project(s)
            </span>
          </CardContent>
        </Card>
      </section>

      <Tabs defaultValue="applications">
        <TabsList className="flex-wrap">
          <TabsTrigger value="applications">
            <BoxIcon data-icon="inline-start" />
            Applications ({apps.length})
          </TabsTrigger>
          <TabsTrigger value="nodes">
            <ServerIcon data-icon="inline-start" />
            Nodes ({nodes.length})
          </TabsTrigger>
          <TabsTrigger value="services">
            <DatabaseIcon data-icon="inline-start" />
            Services
          </TabsTrigger>
          <TabsTrigger value="backups">
            <HardDriveIcon data-icon="inline-start" />
            Backups
          </TabsTrigger>
          <TabsTrigger value="observability">
            <BellIcon data-icon="inline-start" />
            Observability &amp; Alerts
          </TabsTrigger>
          <TabsTrigger value="settings">
            <SettingsIcon data-icon="inline-start" />
            Settings
          </TabsTrigger>
        </TabsList>

        <TabsContent value="applications" className="flex flex-col gap-4 pt-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-xs text-muted-foreground">
              Create a project, attach a target node, configure encrypted env
              vars, and deploy.
            </span>

            <div className="flex items-center gap-2">
              <Dialog open={projectOpen} onOpenChange={setProjectOpen}>
                <DialogTrigger
                  render={
                    <Button size="sm" variant="outline">
                      <FolderPlusIcon data-icon="inline-start" />
                      New Project
                    </Button>
                  }
                />
                <DialogContent>
                  <DialogHeader>
                    <DialogTitle>Create Project</DialogTitle>
                    <DialogDescription>
                      Projects group applications and a default production
                      environment.
                    </DialogDescription>
                  </DialogHeader>
                  <form
                    onSubmit={handleCreateProject}
                    className="flex flex-col gap-4"
                  >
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
                      <Button type="submit" size="sm">
                        Create Project
                      </Button>
                    </DialogFooter>
                  </form>
                </DialogContent>
              </Dialog>

              <Dialog open={appOpen} onOpenChange={setAppOpen}>
                <DialogTrigger
                  render={
                    <Button size="sm" disabled={projects.length === 0}>
                      <PlusIcon data-icon="inline-start" />
                      New Application
                    </Button>
                  }
                />
                <DialogContent className="sm:max-w-md">
                  <DialogHeader>
                    <DialogTitle>Create Application</DialogTitle>
                    <DialogDescription>
                      Deploy from Git (Dockerfile / Compose) or a prebuilt
                      container image.
                    </DialogDescription>
                  </DialogHeader>
                  <form
                    onSubmit={handleCreateApp}
                    className="flex flex-col gap-4"
                  >
                    <FieldGroup>
                      <Field>
                        <FieldLabel htmlFor="app-name">Name</FieldLabel>
                        <Input
                          id="app-name"
                          required
                          placeholder="api-server"
                          value={appName}
                          onChange={(e) => setAppName(e.target.value)}
                        />
                      </Field>

                      <Field>
                        <FieldLabel>Project</FieldLabel>
                        <Select
                          value={appProjectId}
                          onValueChange={(v) => setAppProjectId(v ?? "")}
                        >
                          <SelectTrigger className="w-full">
                            <SelectValue placeholder="Select project" />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectGroup>
                              {projects.map((p) => (
                                <SelectItem key={p.id} value={p.id}>
                                  {p.name}
                                </SelectItem>
                              ))}
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                      </Field>

                      <Field>
                        <FieldLabel>Build Strategy</FieldLabel>
                        <Select
                          value={appStrategy}
                          onValueChange={(v) =>
                            setAppStrategy(
                              (v as BuildStrategy) ?? "dockerfile"
                            )
                          }
                        >
                          <SelectTrigger className="w-full">
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectGroup>
                              <SelectItem value="dockerfile">
                                Dockerfile (Git)
                              </SelectItem>
                              <SelectItem value="compose">
                                Docker Compose (Git)
                              </SelectItem>
                              <SelectItem value="prebuilt_image">
                                Prebuilt Docker Image
                              </SelectItem>
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                      </Field>

                      {appStrategy === "prebuilt_image" ? (
                        <Field>
                          <FieldLabel htmlFor="app-img">Image</FieldLabel>
                          <Input
                            id="app-img"
                            required
                            placeholder="nginx:alpine"
                            className="font-mono"
                            value={appImage}
                            onChange={(e) => setAppImage(e.target.value)}
                          />
                        </Field>
                      ) : (
                        <>
                          <Field>
                            <FieldLabel htmlFor="app-repo">
                              Git Repository URL
                            </FieldLabel>
                            <Input
                              id="app-repo"
                              required
                              placeholder="https://github.com/org/repo.git"
                              className="font-mono"
                              value={appGitRepo}
                              onChange={(e) => setAppGitRepo(e.target.value)}
                            />
                          </Field>
                          <Field>
                            <FieldLabel htmlFor="app-branch">Branch</FieldLabel>
                            <Input
                              id="app-branch"
                              placeholder="main"
                              className="font-mono"
                              value={appGitBranch}
                              onChange={(e) => setAppGitBranch(e.target.value)}
                            />
                          </Field>
                        </>
                      )}

                      <div className="grid grid-cols-2 gap-3">
                        <Field>
                          <FieldLabel>Target Node</FieldLabel>
                          <Select
                            value={appNodeId}
                            onValueChange={(v) => setAppNodeId(v ?? "none")}
                          >
                            <SelectTrigger className="w-full">
                              <SelectValue placeholder="Unassigned" />
                            </SelectTrigger>
                            <SelectContent>
                              <SelectGroup>
                                <SelectItem value="none">Unassigned</SelectItem>
                                {nodes.map((n) => (
                                  <SelectItem key={n.node_id} value={n.node_id}>
                                    {n.node_name}
                                  </SelectItem>
                                ))}
                              </SelectGroup>
                            </SelectContent>
                          </Select>
                        </Field>

                        <Field>
                          <FieldLabel htmlFor="app-port">
                            Container Port
                          </FieldLabel>
                          <Input
                            id="app-port"
                            type="number"
                            min={1}
                            max={65535}
                            value={appPort}
                            onChange={(e) => setAppPort(e.target.value)}
                          />
                        </Field>
                      </div>
                    </FieldGroup>
                    <DialogFooter>
                      <Button type="submit" size="sm">
                        Create Application
                      </Button>
                    </DialogFooter>
                  </form>
                </DialogContent>
              </Dialog>
            </div>
          </div>

          {apps.length === 0 ? (
            <Empty className="border">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <BoxIcon />
                </EmptyMedia>
                <EmptyTitle>No applications yet</EmptyTitle>
                <EmptyDescription>
                  Create a project first, then add an application to deploy via
                  Dockerfile, Compose, or a Docker image.
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <div className="grid gap-4 lg:grid-cols-4">
              <Card className="lg:col-span-1">
                <CardHeader>
                  <CardTitle>Apps</CardTitle>
                </CardHeader>
                <CardContent className="flex flex-col gap-1">
                  {apps.map((app) => (
                    <button
                      key={app.id}
                      type="button"
                      onClick={() => setSelectedAppId(app.id)}
                      className={cn(
                        "flex items-center justify-between border px-3 py-2 text-left text-xs transition-colors hover:bg-muted",
                        selectedAppId === app.id && "border-primary bg-muted"
                      )}
                    >
                      <span className="truncate font-medium">{app.name}</span>
                      <Badge variant="outline">{app.build_strategy}</Badge>
                    </button>
                  ))}
                </CardContent>
              </Card>

              <div className="lg:col-span-3">
                {selectedApp && (
                  <AppDetailPanel
                    key={selectedApp.id}
                    app={selectedApp}
                    onAppDeleted={(deletedId) => {
                      setApps((prev) => prev.filter((a) => a.id !== deletedId))
                      setSelectedAppId(null)
                    }}
                  />
                )}
              </div>
            </div>
          )}
        </TabsContent>

        <TabsContent value="nodes" className="flex flex-col gap-4 pt-3">
          <div className="flex items-center justify-between gap-2">
            <span className="text-xs text-muted-foreground">
              Nodes connect outbound over WebSocket using one-time enrollment
              tokens.
            </span>

            <Dialog
              open={enrollOpen}
              onOpenChange={(open) => {
                setEnrollOpen(open)
                if (!open) setEnrollResult(null)
              }}
            >
              <DialogTrigger
                render={
                  <Button size="sm">
                    <PlusIcon data-icon="inline-start" />
                    Enroll Node
                  </Button>
                }
              />
              <DialogContent className="sm:max-w-lg">
                <DialogHeader>
                  <DialogTitle>Enroll Managed Node</DialogTitle>
                  <DialogDescription>
                    Mint a 15-minute single-use token to register a remote Linux
                    server running upberth-agent.
                  </DialogDescription>
                </DialogHeader>

                {enrollResult ? (
                  <div className="flex flex-col gap-3">
                    <pre className="overflow-x-auto bg-muted p-3 font-mono text-xs break-all whitespace-pre-wrap">
                      {enrollResult.command}
                    </pre>
                    <DialogFooter>
                      <Button
                        size="sm"
                        onClick={() =>
                          navigator.clipboard.writeText(enrollResult.command)
                        }
                      >
                        <CopyIcon data-icon="inline-start" />
                        Copy Command
                      </Button>
                    </DialogFooter>
                  </div>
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
                      <Button type="submit" size="sm">
                        Generate Enrollment Token
                      </Button>
                    </DialogFooter>
                  </form>
                )}
              </DialogContent>
            </Dialog>
          </div>

          <Card>
            <CardContent className="pt-4">
              {nodes.length === 0 ? (
                <Empty className="border">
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
                    <pre className="w-full overflow-x-auto bg-muted p-3 text-left font-mono text-xs">
                      cargo run -p upberth-agent
                    </pre>
                  </EmptyContent>
                </Empty>
              ) : (
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Node</TableHead>
                      <TableHead>Status</TableHead>
                      <TableHead>Platform</TableHead>
                      <TableHead>Capabilities</TableHead>
                      <TableHead>CPU</TableHead>
                      <TableHead>Memory</TableHead>
                      <TableHead>Uptime</TableHead>
                      <TableHead className="w-24" />
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {nodes.map((node) => (
                      <TableRow key={node.node_id}>
                        <TableCell>
                          <div className="flex flex-col">
                            <span className="font-medium">
                              {node.node_name}
                            </span>
                            <span className="font-mono text-xs text-muted-foreground">
                              {node.hostname}
                            </span>
                          </div>
                        </TableCell>
                        <TableCell>
                          <Badge
                            variant={
                              node.status === "online" ? "default" : "secondary"
                            }
                          >
                            {node.status}
                          </Badge>
                        </TableCell>
                        <TableCell className="font-mono text-xs">
                          {node.os}/{node.arch}
                        </TableCell>
                        <TableCell>
                          <div className="flex flex-wrap gap-1">
                            {node.capabilities.docker && (
                              <Badge variant="outline">Docker</Badge>
                            )}
                            {node.capabilities.compose && (
                              <Badge variant="outline">Compose</Badge>
                            )}
                            {node.capabilities.caddy && (
                              <Badge variant="outline">Caddy</Badge>
                            )}
                          </div>
                        </TableCell>
                        <TableCell className="font-mono text-xs tabular-nums">
                          {node.metrics ? (
                            <span className="inline-flex items-center gap-1">
                              <CpuIcon className="size-3 text-muted-foreground" />
                              {node.metrics.cpu_usage_percent.toFixed(1)}%
                            </span>
                          ) : (
                            "—"
                          )}
                        </TableCell>
                        <TableCell className="font-mono text-xs tabular-nums">
                          {node.metrics
                            ? `${formatGiB(node.metrics.memory_used_bytes)} / ${formatGiB(node.metrics.memory_total_bytes)}`
                            : "—"}
                        </TableCell>
                        <TableCell className="font-mono text-xs tabular-nums">
                          {node.metrics
                            ? formatUptime(node.metrics.uptime_secs)
                            : "—"}
                        </TableCell>
                        <TableCell>
                          <Button
                            size="xs"
                            variant="outline"
                            disabled={node.status !== "online"}
                            onClick={async () => {
                              await fetch(
                                `/api/upberth/nodes/${node.node_id}/prune`,
                                {
                                  method: "POST",
                                  headers: {
                                    "Content-Type": "application/json",
                                  },
                                  body: JSON.stringify({
                                    include_build_cache: true,
                                  }),
                                }
                              )
                            }}
                          >
                            <Trash2Icon data-icon="inline-start" />
                            Prune
                          </Button>
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              )}
            </CardContent>
          </Card>
        </TabsContent>

        <TabsContent value="services" className="pt-3">
          <ServicesPanel nodes={nodes} />
        </TabsContent>

        <TabsContent value="backups" className="pt-3">
          <BackupsPanel />
        </TabsContent>

        <TabsContent value="observability" className="pt-3">
          <ObservabilityPanel nodes={nodes} />
        </TabsContent>

        <TabsContent value="settings" className="pt-3">
          <SettingsPanel key={auth.workspace?.id ?? "default"} />
        </TabsContent>
      </Tabs>
    </div>
  )
}
