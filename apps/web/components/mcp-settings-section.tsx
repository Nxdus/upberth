"use client"

import * as React from "react"
import {
  ActivityIcon,
  AlertCircleIcon,
  CheckIcon,
  ChevronDownIcon,
  CopyIcon,
  DownloadIcon,
  ExternalLinkIcon,
  EyeIcon,
  EyeOffIcon,
  KeyRoundIcon,
  PlugIcon,
  RefreshCwIcon,
  ShieldCheckIcon,
  TerminalIcon,
  Trash2Icon,
  XIcon,
} from "lucide-react"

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
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible"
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
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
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
import { StatusIndicator } from "@/components/status-indicator"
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
import { cn } from "@/lib/utils"

interface ConnectedOAuthClient {
  grant_id: string
  client_id: string
  client_name: string
  active_workspace_id: string
  active_workspace_name: string | null
  created_at: string
  last_used_at: string | null
}

interface McpStatusResponse {
  mcp_url: string
  skill_url: string
  clients: ConnectedOAuthClient[]
}

interface McpHealthResponse {
  ready: boolean
  discovery_ok: boolean
  oauth_ok: boolean
  mcp_challenge_ok: boolean
  latency_ms: number
  error?: string
}

interface McpTestResult {
  ok: boolean
  latency_ms?: number
  server_name?: string
  server_version?: string
  protocol_version?: string
  tool_count?: number
  resource_count?: number
  prompt_count?: number
  error?: string
}

type ClientTab = "claudeCode" | "codex" | "cursor" | "antigravity" | "oauth"

const CLIENT_LABELS: Record<ClientTab, string> = {
  claudeCode: "Claude Code",
  codex: "Codex",
  cursor: "Cursor",
  antigravity: "Antigravity",
  oauth: "claude.ai / OAuth",
}

const CLIENT_FILENAMES: Record<ClientTab, string> = {
  claudeCode: "terminal",
  codex: "~/.codex/config.toml",
  cursor: ".cursor/mcp.json",
  antigravity: "mcp_config.json",
  oauth: "Remote OAuth 2.1",
}

const ROLE_ORDER = ["viewer", "developer", "admin", "owner"] as const
type RoleOption = (typeof ROLE_ORDER)[number]

const ROLE_SUMMARIES: Record<RoleOption, string> = {
  viewer: "Read-only resources, metrics, and logs.",
  developer: "Deploy apps, manage env vars, services, ports, and exec.",
  admin: "Team invites, domain settings, updates, and audit export.",
  owner: "Full workspace control including role promotion.",
}

const CAPABILITY_GROUPS = [
  {
    group: "System & Team",
    tools: "upberth_system · upberth_workspaces · upberth_members · upberth_api_keys · upberth_audit",
  },
  {
    group: "Nodes & Host",
    tools: "upberth_nodes · upberth_node_host (containers, fans, curves, ports)",
  },
  {
    group: "Apps & Runtime",
    tools: "upberth_projects · upberth_applications · upberth_app_runtime · upberth_app_config · upberth_app_jobs",
  },
  {
    group: "Domains & Templates",
    tools: "upberth_routes_domains (DNS verify, Domain Connect) · upberth_templates (88)",
  },
  {
    group: "Services & Ops",
    tools: "upberth_services · upberth_deployments · upberth_backups · upberth_git · upberth_registries · upberth_observability",
  },
] as const

function formatRelativeOrDate(iso: string | null) {
  if (!iso) return "Never"
  try {
    return new Date(iso).toLocaleString()
  } catch {
    return iso
  }
}

function allowedRolesFor(workspaceRole?: string): RoleOption[] {
  const rank = ROLE_ORDER.indexOf(
    (workspaceRole?.toLowerCase() as RoleOption) ?? "owner"
  )
  const maxIndex = rank === -1 ? ROLE_ORDER.length - 1 : rank
  return ROLE_ORDER.slice(0, maxIndex + 1)
}

