"use client"

import * as React from "react"
import { useRouter } from "next/navigation"
import {
  CheckCircle2Icon,
  ExternalLinkIcon,
  GitBranchIcon,
  PlusIcon,
  RefreshCwIcon,
  Trash2Icon,
} from "lucide-react"

import { TableRowsSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { useLiveInvalidation } from "@/components/live-events"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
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
import { Field, FieldDescription, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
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
import type {
  CreateGitHubManifestResponse,
  GitHubConnectionPublic,
} from "@/lib/api-types"

function formatShortDate(iso: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return "—"
  return d.toLocaleDateString([], {
    month: "short",
    day: "numeric",
    year: "numeric",
  })
}

export function GitSourcesSection({
  onConnectionsChanged,
}: {
  onConnectionsChanged?: () => void
}) {
  const router = useRouter()
  const [connections, setConnections] = React.useState<GitHubConnectionPublic[]>([])
  const [loading, setLoading] = React.useState(true)
  const [callbackStatus, setCallbackStatus] = React.useState<string | null>(
    null
  )
  const [pendingInstallConn, setPendingInstallConn] =
    React.useState<GitHubConnectionPublic | null>(null)

  const [connectOpen, setConnectOpen] = React.useState(false)
  const [connectTab, setConnectTab] = React.useState<"app" | "pat">("app")

  // GitHub App manifest form state
  const [appName, setAppName] = React.useState("")
  const [appOrg, setAppOrg] = React.useState("")
  const [creatingApp, setCreatingApp] = React.useState(false)

  // PAT form state
  const [patToken, setPatToken] = React.useState("")
  const [patName, setPatName] = React.useState("")
  const [connectingPat, setConnectingPat] = React.useState(false)
  const [patError, setPatError] = React.useState<string | null>(null)

  // Sync / disconnect state
  const [syncingId, setSyncingId] = React.useState<string | null>(null)
  const [deleteTarget, setDeleteTarget] =
    React.useState<GitHubConnectionPublic | null>(null)
  const [deleting, setDeleting] = React.useState(false)

  const handledCallbackRef = React.useRef(false)

  const loadConnections = React.useCallback(async () => {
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
      setLoading(false)
    }
  }, [])

  React.useEffect(() => {
    void loadConnections()
  }, [loadConnections])

  useLiveInvalidation(["settings"], () => {
    void loadConnections()
  })

  // Handle GitHub App Manifest & Installation callback redirects
  React.useEffect(() => {
    if (handledCallbackRef.current) return
    if (typeof window === "undefined") return

    const params = new URLSearchParams(window.location.search)
    const code = params.get("code")
    const state = params.get("state")
    const installationId = params.get("installation_id")
    const connectionId = params.get("connection_id")

    if (!code && !installationId) return
    handledCallbackRef.current = true

    // Clean query string immediately so refresh doesn't replay the callback
    window.history.replaceState({}, "", window.location.pathname)

    ;(async () => {
      setCallbackStatus(
        code
          ? "Registering GitHub App and forwarding to repository selection…"
          : "Finalizing GitHub App installation…"
      )
      let redirecting = false
      try {
        if (code) {
          const res = await fetch("/api/upberth/github/app/exchange", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ code, state }),
          })
          const data = await res.json().catch(() => ({}))
          if (!res.ok) {
            toast.add({
              type: "error",
              title: "GitHub App setup failed",
              description: (data as { error?: string }).error,
            })
            return
          }
          const created = data as GitHubConnectionPublic
          if (created.install_url) {
            redirecting = true
            setCallbackStatus(
              "GitHub App created — redirecting to GitHub to choose repositories…"
            )
            window.location.assign(created.install_url)
            return
          }
          setPendingInstallConn(created)
          await loadConnections()
          onConnectionsChanged?.()
        } else if (installationId) {
          const targetConnId = connectionId || state
          if (targetConnId) {
            const res = await fetch(
              `/api/upberth/github/connections/${targetConnId}/installation`,
              {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({
                  installation_id: Number(installationId),
                }),
              }
            )
            if (res.ok) {
              setPendingInstallConn(null)
              toast.add({
                type: "success",
                title: "GitHub connected",
                description:
                  "Repositories are ready to import when creating an application.",
              })
              const returnTarget = window.sessionStorage.getItem(
                "upberth_github_return"
              )
              if (returnTarget === "create_app") {
                window.sessionStorage.removeItem("upberth_github_return")
                router.push("/applications?create_app=1")
                return
              }
              if (returnTarget === "onboarding") {
                window.sessionStorage.removeItem("upberth_github_return")
                router.push("/onboarding?step=github")
                return
              }
              await loadConnections()
              onConnectionsChanged?.()
              return
            }
          }
          await loadConnections()
          onConnectionsChanged?.()
        }
      } finally {
        if (!redirecting) {
          setCallbackStatus(null)
        }
      }
    })()
  }, [loadConnections, onConnectionsChanged, router])

  async function handleStartGitHubAppManifest(e: React.FormEvent) {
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

      // Official GitHub App Manifest flow requires an HTML form POST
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
          (data as { error?: string }).error ?? "Failed to verify GitHub token"
        )
        return
      }
      const created = data as GitHubConnectionPublic
      setPatToken("")
      setPatName("")
      setConnectOpen(false)
      toast.add({
        type: "success",
        title: "GitHub connected",
        description: `Connected as @${created.account_login}`,
      })
      await loadConnections()
      onConnectionsChanged?.()
    } finally {
      setConnectingPat(false)
    }
  }

  async function handleSyncInstallation(conn: GitHubConnectionPublic) {
    setSyncingId(conn.id)
    try {
      const res = await fetch(`/api/upberth/github/connections/${conn.id}/sync`, {
        method: "POST",
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Installation not found yet",
          description: (data as { error?: string }).error,
        })
        return
      }
      setPendingInstallConn(null)
      toast.add({
        type: "success",
        title: "GitHub App synced",
        description: "Repository access is active.",
      })
      await loadConnections()
      onConnectionsChanged?.()
    } finally {
      setSyncingId(null)
    }
  }

  async function handleDisconnect() {
    if (!deleteTarget) return
    setDeleting(true)
    try {
      const res = await fetch(
        `/api/upberth/github/connections/${deleteTarget.id}`,
        { method: "DELETE" }
      )
      if (res.ok) {
        toast.add({
          type: "success",
          title: "GitHub disconnected",
          description: deleteTarget.name,
        })
        setDeleteTarget(null)
        await loadConnections()
        onConnectionsChanged?.()
      } else {
        toast.add({ type: "error", title: "Failed to disconnect GitHub" })
      }
    } finally {
      setDeleting(false)
    }
  }

  return (
    <>
      <Card>
        <CardHeader>
          <CardTitle>GitHub Connections</CardTitle>
          <CardDescription>
            Connect GitHub to browse repositories, select branches, and clone
            private repos directly when creating applications.
          </CardDescription>
          <CardAction>
            <Button size="sm" onClick={() => setConnectOpen(true)}>
              <PlusIcon data-icon="inline-start" />
              Connect GitHub
            </Button>
          </CardAction>
        </CardHeader>

        <CardContent className="gap-4">
          {callbackStatus && (
            <Alert>
              <Spinner />
              <AlertTitle>Connecting GitHub…</AlertTitle>
              <AlertDescription>{callbackStatus}</AlertDescription>
            </Alert>
          )}

          {pendingInstallConn && pendingInstallConn.install_url && (
            <Alert>
              <CheckCircle2Icon />
              <AlertTitle>
                Finish setup: Install {pendingInstallConn.name} on GitHub
              </AlertTitle>
              <AlertDescription className="mt-2 flex flex-wrap items-center gap-2">
                <span>
                  Choose which repositories this GitHub App can read and deploy.
                </span>
                <Button
                  size="sm"
                  render={
                    <a
                      href={pendingInstallConn.install_url}
                      target="_self"
                      rel="noreferrer"
                    />
                  }
                >
                  Install on GitHub
                  <ExternalLinkIcon data-icon="inline-end" />
                </Button>
              </AlertDescription>
            </Alert>
          )}

          {!loading && connections.length === 0 ? (
            <Empty>
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <GitBranchIcon />
                </EmptyMedia>
                <EmptyTitle>No GitHub account connected</EmptyTitle>
                <EmptyDescription>
                  Link a GitHub App or Personal Access Token to import
                  repositories like Vercel.
                </EmptyDescription>
              </EmptyHeader>
              <EmptyContent>
                <Button onClick={() => setConnectOpen(true)}>
                  <PlusIcon data-icon="inline-start" />
                  Connect GitHub
                </Button>
              </EmptyContent>
            </Empty>
          ) : (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Account</TableHead>
                  <TableHead>Method</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead>Added</TableHead>
                  <TableHead className="text-right">Actions</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {loading && connections.length === 0 ? (
                  <TableRowsSkeleton
                    columns={["avatar", "badge", "status", "mono", "action"]}
                    rows={2}
                  />
                ) : (
                  connections.map((conn) => (
                    <TableRow key={conn.id}>
                      <TableCell>
                        <div className="flex items-center gap-2.5">
                          <Avatar className="size-7">
                            {conn.account_avatar_url && (
                              <AvatarImage
                                src={conn.account_avatar_url}
                                alt={conn.account_login}
                              />
                            )}
                            <AvatarFallback className="text-xs font-medium">
                              {conn.account_login.slice(0, 2).toUpperCase()}
                            </AvatarFallback>
                          </Avatar>
                          <div className="flex min-w-0 flex-col">
                            <span className="truncate font-medium">
                              {conn.name}
                            </span>
                            <span className="truncate font-mono text-xs text-muted-foreground">
                              @{conn.account_login}
                            </span>
                          </div>
                        </div>
                      </TableCell>
                      <TableCell>
                        <Badge variant="outline">
                          {conn.kind === "github_app" ? "GitHub App" : "PAT"}
                        </Badge>
                      </TableCell>
                      <TableCell>
                        <StatusIndicator
                          status={conn.status === "ready" ? "online" : "queued"}
                          label={
                            conn.status === "ready"
                              ? "Ready"
                              : "Pending Install"
                          }
                        />
                      </TableCell>
                      <TableCell className="font-mono text-xs text-muted-foreground">
                        {formatShortDate(conn.created_at)}
                      </TableCell>
                      <TableCell className="text-right">
                        <div className="flex items-center justify-end gap-1.5">
                          {conn.kind === "github_app" &&
                            conn.install_url &&
                            (conn.status === "pending_install" ? (
                              <Button
                                size="sm"
                                variant="default"
                                render={
                                  <a
                                    href={conn.install_url}
                                    target="_self"
                                    rel="noreferrer"
                                  />
                                }
                              >
                                Install on GitHub
                                <ExternalLinkIcon data-icon="inline-end" />
                              </Button>
                            ) : (
                              <Tooltip>
                                <TooltipTrigger
                                  render={
                                    <Button
                                      size="icon-sm"
                                      variant="ghost"
                                      aria-label="Manage Repos"
                                      render={
                                        <a
                                          href={conn.install_url}
                                          target="_self"
                                          rel="noreferrer"
                                        />
                                      }
                                    />
                                  }
                                >
                                  <ExternalLinkIcon />
                                </TooltipTrigger>
                                <TooltipContent>Manage Repos</TooltipContent>
                              </Tooltip>
                            ))}
                          {conn.kind === "github_app" && (
                            <Tooltip>
                              <TooltipTrigger
                                render={
                                  <Button
                                    size="icon-sm"
                                    variant="ghost"
                                    aria-label="Sync installation from GitHub"
                                    disabled={syncingId === conn.id}
                                    onClick={() =>
                                      void handleSyncInstallation(conn)
                                    }
                                  />
                                }
                              >
                                <RefreshCwIcon
                                  className={
                                    syncingId === conn.id ? "animate-spin" : ""
                                  }
                                />
                              </TooltipTrigger>
                              <TooltipContent>
                                Sync installation from GitHub
                              </TooltipContent>
                            </Tooltip>
                          )}
                          <Tooltip>
                            <TooltipTrigger
                              render={
                                <Button
                                  size="icon-sm"
                                  variant="ghost"
                                  aria-label="Disconnect"
                                  onClick={() => setDeleteTarget(conn)}
                                />
                              }
                            >
                              <Trash2Icon className="text-destructive" />
                            </TooltipTrigger>
                            <TooltipContent>Disconnect</TooltipContent>
                          </Tooltip>
                        </div>
                      </TableCell>
                    </TableRow>
                  ))
                )}
              </TableBody>
            </Table>
          )}
        </CardContent>
      </Card>

      {/* Connect GitHub Dialog */}
      <Dialog
        open={connectOpen}
        onOpenChange={(open) => {
          setConnectOpen(open)
          if (!open) setPatError(null)
        }}
      >
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Connect GitHub</DialogTitle>
            <DialogDescription>
              Import public or private repositories with one click using a
              GitHub App or a Personal Access Token.
            </DialogDescription>
          </DialogHeader>

          <Tabs
            value={connectTab}
            onValueChange={(v) => setConnectTab((v as "app" | "pat") ?? "app")}
          >
            <TabsList variant="line" className="w-full justify-start border-b">
              <TabsTrigger value="app">GitHub App</TabsTrigger>
              <TabsTrigger value="pat">Personal Access Token</TabsTrigger>
            </TabsList>

            <TabsContent value="app" className="pt-4">
              <form
                onSubmit={handleStartGitHubAppManifest}
                className="flex flex-col gap-4"
              >
                <p className="text-xs text-muted-foreground">
                  Creates a private GitHub App owned by your account using
                  GitHub&apos;s App Manifest flow — no manual env vars needed.
                  You can pick exact repositories on the next screen.
                </p>
                <FieldGroup>
                  <Field>
                    <FieldLabel htmlFor="gh-app-name">
                      App Name (optional)
                    </FieldLabel>
                    <Input
                      id="gh-app-name"
                      placeholder="upberth-my-server"
                      className="font-mono"
                      value={appName}
                      onChange={(e) => setAppName(e.target.value)}
                    />
                    <FieldDescription>
                      Leave blank to auto-generate a unique name.
                    </FieldDescription>
                  </Field>
                  <Field>
                    <FieldLabel htmlFor="gh-app-org">
                      GitHub Organization (optional)
                    </FieldLabel>
                    <Input
                      id="gh-app-org"
                      placeholder="Leave blank for personal account"
                      className="font-mono"
                      value={appOrg}
                      onChange={(e) => setAppOrg(e.target.value)}
                    />
                  </Field>
                </FieldGroup>
                <DialogFooter>
                  <Button
                    type="button"
                    variant="outline"
                    onClick={() => setConnectOpen(false)}
                  >
                    Cancel
                  </Button>
                  <Button type="submit" disabled={creatingApp}>
                    {creatingApp && <Spinner data-icon="inline-start" />}
                    {creatingApp
                      ? "Redirecting…"
                      : "Create & Connect GitHub App"}
                    <ExternalLinkIcon data-icon="inline-end" />
                  </Button>
                </DialogFooter>
              </form>
            </TabsContent>

            <TabsContent value="pat" className="pt-4">
              <form onSubmit={handleConnectPat} className="flex flex-col gap-4">
                {patError && (
                  <Alert variant="destructive">
                    <AlertTitle>Token verification failed</AlertTitle>
                    <AlertDescription>{patError}</AlertDescription>
                  </Alert>
                )}
                <p className="text-xs text-muted-foreground">
                  Fastest way to test locally. Encrypted with AES-256-GCM at
                  rest.{" "}
                  <a
                    href="https://github.com/settings/tokens/new?scopes=repo&description=Upberth"
                    target="_blank"
                    rel="noreferrer"
                    className="underline underline-offset-2 hover:text-foreground"
                  >
                    Generate a token on GitHub
                  </a>
                  .
                </p>
                <FieldGroup>
                  <Field>
                    <FieldLabel htmlFor="gh-pat-token">
                      Personal Access Token
                    </FieldLabel>
                    <Input
                      id="gh-pat-token"
                      type="password"
                      required
                      placeholder="ghp_... or github_pat_..."
                      className="font-mono"
                      value={patToken}
                      onChange={(e) => setPatToken(e.target.value)}
                    />
                    <FieldDescription>
                      Needs <code className="font-mono">repo</code> (classic) or{" "}
                      <code className="font-mono">Contents: Read</code>{" "}
                      (fine-grained).
                    </FieldDescription>
                  </Field>
                  <Field>
                    <FieldLabel htmlFor="gh-pat-name">
                      Label (optional)
                    </FieldLabel>
                    <Input
                      id="gh-pat-name"
                      placeholder="My Personal GitHub"
                      value={patName}
                      onChange={(e) => setPatName(e.target.value)}
                    />
                  </Field>
                </FieldGroup>
                <DialogFooter>
                  <Button
                    type="button"
                    variant="outline"
                    onClick={() => setConnectOpen(false)}
                  >
                    Cancel
                  </Button>
                  <Button type="submit" disabled={connectingPat}>
                    {connectingPat && <Spinner data-icon="inline-start" />}
                    {connectingPat ? "Verifying…" : "Verify & Connect"}
                  </Button>
                </DialogFooter>
              </form>
            </TabsContent>
          </Tabs>
        </DialogContent>
      </Dialog>

      {/* Disconnect confirmation */}
      <AlertDialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => {
          if (!open) setDeleteTarget(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Disconnect GitHub?</AlertDialogTitle>
            <AlertDialogDescription>
              Removes <strong>{deleteTarget?.name}</strong> from this workspace.
              Existing private applications using this connection won&apos;t be
              able to pull new commits until reconnected.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={deleting}
              onClick={() => void handleDisconnect()}
            >
              {deleting && <Spinner data-icon="inline-start" />}
              {deleting ? "Disconnecting…" : "Disconnect"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
