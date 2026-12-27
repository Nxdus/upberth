"use client"

import * as React from "react"
import Link from "next/link"
import { useSearchParams } from "next/navigation"
import {
  AlertCircleIcon,
  AlertTriangleIcon,
  ArrowLeftRightIcon,
  PlugIcon,
  ShieldCheckIcon,
} from "lucide-react"

import { AuthScreen } from "@/components/auth-screen"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Avatar, AvatarFallback } from "@/components/ui/avatar"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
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
import { UpberthLogo } from "@/components/upberth-logo"
import type { AuthState, WorkspaceSummary } from "@/lib/api-types"

interface ClientInfo {
  client_id: string
  client_name: string
  redirect_uris: string[]
}

const ROLE_CAPABILITIES: Record<string, string> = {
  viewer:
    "Can read nodes, projects, applications, services, logs, metrics, and audit entries.",
  developer:
    "Can deploy apps, edit env vars, manage services/ports/cron/git, and run one-shot container exec.",
  admin:
    "Includes developer access plus team invitations, domain settings, system updates, and audit export.",
  owner:
    "Full workspace access including member role promotion and all administrative operations.",
}

function getInitials(value: string) {
  const parts = value.trim().split(/[\s@._-]+/).filter(Boolean)
  if (!parts.length) return "U"
  return parts
    .slice(0, 2)
    .map((p) => p[0]?.toUpperCase() ?? "")
    .join("")
}