function maskTokenPreview(token: string) {
  if (token.length <= 16) return "••••••••"
  return `${token.slice(0, 11)}••••••••${token.slice(-4)}`
}

export function McpSettingsSection({
  workspace,
}: {
  workspace?: { name: string; role: string } | null
}) {
  const [data, setData] = React.useState<McpStatusResponse | null>(null)
  const [loading, setLoading] = React.useState(true)
  const [loadError, setLoadError] = React.useState<string | null>(null)

  const [health, setHealth] = React.useState<McpHealthResponse | null>(null)
  const [healthLoading, setHealthLoading] = React.useState(true)

  const [activeClient, setActiveClient] = React.useState<ClientTab>("claudeCode")
  const [copiedKey, setCopiedKey] = React.useState<string | null>(null)

  // Quick Connect API key state (in-memory only)
  const allowedRoles = React.useMemo(
    () => allowedRolesFor(workspace?.role),
    [workspace?.role]
  )
  const defaultRole: RoleOption = allowedRoles.includes("developer")
    ? "developer"
    : allowedRoles[allowedRoles.length - 1]

  const [keyDialogOpen, setKeyDialogOpen] = React.useState(false)
  const [newKeyName, setNewKeyName] = React.useState("Claude Code MCP")
  const [newKeyRole, setNewKeyRole] = React.useState<RoleOption>(defaultRole)
  const [creatingKey, setCreatingKey] = React.useState(false)

  const [quickKey, setQuickKey] = React.useState<{
    secret: string
    name: string
    role: string
  } | null>(null)
  const [revealInSnippet, setRevealInSnippet] = React.useState(false)

  const [testing, setTesting] = React.useState(false)
  const [testResult, setTestResult] = React.useState<McpTestResult | null>(null)

  const [revokeTarget, setRevokeTarget] =
    React.useState<ConnectedOAuthClient | null>(null)
  const [revoking, setRevoking] = React.useState(false)

  const [capsOpen, setCapsOpen] = React.useState(false)

  const refreshClients = React.useCallback(async (showSpinner = true) => {
    if (showSpinner) setLoading(true)
    setLoadError(null)
    try {
      const res = await fetch("/api/upberth/oauth/clients", {
        cache: "no-store",
      })
      if (!res.ok) throw new Error("Could not load MCP connection info")
      setData((await res.json()) as McpStatusResponse)
    } catch (err) {
      setLoadError(
        err instanceof Error ? err.message : "Failed to load MCP settings"
      )
    } finally {
      setLoading(false)
    }
  }, [])

  const refreshHealth = React.useCallback(async () => {
    setHealthLoading(true)
    try {
      const res = await fetch("/api/upberth/mcp/test", { cache: "no-store" })
      const json = (await res.json().catch(() => null)) as McpHealthResponse | null
      setHealth(
        json ?? {
          ready: false,
          discovery_ok: false,
          oauth_ok: false,
          mcp_challenge_ok: false,
          latency_ms: 0,
          error: "Could not reach MCP health check",
        }
      )
    } catch {
      setHealth({
        ready: false,
        discovery_ok: false,
        oauth_ok: false,
        mcp_challenge_ok: false,
        latency_ms: 0,
        error: "MCP health check failed",
      })
    } finally {
      setHealthLoading(false)
    }
  }, [])

  React.useEffect(() => {
    let active = true
    Promise.all([
      fetch("/api/upberth/oauth/clients", { cache: "no-store" })
        .then(async (res) => {
          if (!res.ok) throw new Error("Could not load MCP connection info")
          return (await res.json()) as McpStatusResponse
        })
        .then((json) => {
          if (active) setData(json)
        })
        .catch((err: unknown) => {
          if (active) {
            setLoadError(
              err instanceof Error ? err.message : "Failed to load MCP settings"
            )
          }
        })
        .finally(() => {
          if (active) setLoading(false)
        }),
      fetch("/api/upberth/mcp/test", { cache: "no-store" })
        .then((res) => res.json().catch(() => null) as Promise<McpHealthResponse | null>)
        .then((json) => {
          if (active && json) setHealth(json)
        })
        .catch(() => {
          if (active) {
            setHealth({
              ready: false,
              discovery_ok: false,
              oauth_ok: false,
              mcp_challenge_ok: false,
              latency_ms: 0,
              error: "MCP health check failed",
            })
          }
        })
        .finally(() => {
          if (active) setHealthLoading(false)
        }),
    ])
    return () => {
      active = false
    }
  }, [])

  async function copyText(key: string, text: string) {
    try {
      await navigator.clipboard.writeText(text)
      setCopiedKey(key)
      toast.add({ type: "success", title: "Copied to clipboard" })
      setTimeout(() => setCopiedKey((prev) => (prev === key ? null : prev)), 1500)
    } catch {
      toast.add({ type: "error", title: "Could not copy to clipboard" })
    }
  }

  function openQuickKeyDialog() {
    const label = CLIENT_LABELS[activeClient]
    setNewKeyName(activeClient === "oauth" ? "MCP Agent Key" : `${label} MCP`)
    setNewKeyRole(defaultRole)
    setKeyDialogOpen(true)
  }

  async function handleCreateQuickKey(e: React.FormEvent) {
    e.preventDefault()
    const trimmed = newKeyName.trim()
    if (!trimmed) return
    setCreatingKey(true)
    try {
      const res = await fetch("/api/upberth/api-keys", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name: trimmed, role: newKeyRole }),
      })
      const payload = (await res.json().catch(() => ({}))) as {
        secret?: string
        error?: string
      }
      if (!res.ok || !payload.secret) {
        toast.add({
          type: "error",
          title: "Failed to create API key",
          description: payload.error,
        })
        return
      }
      setQuickKey({ secret: payload.secret, name: trimmed, role: newKeyRole })
      setRevealInSnippet(false)
      setTestResult(null)
      setKeyDialogOpen(false)
      toast.add({
        type: "success",
        title: "API key created and loaded",
        description: "Snippets now include your key when copied.",
      })
    } finally {
      setCreatingKey(false)
    }
  }

  async function handleTestConnection() {
    if (!quickKey) return
    setTesting(true)
    setTestResult(null)
    try {
      const res = await fetch("/api/upberth/mcp/test", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ token: quickKey.secret }),
      })
      const json = (await res.json().catch(() => ({
        ok: false,
        error: "Invalid test response",
      }))) as McpTestResult
      setTestResult(json)
      if (json.ok) {
        toast.add({
          type: "success",
          title: "MCP connection verified",
          description: `${json.tool_count} tools · ${json.resource_count} resources · ${json.latency_ms}ms`,
        })
      } else {
        toast.add({
          type: "error",
          title: "MCP connection test failed",
          description: json.error,
        })
      }
    } catch {
      setTestResult({ ok: false, error: "Could not reach test endpoint" })
    } finally {
      setTesting(false)
    }
  }

  async function confirmRevokeGrant() {
    if (!revokeTarget) return
    setRevoking(true)
    try {
      const res = await fetch(
        `/api/upberth/oauth/clients/${revokeTarget.grant_id}`,
        { method: "DELETE" }
      )
      if (!res.ok) throw new Error("Failed to revoke OAuth connection")
      toast.add({
        type: "success",
        title: `Disconnected ${revokeTarget.client_name}`,
      })
      setRevokeTarget(null)
      await refreshClients(false)
    } catch (err) {
      toast.add({
        type: "error",
        title: err instanceof Error ? err.message : "Failed to revoke client",
      })
    } finally {
      setRevoking(false)
    }
  }

  const mcpUrl = data?.mcp_url ?? "https://<your-upberth-url>/mcp"
  const skillUrl =
    data?.skill_url ?? "https://<your-upberth-url>/api/v1/mcp/skill"

  const copyTokenValue = quickKey ? quickKey.secret : "ub_pat_YOUR_KEY"
  const displayTokenValue = quickKey
    ? revealInSnippet
      ? quickKey.secret
      : maskTokenPreview(quickKey.secret)
    : "ub_pat_YOUR_KEY"

  function buildSnippet(tab: ClientTab, token: string): string {
    switch (tab) {
      case "claudeCode":
        return `claude mcp add --transport http upberth ${mcpUrl} \\\n  --header "Authorization: Bearer ${token}"`
      case "codex":
        return `[mcp_servers.upberth]\nurl = "${mcpUrl}"\nbearer_token_env_var = "UPBERTH_API_KEY"\n# export UPBERTH_API_KEY="${token}"`
      case "cursor":
        return JSON.stringify(
          {
            mcpServers: {
              upberth: {
                url: mcpUrl,
                headers: {
                  Authorization: `Bearer ${token}`,
                },
              },
            },
          },
          null,
          2
        )
      case "antigravity":
        return JSON.stringify(
          {
            mcpServers: {
              upberth: {
                serverUrl: mcpUrl,
                headers: {
                  Authorization: `Bearer ${token}`,
                },
              },
            },
          },
          null,
          2
        )
      case "oauth":
        return `Remote MCP URL: ${mcpUrl}\n\nSupports OAuth 2.1 + PKCE (S256) with Dynamic Client Registration.\nAdd this URL in claude.ai, ChatGPT, or run:\n\n  claude mcp add --transport http upberth ${mcpUrl}`
    }
  }

  const clientCount = data?.clients.length ?? 0

  return (
    <div className="flex flex-col gap-6">
      {/* Compact Status & Endpoint Strip */}
      <Card>
        <CardContent className="flex flex-col gap-4 py-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2.5">
              {healthLoading ? (
                <StatusIndicator status="pending" label="Checking" />
              ) : health?.ready ? (
                <StatusIndicator status="connected" label="Ready" />
              ) : (
                <StatusIndicator status="error" label="Unreachable" />
              )}
              <Badge variant="secondary" className="text-[11px]">
                {clientCount} connected {clientCount === 1 ? "client" : "clients"}
              </Badge>
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              <Tooltip>
                <TooltipTrigger
                  render={
                    <Button
                      variant="outline"
                      size="icon-sm"
                      aria-label="Refresh MCP status"
                      onClick={() => {
                        void refreshHealth()
                        void refreshClients(false)
                      }}
                      disabled={healthLoading}
                    >
                      <RefreshCwIcon
                        className={cn(healthLoading && "animate-spin")}
                      />
                    </Button>
                  }
                />
                <TooltipContent>Refresh status</TooltipContent>
              </Tooltip>
              <Tooltip>
                <TooltipTrigger
                  render={
                    <Button
                      variant="outline"
                      size="icon-sm"
                      aria-label="Open SKILL.md"
                      render={
                        <a href={skillUrl} target="_blank" rel="noreferrer" />
                      }
                    >
                      <ExternalLinkIcon />
                    </Button>
                  }
                />
                <TooltipContent>Open SKILL.md</TooltipContent>
              </Tooltip>
              <Button
                size="sm"
                render={<a href={`${skillUrl}?format=zip`} download />}
              >
                <DownloadIcon data-icon="inline-start" />
                Skill
              </Button>
            </div>
          </div>

          <div className="flex items-center justify-between gap-2 border-t pt-3">
            <div className="min-w-0">
              <div className="text-xs text-muted-foreground">
                Remote Streamable HTTP Endpoint
              </div>
              <code className="mt-0.5 block truncate font-mono text-sm font-medium">
                {mcpUrl}
              </code>
            </div>
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    variant="outline"
                    size="icon-sm"
                    className="shrink-0"
                    aria-label="Copy MCP endpoint URL"
                    onClick={() => void copyText("mcp_url", mcpUrl)}
                  >
                    {copiedKey === "mcp_url" ? <CheckIcon /> : <CopyIcon />}
                  </Button>
                }
              />
              <TooltipContent>
                {copiedKey === "mcp_url" ? "Copied" : "Copy endpoint URL"}
              </TooltipContent>
            </Tooltip>
          </div>

          {health && !health.ready && !healthLoading && (
            <Alert variant="destructive">
              <AlertCircleIcon />
              <AlertTitle>MCP endpoint is not responding as expected</AlertTitle>
              <AlertDescription>
                {health.error ??
                  "Verify upberth-server is running and UPBERTH_PUBLIC_URL matches your external hostname."}
              </AlertDescription>
            </Alert>
          )}
        </CardContent>
      </Card>

      {/* Quick Connect Card */}
      <Card>
        <CardHeader>
          <CardTitle>Quick Connect</CardTitle>
          <CardDescription>
            Choose your AI agent client and copy a ready-to-paste configuration.
            Generate a scoped key to fill snippets automatically without leaving
            this page.
          </CardDescription>
          <CardAction>
            {!quickKey ? (
              <Button size="sm" onClick={openQuickKeyDialog}>
                <KeyRoundIcon data-icon="inline-start" />
                Create key for snippet
              </Button>
            ) : (
              <div className="flex items-center gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => void handleTestConnection()}
                  disabled={testing}
                >
                  {testing ? (
                    <Spinner className="mr-1.5" />
                  ) : (
                    <ActivityIcon data-icon="inline-start" />
                  )}
                  Test connection
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    setQuickKey(null)
                    setRevealInSnippet(false)
                    setTestResult(null)
                  }}
                >
                  <XIcon data-icon="inline-start" />
                  Clear key
                </Button>
              </div>
            )}
          </CardAction>
        </CardHeader>

        <CardContent className="flex flex-col gap-4">
          {quickKey && (
            <Alert>
              <ShieldCheckIcon />
              <AlertTitle className="flex flex-wrap items-center gap-2">
                <span>Key loaded in memory:</span>
                <span className="font-mono text-xs">{quickKey.name}</span>
                <Badge variant="secondary" className="text-[10px] capitalize">
                  {quickKey.role}
                </Badge>
              </AlertTitle>
              <AlertDescription className="flex flex-col gap-2">
                <span>
                  This secret is shown only once and is not saved in your
                  browser. Copying a snippet includes the real key even while
                  masked below.
                </span>
                {testResult && (
                  <div className="flex flex-wrap items-center gap-2 pt-0.5">
                    {testResult.ok ? (
                      <>
                        <StatusIndicator status="connected" label="Verified" />
                        <span className="font-mono text-xs text-muted-foreground">
                          {testResult.server_name} v{testResult.server_version} ·{" "}
                          {testResult.tool_count} tools ·{" "}
                          {testResult.resource_count} resources ·{" "}
                          {testResult.prompt_count} prompts ·{" "}
                          {testResult.latency_ms}ms
                        </span>
                      </>
                    ) : (
                      <>
                        <StatusIndicator status="error" label="Test failed" />
                        <span className="text-xs text-destructive">
                          {testResult.error}
                        </span>
                      </>
                    )}
                  </div>
                )}
              </AlertDescription>
            </Alert>
          )}

          <Tabs
            value={activeClient}
            onValueChange={(val) => {
              if (val) setActiveClient(val as ClientTab)
            }}
          >
            <TabsList className="flex-wrap">
              {(Object.keys(CLIENT_LABELS) as ClientTab[]).map((key) => (
                <TabsTrigger key={key} value={key}>
                  {CLIENT_LABELS[key]}
                </TabsTrigger>
              ))}
            </TabsList>

            {(Object.keys(CLIENT_LABELS) as ClientTab[]).map((key) => {
              const displayCode = buildSnippet(key, displayTokenValue)
              const copyCode = buildSnippet(key, copyTokenValue)
              const showsToken = key !== "oauth"
              return (
                <TabsContent key={key} value={key}>
                  <div className="overflow-hidden rounded-md border bg-muted/40">
                    <div className="flex items-center justify-between gap-2 border-b bg-muted/60 px-3 py-1.5">
                      <span className="flex items-center gap-1.5 font-mono text-xs text-muted-foreground">
                        <TerminalIcon className="size-3.5" />
                        {CLIENT_FILENAMES[key]}
                      </span>
                      <div className="flex items-center gap-1">
                        {quickKey && showsToken && (
                          <Button
                            variant="ghost"
                            size="sm"
                            className="h-7 px-2 text-xs"
                            onClick={() => setRevealInSnippet((v) => !v)}
                          >
                            {revealInSnippet ? (
                              <EyeOffIcon data-icon="inline-start" />
                            ) : (
                              <EyeIcon data-icon="inline-start" />
                            )}
                            {revealInSnippet ? "Mask" : "Reveal"}
                          </Button>
                        )}
                        <Button
                          variant="ghost"
                          size="sm"
                          className="h-7 px-2 text-xs"
                          onClick={() => void copyText(key, copyCode)}
                        >
                          {copiedKey === key ? (
                            <CheckIcon data-icon="inline-start" />
                          ) : (
                            <CopyIcon data-icon="inline-start" />
                          )}
                          {copiedKey === key ? "Copied" : "Copy"}
                        </Button>
                      </div>
                    </div>
                    <pre className="overflow-x-auto p-3.5 font-mono text-xs leading-relaxed">
                      <code>{displayCode}</code>
                    </pre>
                  </div>
                </TabsContent>
              )
            })}
          </Tabs>

          {/* Collapsible Capabilities Summary */}
          <Collapsible open={capsOpen} onOpenChange={setCapsOpen}>
            <CollapsibleTrigger
              render={
                <button
                  type="button"
                  className="flex w-full items-center justify-between border-t pt-3 text-left text-xs text-muted-foreground transition-colors hover:text-foreground"
                />
              }
            >
              <span>
                What agents can access · 20 domain tools · 9 resources · 4
                prompts · Secrets masked by default
              </span>
              <ChevronDownIcon
                className={cn(
                  "size-4 shrink-0 transition-transform",
                  capsOpen && "rotate-180"
                )}
              />
            </CollapsibleTrigger>
            <CollapsibleContent className="pt-3">
              <div className="grid gap-2 border-l-2 border-border pl-3">
                {CAPABILITY_GROUPS.map((item) => (
                  <div
                    key={item.group}
                    className="flex flex-col gap-0.5 text-xs sm:flex-row sm:gap-3"
                  >
                    <span className="w-36 shrink-0 font-medium text-foreground">
                      {item.group}
                    </span>
                    <code className="font-mono text-muted-foreground">
                      {item.tools}
                    </code>
                  </div>
                ))}
                <p className="pt-1 text-xs text-muted-foreground">
                  Secrets require explicit <code>reveal: true</code> and are
                  audit-logged. Interactive PTY shells stay in{" "}
                  <code className="font-mono">upberth exec</code> CLI.
                </p>
              </div>
            </CollapsibleContent>
          </Collapsible>
        </CardContent>
      </Card>

      {/* Connected OAuth Clients */}
      <Card>
        <CardHeader>
          <CardTitle>Connected OAuth Clients</CardTitle>
          <CardDescription>
            Remote agents authorized via browser OAuth 2.1. Revoking immediately
            invalidates active access and refresh tokens.
          </CardDescription>
        </CardHeader>
        <CardContent>
          {loadError && (
            <Alert variant="destructive" className="mb-4">
              <AlertCircleIcon />
              <AlertTitle>Failed to load connected clients</AlertTitle>
              <AlertDescription className="flex items-center justify-between gap-2">
                <span>{loadError}</span>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => void refreshClients(true)}
                >
                  Retry
                </Button>
              </AlertDescription>
            </Alert>
          )}

          {loading ? (
            <div className="flex flex-col gap-2">
              <Skeleton className="h-9 w-full" />
              <Skeleton className="h-9 w-full" />
            </div>
          ) : !data?.clients.length ? (
            <Empty>
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <PlugIcon />
                </EmptyMedia>
                <EmptyTitle>No OAuth clients connected</EmptyTitle>
                <EmptyDescription>
                  Connect claude.ai, ChatGPT, or another OAuth-capable MCP
                  client using the endpoint URL above.
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Client</TableHead>
                  <TableHead>Active workspace</TableHead>
                  <TableHead className="hidden md:table-cell">
                    Connected
                  </TableHead>
                  <TableHead className="hidden sm:table-cell">
                    Last used
                  </TableHead>
                  <TableHead className="text-right">Action</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {data.clients.map((client) => (
                  <TableRow key={client.grant_id}>
                    <TableCell>
                      <div className="font-medium">{client.client_name}</div>
                      <code className="font-mono text-xs text-muted-foreground">
                        {client.client_id}
                      </code>
                    </TableCell>
                    <TableCell>
                      <Badge variant="outline">
                        {client.active_workspace_name ??
                          client.active_workspace_id}
                      </Badge>
                    </TableCell>
                    <TableCell className="hidden font-mono text-xs text-muted-foreground md:table-cell">
                      {formatRelativeOrDate(client.created_at)}
                    </TableCell>
                    <TableCell className="hidden font-mono text-xs text-muted-foreground sm:table-cell">
                      {formatRelativeOrDate(client.last_used_at)}
                    </TableCell>
                    <TableCell className="text-right">
                      <Button
                        variant="destructive"
                        size="sm"
                        onClick={() => setRevokeTarget(client)}
                      >
                        <Trash2Icon data-icon="inline-start" />
                        Revoke
                      </Button>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          )}
        </CardContent>
      </Card>

      {/* Quick Connect Create API Key Dialog */}
      <Dialog open={keyDialogOpen} onOpenChange={setKeyDialogOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Create MCP API Key</DialogTitle>
            <DialogDescription>
              Scope this key to the lowest role your agent needs. The secret
              will populate snippets in memory for this session only.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleCreateQuickKey} className="flex flex-col gap-4">
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="mcp-key-name">Key name</FieldLabel>
                <Input
                  id="mcp-key-name"
                  value={newKeyName}
                  onChange={(e) => setNewKeyName(e.target.value)}
                  placeholder="Claude Code MCP"
                  required
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="mcp-key-role">Workspace role</FieldLabel>
                <Select
                  value={newKeyRole}
                  onValueChange={(val) => {
                    if (val) setNewKeyRole(val as RoleOption)
                  }}
                >
                  <SelectTrigger id="mcp-key-role" className="w-full">
                    <SelectValue>{newKeyRole}</SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      {allowedRoles.map((r) => (
                        <SelectItem key={r} value={r}>
                          <span className="capitalize">{r}</span>
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  </SelectContent>
                </Select>
                <FieldDescription>{ROLE_SUMMARIES[newKeyRole]}</FieldDescription>
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => setKeyDialogOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={creatingKey || !newKeyName.trim()}>
                {creatingKey && <Spinner className="mr-1.5" />}
                Generate & fill snippets
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* Revoke OAuth Client Confirmation */}
      <AlertDialog
        open={Boolean(revokeTarget)}
        onOpenChange={(open) => {
          if (!open && !revoking) setRevokeTarget(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Disconnect {revokeTarget?.client_name}?
            </AlertDialogTitle>
            <AlertDialogDescription>
              Active access and refresh tokens for{" "}
              <strong className="font-mono text-foreground">
                {revokeTarget?.client_id}
              </strong>{" "}
              in{" "}
              <strong>
                {revokeTarget?.active_workspace_name ?? "this workspace"}
              </strong>{" "}
              will stop working immediately.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel autoFocus disabled={revoking}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={revoking}
              onClick={() => void confirmRevokeGrant()}
            >
              {revoking && <Spinner className="mr-1.5" />}
              Revoke access
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
