"use client"

import * as React from "react"
import {
  CopyIcon,
  DownloadIcon,
  KeyRoundIcon,
  PlusIcon,
  ShieldIcon,
  Trash2Icon,
  UsersIcon,
} from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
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
  ApiKeyPublic,
  AuditLogRecord,
  InvitationRecord,
  SystemVersionInfo,
  WorkspaceMemberRecord,
} from "@/lib/api-types"

export function SettingsPanel() {
  const [members, setMembers] = React.useState<WorkspaceMemberRecord[]>([])
  const [invitations, setInvitations] = React.useState<InvitationRecord[]>([])
  const [apiKeys, setApiKeys] = React.useState<ApiKeyPublic[]>([])
  const [auditLogs, setAuditLogs] = React.useState<AuditLogRecord[]>([])
  const [versionInfo, setVersionInfo] =
    React.useState<SystemVersionInfo | null>(null)

  const [inviteEmail, setInviteEmail] = React.useState("")
  const [inviteRole, setInviteRole] = React.useState("developer")
  const [createdInviteToken, setCreatedInviteToken] = React.useState<
    string | null
  >(null)

  const [keyName, setKeyName] = React.useState("")
  const [keyRole, setKeyRole] = React.useState("developer")
  const [createdKeySecret, setCreatedKeySecret] = React.useState<string | null>(
    null
  )
  const [error, setError] = React.useState<string | null>(null)

  const loadSettings = React.useCallback(async () => {
    const [memRes, invRes, keyRes, audRes, verRes] = await Promise.all([
      fetch("/api/upberth/workspace/members", { cache: "no-store" }),
      fetch("/api/upberth/workspace/invitations", { cache: "no-store" }),
      fetch("/api/upberth/api-keys", { cache: "no-store" }),
      fetch("/api/upberth/audit-logs?limit=50", { cache: "no-store" }),
      fetch("/api/upberth/system/version", { cache: "no-store" }),
    ])

    if (memRes.ok) {
      setMembers(
        ((await memRes.json()) as { members: WorkspaceMemberRecord[] }).members
      )
    }
    if (invRes.ok) {
      setInvitations(
        ((await invRes.json()) as { invitations: InvitationRecord[] })
          .invitations
      )
    }
    if (keyRes.ok) {
      setApiKeys(
        ((await keyRes.json()) as { api_keys: ApiKeyPublic[] }).api_keys
      )
    }
    if (audRes.ok) {
      setAuditLogs(
        ((await audRes.json()) as { audit_logs: AuditLogRecord[] }).audit_logs
      )
    }
    if (verRes.ok) {
      setVersionInfo((await verRes.json()) as SystemVersionInfo)
    }
  }, [])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      if (active) await loadSettings()
    })()
    return () => {
      active = false
    }
  }, [loadSettings])

  async function sendInvite(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
    const res = await fetch("/api/upberth/workspace/invitations", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ email: inviteEmail.trim(), role: inviteRole }),
    })
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? "Failed to create invitation")
      return
    }
    setCreatedInviteToken(data.token as string)
    setInviteEmail("")
    await loadSettings()
  }

  async function createApiKey(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
    const res = await fetch("/api/upberth/api-keys", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name: keyName.trim(), role: keyRole }),
    })
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? "Failed to create API key")
      return
    }
    setCreatedKeySecret(data.secret as string)
    setKeyName("")
    await loadSettings()
  }

  return (
    <div className="flex flex-col gap-4">
      {error && (
        <Alert variant="destructive">
          <AlertTitle>Error</AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}

      <Tabs defaultValue="team">
        <TabsList className="flex-wrap">
          <TabsTrigger value="team">
            <UsersIcon data-icon="inline-start" />
            Team &amp; RBAC ({members.length})
          </TabsTrigger>
          <TabsTrigger value="keys">
            <KeyRoundIcon data-icon="inline-start" />
            API Keys &amp; CLI ({apiKeys.length})
          </TabsTrigger>
          <TabsTrigger value="audit">
            <ShieldIcon data-icon="inline-start" />
            Audit Logs ({auditLogs.length})
          </TabsTrigger>
          <TabsTrigger value="system">System &amp; Versions</TabsTrigger>
        </TabsList>

        <TabsContent value="team" className="flex flex-col gap-4 pt-3">
          {createdInviteToken && (
            <Alert>
              <UsersIcon />
              <AlertTitle>Invitation Token (shown once)</AlertTitle>
              <AlertDescription className="flex items-center justify-between gap-2 pt-1 font-mono text-xs">
                <span className="truncate">{createdInviteToken}</span>
                <Button
                  size="xs"
                  variant="outline"
                  onClick={() =>
                    navigator.clipboard.writeText(createdInviteToken)
                  }
                >
                  <CopyIcon data-icon="inline-start" />
                  Copy Token
                </Button>
              </AlertDescription>
            </Alert>
          )}

          <Card>
            <CardHeader>
              <CardTitle>Invite Team Member</CardTitle>
              <CardDescription>
                Roles: owner, admin, developer, viewer.
              </CardDescription>
            </CardHeader>
            <CardContent>
              <form
                onSubmit={sendInvite}
                className="flex flex-wrap items-end gap-3"
              >
                <FieldGroup className="grid flex-1 gap-3 sm:grid-cols-3">
                  <Field className="sm:col-span-2">
                    <FieldLabel htmlFor="inv-email">Email</FieldLabel>
                    <Input
                      id="inv-email"
                      type="email"
                      required
                      placeholder="teammate@company.com"
                      value={inviteEmail}
                      onChange={(e) => setInviteEmail(e.target.value)}
                    />
                  </Field>
                  <Field>
                    <FieldLabel>Role</FieldLabel>
                    <Select
                      value={inviteRole}
                      onValueChange={(v) => setInviteRole(v ?? "developer")}
                    >
                      <SelectTrigger className="w-full">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectGroup>
                          <SelectItem value="admin">admin</SelectItem>
                          <SelectItem value="developer">developer</SelectItem>
                          <SelectItem value="viewer">viewer</SelectItem>
                        </SelectGroup>
                      </SelectContent>
                    </Select>
                  </Field>
                </FieldGroup>
                <Button type="submit" size="sm">
                  <PlusIcon data-icon="inline-start" />
                  Create Invite
                </Button>
              </form>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>Workspace Members</CardTitle>
            </CardHeader>
            <CardContent>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Member</TableHead>
                    <TableHead>Role</TableHead>
                    <TableHead className="w-16" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {members.map((m) => (
                    <TableRow key={m.user_id}>
                      <TableCell>
                        <div className="flex flex-col">
                          <span className="font-medium">{m.display_name}</span>
                          <span className="font-mono text-xs text-muted-foreground">
                            {m.email}
                          </span>
                        </div>
                      </TableCell>
                      <TableCell>
                        <Badge variant="outline">{m.role}</Badge>
                      </TableCell>
                      <TableCell>
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          disabled={m.role === "owner"}
                          onClick={async () => {
                            await fetch(
                              `/api/upberth/workspace/members/${m.user_id}`,
                              { method: "DELETE" }
                            )
                            await loadSettings()
                          }}
                        >
                          <Trash2Icon />
                        </Button>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </CardContent>
          </Card>

          {invitations.length > 0 && (
            <Card>
              <CardHeader>
                <CardTitle>Invitations ({invitations.length})</CardTitle>
              </CardHeader>
              <CardContent>
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Email</TableHead>
                      <TableHead>Role</TableHead>
                      <TableHead>Status</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {invitations.map((inv) => (
                      <TableRow key={inv.id}>
                        <TableCell className="font-mono text-xs">
                          {inv.email}
                        </TableCell>
                        <TableCell>
                          <Badge variant="outline">{inv.role}</Badge>
                        </TableCell>
                        <TableCell>
                          <Badge
                            variant={inv.accepted_at ? "default" : "secondary"}
                          >
                            {inv.accepted_at ? "accepted" : "pending"}
                          </Badge>
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </CardContent>
            </Card>
          )}
        </TabsContent>

        <TabsContent value="keys" className="flex flex-col gap-4 pt-3">
          {createdKeySecret && (
            <Alert>
              <KeyRoundIcon />
              <AlertTitle>API Key Secret (shown once)</AlertTitle>
              <AlertDescription className="flex flex-col gap-2 pt-1 font-mono text-xs">
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate">{createdKeySecret}</span>
                  <Button
                    size="xs"
                    variant="outline"
                    onClick={() =>
                      navigator.clipboard.writeText(createdKeySecret)
                    }
                  >
                    <CopyIcon data-icon="inline-start" />
                    Copy Key
                  </Button>
                </div>
                <div className="text-muted-foreground">
                  CLI: UPBERTH_API_KEY={createdKeySecret} upberth apps
                </div>
              </AlertDescription>
            </Alert>
          )}

          <Card>
            <CardHeader>
              <CardTitle>Create API Key</CardTitle>
              <CardDescription>
                Authenticate `upberth-cli` and CI/CD pipelines using Bearer
                tokens.
              </CardDescription>
            </CardHeader>
            <CardContent>
              <form
                onSubmit={createApiKey}
                className="flex flex-wrap items-end gap-3"
              >
                <FieldGroup className="grid flex-1 gap-3 sm:grid-cols-3">
                  <Field className="sm:col-span-2">
                    <FieldLabel htmlFor="key-name">Key Name</FieldLabel>
                    <Input
                      id="key-name"
                      required
                      placeholder="GitHub Actions CI"
                      value={keyName}
                      onChange={(e) => setKeyName(e.target.value)}
                    />
                  </Field>
                  <Field>
                    <FieldLabel>Scope Role</FieldLabel>
                    <Select
                      value={keyRole}
                      onValueChange={(v) => setKeyRole(v ?? "developer")}
                    >
                      <SelectTrigger className="w-full">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectGroup>
                          <SelectItem value="owner">owner</SelectItem>
                          <SelectItem value="admin">admin</SelectItem>
                          <SelectItem value="developer">developer</SelectItem>
                          <SelectItem value="viewer">viewer</SelectItem>
                        </SelectGroup>
                      </SelectContent>
                    </Select>
                  </Field>
                </FieldGroup>
                <Button type="submit" size="sm">
                  <PlusIcon data-icon="inline-start" />
                  Generate Key
                </Button>
              </form>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>Workspace API Keys</CardTitle>
            </CardHeader>
            <CardContent>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Name</TableHead>
                    <TableHead>Prefix</TableHead>
                    <TableHead>Role</TableHead>
                    <TableHead>Status</TableHead>
                    <TableHead className="w-16" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {apiKeys.map((k) => (
                    <TableRow key={k.id}>
                      <TableCell className="font-medium">{k.name}</TableCell>
                      <TableCell className="font-mono text-xs">
                        {k.key_prefix}…
                      </TableCell>
                      <TableCell>
                        <Badge variant="outline">{k.role}</Badge>
                      </TableCell>
                      <TableCell>
                        <Badge
                          variant={k.revoked_at ? "destructive" : "default"}
                        >
                          {k.revoked_at ? "revoked" : "active"}
                        </Badge>
                      </TableCell>
                      <TableCell>
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          disabled={Boolean(k.revoked_at)}
                          onClick={async () => {
                            await fetch(`/api/upberth/api-keys/${k.id}`, {
                              method: "DELETE",
                            })
                            await loadSettings()
                          }}
                        >
                          <Trash2Icon />
                        </Button>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </CardContent>
          </Card>
        </TabsContent>

        <TabsContent value="audit" className="flex flex-col gap-4 pt-3">
          <Card>
            <CardHeader>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <CardTitle>Audit Log</CardTitle>
                  <CardDescription>
                    Immutable workspace security &amp; operational events.
                  </CardDescription>
                </div>
                <div className="flex items-center gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() =>
                      window.open(
                        "/api/upberth/audit-logs/export?format=json",
                        "_blank"
                      )
                    }
                  >
                    <DownloadIcon data-icon="inline-start" />
                    JSON
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() =>
                      window.open(
                        "/api/upberth/audit-logs/export?format=csv",
                        "_blank"
                      )
                    }
                  >
                    <DownloadIcon data-icon="inline-start" />
                    CSV
                  </Button>
                </div>
              </div>
            </CardHeader>
            <CardContent>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Time</TableHead>
                    <TableHead>Action</TableHead>
                    <TableHead>Target</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {auditLogs.map((l) => (
                    <TableRow key={l.id}>
                      <TableCell className="font-mono text-xs text-muted-foreground">
                        {new Date(l.created_at).toLocaleString()}
                      </TableCell>
                      <TableCell>
                        <Badge variant="outline">{l.action}</Badge>
                      </TableCell>
                      <TableCell className="font-mono text-xs">
                        {l.target_type}:{l.target_id.slice(0, 8)}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </CardContent>
          </Card>
        </TabsContent>

        <TabsContent value="system" className="pt-3">
          <Card>
            <CardHeader>
              <CardTitle>Instance &amp; Rolling Agent Versions</CardTitle>
              <CardDescription>
                Self-hostable open-source control plane status.
              </CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-3 text-xs">
              <div className="flex flex-wrap gap-2">
                <Badge variant="default">
                  Server v{versionInfo?.server_version ?? "0.1.0"}
                </Badge>
                <Badge variant="outline">
                  Protocol v{versionInfo?.protocol_version ?? 1}
                </Badge>
                <Badge variant="secondary">
                  {versionInfo?.license ?? "AGPL-3.0-only"}
                </Badge>
              </div>
              {versionInfo && versionInfo.agents.length > 0 && (
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Node</TableHead>
                      <TableHead>Agent Version</TableHead>
                      <TableHead>Status</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {versionInfo.agents.map((a) => (
                      <TableRow key={a.node_id}>
                        <TableCell className="font-medium">
                          {a.node_name}
                        </TableCell>
                        <TableCell className="font-mono text-xs">
                          v{a.agent_version}
                        </TableCell>
                        <TableCell>
                          <Badge variant="outline">{a.status}</Badge>
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              )}
            </CardContent>
          </Card>
        </TabsContent>
      </Tabs>
    </div>
  )
}