function OAuthAuthorizeInner() {
  const params = useSearchParams()
  const clientId = params.get("client_id") ?? ""
  const redirectUri = params.get("redirect_uri") ?? ""
  const codeChallenge = params.get("code_challenge") ?? ""
  const state = params.get("state") ?? undefined
  const resource = params.get("resource") ?? undefined

  const hasRequiredParams = Boolean(clientId && redirectUri && codeChallenge)

  const [auth, setAuth] = React.useState<AuthState | null>(null)
  const [client, setClient] = React.useState<ClientInfo | null>(null)
  const [workspaces, setWorkspaces] = React.useState<WorkspaceSummary[]>([])
  const [selectedWsId, setSelectedWsId] = React.useState<string>("")
  const [error, setError] = React.useState<string | null>(
    hasRequiredParams
      ? null
      : "Missing required OAuth 2.1 authorization parameters (client_id, redirect_uri, or code_challenge)."
  )
  const [submitting, setSubmitting] = React.useState(false)

  const fetchContext = React.useCallback(async () => {
    const meRes = await fetch("/api/upberth/auth/me", { cache: "no-store" })
    const me = (await meRes.json()) as AuthState
    if (!me.user) {
      return { me, clientData: null, list: [] as WorkspaceSummary[] }
    }

    const [clientRes, wsRes] = await Promise.all([
      fetch(`/api/upberth/oauth/clients/${encodeURIComponent(clientId)}/info`, {
        cache: "no-store",
      }),
      fetch("/api/upberth/workspaces", { cache: "no-store" }),
    ])
    if (!clientRes.ok) {
      throw new Error("Unknown or invalid OAuth client request.")
    }
    const clientData = (await clientRes.json()) as ClientInfo
    if (!clientData.redirect_uris.includes(redirectUri)) {
      throw new Error(
        "The requested redirect_uri does not match this client's registered URIs."
      )
    }

    let list: WorkspaceSummary[] = []
    if (wsRes.ok) {
      const wsJson = (await wsRes.json()) as { workspaces?: WorkspaceSummary[] }
      list = wsJson.workspaces ?? []
    } else if (me.workspace?.id) {
      list = [me.workspace]
    }
    return { me, clientData, list }
  }, [clientId, redirectUri])

  async function loadContext() {
    setError(null)
    try {
      const { me, clientData, list } = await fetchContext()
      setAuth(me)
      if (!me.user || !clientData) return
      setClient(clientData)
      setWorkspaces(list)
      setSelectedWsId(me.workspace?.id ?? list[0]?.id ?? "")
    } catch (err) {
      setError(
        err instanceof Error
          ? err.message
          : "Could not load authorization request."
      )
    }
  }

  React.useEffect(() => {
    if (!hasRequiredParams) return
    let active = true
    fetchContext()
      .then(({ me, clientData, list }) => {
        if (!active) return
        setAuth(me)
        if (!me.user || !clientData) return
        setClient(clientData)
        setWorkspaces(list)
        setSelectedWsId(me.workspace?.id ?? list[0]?.id ?? "")
      })
      .catch((err: unknown) => {
        if (active) {
          setError(
            err instanceof Error
              ? err.message
              : "Could not load authorization request."
          )
        }
      })
    return () => {
      active = false
    }
  }, [hasRequiredParams, fetchContext])

  async function decide(approved: boolean) {
    setSubmitting(true)
    setError(null)
    try {
      const res = await fetch("/api/upberth/oauth/authorize/decision", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          approved,
          client_id: clientId,
          redirect_uri: redirectUri,
          code_challenge: codeChallenge,
          workspace_id: selectedWsId || undefined,
          state,
          resource,
        }),
      })
      const json = (await res.json().catch(() => ({}))) as {
        redirect_url?: string
        error?: string
      }
      if (!res.ok || !json.redirect_url) {
        setError(json.error ?? "Could not complete authorization.")
        setSubmitting(false)
        return
      }
      window.location.assign(json.redirect_url)
    } catch {
      setError("Could not contact Upberth server.")
      setSubmitting(false)
    }
  }

  if (auth && !auth.user) {
    return (
      <AuthScreen
        initialized={auth.initialized}
        onAuthenticated={(next) => {
          setAuth(next)
          void loadContext()
        }}
      />
    )
  }

  let redirectOrigin = redirectUri
  let isLoopbackHttp = false
  try {
    const parsed = new URL(redirectUri)
    redirectOrigin = parsed.origin
    isLoopbackHttp = parsed.protocol === "http:"
  } catch {
    // keep raw string
  }

  const selectedWs = workspaces.find((w) => w.id === selectedWsId)
  const roleKey = selectedWs?.role.toLowerCase() ?? "viewer"
  const canSubmit = Boolean(client && selectedWsId && !error)

  return (
    <div className="flex min-h-svh flex-col items-center justify-center bg-muted/30 p-6">
      <div className="w-full max-w-md">
        {/* Visual connection bridge header */}
        <div className="mb-5 flex items-center justify-center gap-3">
          <div className="flex size-10 items-center justify-center border bg-background">
            <UpberthLogo className="size-5" />
          </div>
          <ArrowLeftRightIcon className="size-4 text-muted-foreground" />
          <div className="flex h-10 items-center gap-2 border bg-background px-3">
            <PlugIcon className="size-4 text-muted-foreground" />
            <span className="max-w-44 truncate text-xs font-medium">
              {client?.client_name ?? "MCP Client"}
            </span>
          </div>
        </div>

        <Card>
          <CardHeader className="gap-1.5">
            <CardTitle className="flex items-center gap-2">
              <ShieldCheckIcon className="size-4 text-muted-foreground" />
              Authorize MCP Access
            </CardTitle>
            <CardDescription>
              {client ? (
                <>
                  <strong className="text-foreground">
                    {client.client_name}
                  </strong>{" "}
                  is requesting permission to operate your Upberth workspace via
                  Model Context Protocol.
                </>
              ) : error ? (
                "This authorization request could not be verified."
              ) : (
                "Verifying authorization request..."
              )}
            </CardDescription>
          </CardHeader>

          <CardContent className="flex flex-col gap-4">
            {error && (
              <Alert variant="destructive">
                <AlertCircleIcon />
                <AlertTitle>Authorization unavailable</AlertTitle>
                <AlertDescription>{error}</AlertDescription>
              </Alert>
            )}

            {!auth && !error ? (
              <div className="flex items-center justify-center py-8">
                <Spinner />
              </div>
            ) : (
              auth?.user &&
              client && (
                <>
                  {/* Identity & redirect metadata */}
                  <div className="divide-y rounded-md border bg-muted/30 text-xs">
                    <div className="flex items-center justify-between gap-3 px-3 py-2.5">
                      <span className="text-muted-foreground">Signed in</span>
                      <div className="flex min-w-0 items-center gap-2">
                        <Avatar className="size-5">
                          <AvatarFallback className="text-[10px]">
                            {getInitials(
                              auth.user.display_name || auth.user.email
                            )}
                          </AvatarFallback>
                        </Avatar>
                        <span className="truncate font-medium">
                          {auth.user.email}
                        </span>
                      </div>
                    </div>
                    <div className="flex items-center justify-between gap-3 px-3 py-2.5">
                      <span className="text-muted-foreground">Redirect to</span>
                      <div className="flex min-w-0 items-center gap-1.5">
                        <code className="truncate font-mono font-medium">
                          {redirectOrigin}
                        </code>
                        {isLoopbackHttp && (
                          <Badge
                            variant="outline"
                            className="shrink-0 gap-1 border-status-warning/50 text-[10px] text-status-warning"
                          >
                            <AlertTriangleIcon className="size-3" />
                            Local HTTP
                          </Badge>
                        )}
                      </div>
                    </div>
                  </div>

                  {/* Workspace selector + live role summary */}
                  <Field>
                    <FieldLabel htmlFor="oauth-workspace">
                      Active workspace
                    </FieldLabel>
                    <Select
                      value={selectedWsId}
                      onValueChange={(val) => {
                        if (val) setSelectedWsId(val)
                      }}
                    >
                      <SelectTrigger id="oauth-workspace" className="w-full">
                        <SelectValue placeholder="Select workspace">
                          {selectedWs ? (
                            <span className="flex items-center gap-2">
                              <span>{selectedWs.name}</span>
                              <Badge
                                variant="secondary"
                                className="text-[10px] capitalize"
                              >
                                {selectedWs.role}
                              </Badge>
                            </span>
                          ) : (
                            "Select workspace"
                          )}
                        </SelectValue>
                      </SelectTrigger>
                      <SelectContent>
                        <SelectGroup>
                          {workspaces.map((ws) => (
                            <SelectItem key={ws.id} value={ws.id}>
                              <span className="flex items-center gap-2">
                                <span>{ws.name}</span>
                                <Badge
                                  variant="secondary"
                                  className="text-[10px] capitalize"
                                >
                                  {ws.role}
                                </Badge>
                              </span>
                            </SelectItem>
                          ))}
                        </SelectGroup>
                      </SelectContent>
                    </Select>
                    <FieldDescription>
                      {ROLE_CAPABILITIES[roleKey] ?? ROLE_CAPABILITIES.viewer}
                    </FieldDescription>
                  </Field>

                  <Separator />

                  <p className="text-xs leading-relaxed text-muted-foreground">
                    Secrets are masked by default over MCP unless explicitly
                    revealed (audit-logged). You can switch workspaces or revoke
                    this connection anytime in{" "}
                    <Link
                      href="/settings/mcp"
                      className="font-medium text-foreground underline underline-offset-4"
                    >
                      Settings → MCP & Agents
                    </Link>
                    .
                  </p>
                </>
              )
            )}
          </CardContent>

          <CardFooter className="justify-between gap-2 border-t pt-4">
            {error && !client ? (
              <Button
                variant="outline"
                className="w-full"
                render={<Link href="/" />}
              >
                Back to Dashboard
              </Button>
            ) : (
              <>
                <Button
                  variant="outline"
                  disabled={submitting || !client}
                  onClick={() => void decide(false)}
                >
                  Deny
                </Button>
                <Button
                  disabled={submitting || !canSubmit}
                  onClick={() => void decide(true)}
                >
                  {submitting && <Spinner className="mr-1.5" />}
                  {client ? `Authorize ${client.client_name}` : "Authorize"}
                </Button>
              </>
            )}
          </CardFooter>
        </Card>
      </div>
    </div>
  )
}

export default function OAuthAuthorizePage() {
  return (
    <React.Suspense
      fallback={
        <div className="flex min-h-svh items-center justify-center">
          <Spinner />
        </div>
      }
    >
      <OAuthAuthorizeInner />
    </React.Suspense>
  )
}
