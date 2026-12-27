"use client"

import * as React from "react"
import {
  CopyIcon,
  CpuIcon,
  DownloadIcon,
  GitBranchIcon,
  GlobeIcon,
  KeyRoundIcon,
  type LucideIcon,
  PackageIcon,
  PlugIcon,
  PlusIcon,
  SearchIcon,
  ShieldIcon,
  Trash2Icon,
  UserPlusIcon,
  UsersIcon,
} from "lucide-react"

import { DomainSetup } from "@/components/domain-setup"
import { GitDeployKeysCard } from "@/components/git-deploy-keys-card"
import { GitSourcesSection } from "@/components/git-sources-section"
import { McpSettingsSection } from "@/components/mcp-settings-section"
import { RegistriesSettingsSection } from "@/components/registries-settings-section"
import { SecuritySettingsSection } from "@/components/security-settings-section"
import { SystemUpdatesSection } from "@/components/system-updates-section"
import {
  TableCardSkeleton,
  TableRowsSkeleton,
} from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { useLiveInvalidation } from "@/components/live-events"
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
import { Avatar, AvatarFallback } from "@/components/ui/avatar"
import { Badge } from "@/components/ui/badge"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { PageHeader } from "@/components/layout/page-header"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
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
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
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
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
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
import { Skeleton } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { toast } from "@/components/ui/toast"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import type {
  ApiKeyPublic,
  AuditLogRecord,
  InvitationRecord,
  SystemVersionInfo,
  WorkspaceMemberRecord,
} from "@/lib/api-types"

export type SettingsSection =
  | "team"
  | "security"
  | "git"
  | "registries"
  | "domains"
  | "keys"
  | "mcp"
  | "audit"
  | "system"

export const SETTINGS_SECTION_LABELS: Record<SettingsSection, string> = {
  team: "Team & RBAC",
  security: "Security & 2FA",
  git: "Git Sources",
  registries: "Registries",
  domains: "Domains",
  keys: "API Keys & CLI",
  mcp: "MCP & Agents",
  audit: "Audit Logs",
  system: "System & Versions",
}

const ROLE_LABELS: Record<string, string> = {
  owner: "Owner",
  admin: "Admin",
  developer: "Developer",
  viewer: "Viewer",
}

function roleLabel(role: string): string {
  return ROLE_LABELS[role] ?? role
}

function initialsFrom(name: string, email: string): string {
  const src = name.trim() || email.trim()
  const parts = src.split(/\s+/).filter(Boolean)
  if (parts.length >= 2) {
    return `${parts[0]![0]}${parts[1]![0]}`.toUpperCase()
  }
  return src.slice(0, 2).toUpperCase()
}

function formatShortDate(iso: string | null): string {
  if (!iso) return "Never"
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return "—"
  return d.toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  })
}

function formatAuditMetadata(meta: Record<string, unknown>): string {
  const entries = Object.entries(meta)
  if (entries.length === 0) return "—"
  return entries
    .slice(0, 3)
    .map(([k, v]) => `${k}=${typeof v === "string" ? v : JSON.stringify(v)}`)
    .join(" · ")
}

const NAV_ITEMS: Array<{
  id: SettingsSection
  label: string
  icon: LucideIcon
}> = [
  { id: "team", label: SETTINGS_SECTION_LABELS.team, icon: UsersIcon },
  { id: "security", label: SETTINGS_SECTION_LABELS.security, icon: ShieldIcon },
  { id: "git", label: SETTINGS_SECTION_LABELS.git, icon: GitBranchIcon },
  {
    id: "registries",
    label: SETTINGS_SECTION_LABELS.registries,
    icon: PackageIcon,
  },
  { id: "domains", label: SETTINGS_SECTION_LABELS.domains, icon: GlobeIcon },
  { id: "keys", label: SETTINGS_SECTION_LABELS.keys, icon: KeyRoundIcon },
  { id: "mcp", label: SETTINGS_SECTION_LABELS.mcp, icon: PlugIcon },
  { id: "audit", label: SETTINGS_SECTION_LABELS.audit, icon: ShieldIcon },
  { id: "system", label: SETTINGS_SECTION_LABELS.system, icon: CpuIcon },
]

export function SettingsPanel({
  activeSection: controlledSection,
  onSelectSection,
  onUpdateAvailableChange,
  workspace,
  onDomainDirtyChange,
}: {
  activeSection?: SettingsSection
  onSelectSection?: (section: SettingsSection) => void
  onUpdateAvailableChange?: (hasUpdate: boolean) => void
  workspace?: { name: string; role: string } | null
  onDomainDirtyChange?: (dirty: boolean) => void
}) {
  const [internalSection, setInternalSection] =
    React.useState<SettingsSection>("team")
  const activeSection = controlledSection ?? internalSection
  const setActiveSection = onSelectSection ?? setInternalSection
  const role = workspace?.role
  const canManageTeam = !role || role === "admin" || role === "owner"
  const canCreateKeys = canManageTeam || role === "developer"
  const [domainDirty, setDomainDirty] = React.useState(false)
  const updateDomainDirty = React.useCallback(
    (dirty: boolean) => {
      setDomainDirty(dirty)
      onDomainDirtyChange?.(dirty)
    },
    [onDomainDirtyChange]
  )
  const [nextSection, setNextSection] = React.useState<SettingsSection | null>(
    null
  )
  function selectSection(section: SettingsSection) {
    if (section === activeSection) return
    if (activeSection === "domains" && domainDirty) setNextSection(section)
    else setActiveSection(section)
  }

  const [members, setMembers] = React.useState<WorkspaceMemberRecord[]>([])
  const [invitations, setInvitations] = React.useState<InvitationRecord[]>([])
  const [apiKeys, setApiKeys] = React.useState<ApiKeyPublic[]>([])
  const [auditLogs, setAuditLogs] = React.useState<AuditLogRecord[]>([])
  const [versionInfo, setVersionInfo] =
    React.useState<SystemVersionInfo | null>(null)
  const [loading, setLoading] = React.useState(true)
  const [loadingError, setLoadingError] = React.useState(false)

  // Invite modal state
  const [inviteOpen, setInviteOpen] = React.useState(false)
  const [inviteEmail, setInviteEmail] = React.useState("")
  const [inviteRole, setInviteRole] = React.useState("developer")
  const [inviting, setInviting] = React.useState(false)
  const [createdInviteToken, setCreatedInviteToken] = React.useState<
    string | null
  >(null)

  // Remove member confirmation
  const [removeMemberTarget, setRemoveMemberTarget] =
    React.useState<WorkspaceMemberRecord | null>(null)
  const [removingMember, setRemovingMember] = React.useState(false)

  // Create API key modal state
  const [keyOpen, setKeyOpen] = React.useState(false)
  const [keyName, setKeyName] = React.useState("")
  const [keyRole, setKeyRole] = React.useState("developer")
  const [creatingKey, setCreatingKey] = React.useState(false)
  const [createdKeySecret, setCreatedKeySecret] = React.useState<string | null>(
    null
  )

  // Revoke API key confirmation
  const [revokeKeyTarget, setRevokeKeyTarget] =
    React.useState<ApiKeyPublic | null>(null)
  const [revokingKey, setRevokingKey] = React.useState(false)

  // Audit log filter
  const [auditFilter, setAuditFilter] = React.useState("")

  const loadSettings = React.useCallback(async () => {
    try {
      const [memRes, invRes, keyRes, audRes, verRes] = await Promise.all([
        fetch("/api/upberth/workspace/members", { cache: "no-store" }),
        fetch("/api/upberth/workspace/invitations", { cache: "no-store" }),
        fetch("/api/upberth/api-keys", { cache: "no-store" }),
        fetch("/api/upberth/audit-logs?limit=50", { cache: "no-store" }),
        fetch("/api/upberth/system/version", { cache: "no-store" }),
      ])
      setLoadingError(
        [memRes, invRes, keyRes, audRes, verRes].some(
          (response) => !response.ok && response.status !== 403
        )
      )

      if (memRes.ok) {
        const memData = (await memRes.json()) as {
          members?: WorkspaceMemberRecord[]
        }
        setMembers(Array.isArray(memData?.members) ? memData.members : [])
      }
      if (invRes.ok) {
        const invData = (await invRes.json()) as {
          invitations?: InvitationRecord[]
        }
        setInvitations(
          Array.isArray(invData?.invitations) ? invData.invitations : []
        )
      }
      if (keyRes.ok) {
        const keyData = (await keyRes.json()) as { api_keys?: ApiKeyPublic[] }
        setApiKeys(Array.isArray(keyData?.api_keys) ? keyData.api_keys : [])
      }
      if (audRes.ok) {
        const audData = (await audRes.json()) as {
          audit_logs?: AuditLogRecord[]
        }
        setAuditLogs(
          Array.isArray(audData?.audit_logs) ? audData.audit_logs : []
        )
      }
      if (verRes.ok) {
        setVersionInfo((await verRes.json()) as SystemVersionInfo)
      }
    } catch {
      setLoadingError(true)
    } finally {
      setLoading(false)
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

  useLiveInvalidation(["settings"], () => {
    void loadSettings()
  })

  async function sendInvite(e: React.FormEvent) {
    e.preventDefault()
    setInviting(true)
    try {
      const res = await fetch("/api/upberth/workspace/invitations", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ email: inviteEmail.trim(), role: inviteRole }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to create invitation",
          description: (data as { error?: string }).error,
        })
        return
      }
      setInviteOpen(false)
      setInviteEmail("")
      setCreatedInviteToken((data as { token: string }).token)
      toast.add({ type: "success", title: "Invitation created" })
      await loadSettings()
    } finally {
      setInviting(false)
    }
  }

  async function handleUpdateRole(member: WorkspaceMemberRecord, role: string) {
    const res = await fetch(
      `/api/upberth/workspace/members/${member.user_id}`,
      {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ role }),
      }
    )
    if (res.ok) {
      toast.add({
        type: "success",
        title: "Role updated",
        description: `${member.display_name} → ${roleLabel(role)}`,
      })
      await loadSettings()
    } else {
      const data = await res.json().catch(() => ({}))
      toast.add({
        type: "error",
        title: "Failed to update role",
        description: (data as { error?: string }).error,
      })
    }
  }

  async function handleRemoveMember() {
    if (!removeMemberTarget) return
    setRemovingMember(true)
    try {
      const res = await fetch(
        `/api/upberth/workspace/members/${removeMemberTarget.user_id}`,
        { method: "DELETE" }
      )
      if (res.ok) {
        const removedName = removeMemberTarget.display_name
        setRemoveMemberTarget(null)
        toast.add({
          type: "success",
          title: "Member removed",
          description: removedName,
        })
        await loadSettings()
      } else {
        toast.add({ type: "error", title: "Failed to remove member" })
      }
    } finally {
      setRemovingMember(false)
    }
  }

  async function createApiKey(e: React.FormEvent) {
    e.preventDefault()
    setCreatingKey(true)
    try {
      const res = await fetch("/api/upberth/api-keys", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name: keyName.trim(), role: keyRole }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to create API key",
          description: (data as { error?: string }).error,
        })
        return
      }
      setKeyOpen(false)
      setKeyName("")
      setCreatedKeySecret((data as { secret: string }).secret)
      toast.add({ type: "success", title: "API key generated" })
      await loadSettings()
    } finally {
      setCreatingKey(false)
    }
  }

  async function handleRevokeKey() {
    if (!revokeKeyTarget) return
    setRevokingKey(true)
    try {
      const res = await fetch(`/api/upberth/api-keys/${revokeKeyTarget.id}`, {
        method: "DELETE",
      })
      if (res.ok) {
        const revokedName = revokeKeyTarget.name
        setRevokeKeyTarget(null)
        toast.add({
          type: "success",
          title: "API key revoked",
          description: revokedName,
        })
        await loadSettings()
      } else {
        toast.add({ type: "error", title: "Failed to revoke API key" })
      }
    } finally {
      setRevokingKey(false)
    }
  }

  function copyText(value: string, label: string) {
    void navigator.clipboard.writeText(value)
    toast.add({ type: "success", title: `${label} copied` })
  }

  const filteredAuditLogs = React.useMemo(() => {
    const q = auditFilter.trim().toLowerCase()
    if (!q) return auditLogs
    return auditLogs.filter(
      (l) =>
        l.action.toLowerCase().includes(q) ||
        l.target_type.toLowerCase().includes(q) ||
        l.target_id.toLowerCase().includes(q)
    )
  }, [auditLogs, auditFilter])

  return (
    <div className="flex flex-col gap-5">
      <PageHeader
        title="Workspace Settings"
        status={
          workspace && (
            <Badge variant="outline">
              {workspace.name} / {roleLabel(workspace.role)}
            </Badge>
          )
        }
      />

      <Separator />

      <div className="flex flex-col gap-6 md:flex-row md:items-start">
        <aside className="relative w-full shrink-0 md:w-52 md:border-r md:pr-4">
          <div className="md:hidden">
            <Select
              value={activeSection}
              onValueChange={(section) => {
                if (section) selectSection(section)
              }}
            >
              <SelectTrigger aria-label="Settings section" className="w-full">
                <SelectValue>
                  {SETTINGS_SECTION_LABELS[activeSection]}
                </SelectValue>
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  {NAV_ITEMS.map((item) => (
                    <SelectItem key={item.id} value={item.id}>
                      {item.label}
                    </SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
          </div>
          <nav
            aria-label="Settings menu"
            className="hidden flex-col gap-1 md:flex"
          >
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon
              const isActive = activeSection === item.id
              return (
                <Button
                  key={item.id}
                  type="button"
                  variant={isActive ? "secondary" : "ghost"}
                  aria-current={isActive ? "page" : undefined}
                  onClick={() => selectSection(item.id)}
                  className="w-full justify-start"
                >
                  <Icon data-icon="inline-start" />
                  <span className="truncate">{item.label}</span>
                </Button>
              )
            })}
          </nav>
        </aside>

        <div className="flex min-w-0 flex-1 flex-col gap-5">
          {loadingError && (
            <Alert>
              <AlertTitle>Some settings could not be loaded</AlertTitle>
              <AlertDescription>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => void loadSettings()}
                >
                  Retry
                </Button>
              </AlertDescription>
            </Alert>
          )}
          {/* TEAM & RBAC */}
          {activeSection === "team" && (
            <>
              <Card>
                <CardHeader>
                  <CardTitle className="inline-flex items-center gap-2">
                    <span>Members</span>
                    {loading && members.length === 0 ? (
                      <Skeleton className="h-4 w-7" />
                    ) : (
                      <span className="text-muted-foreground">
                        ({members.length})
                      </span>
                    )}
                  </CardTitle>
                  <CardAction>
                    <Button
                      size="sm"
                      disabled={!canManageTeam}
                      onClick={() => setInviteOpen(true)}
                    >
                      <UserPlusIcon data-icon="inline-start" />
                      Invite Member
                    </Button>
                  </CardAction>
                </CardHeader>

                <CardContent>
                  {!loading && members.length === 0 ? (
                    <Empty>
                      <EmptyHeader>
                        <EmptyMedia variant="icon">
                          <UsersIcon />
                        </EmptyMedia>
                        <EmptyTitle>No members yet</EmptyTitle>
                        <EmptyDescription>
                          Invite teammates to collaborate in this workspace.
                        </EmptyDescription>
                      </EmptyHeader>
                    </Empty>
                  ) : (
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Member</TableHead>
                          <TableHead>Role</TableHead>
                          <TableHead>Joined</TableHead>
                          <TableHead className="w-12" />
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {loading && members.length === 0 ? (
                          <TableRowsSkeleton
                            columns={["avatar", "badge", "mono", "action"]}
                            rows={3}
                          />
                        ) : (
                          members.map((m) => (
                            <TableRow key={m.user_id}>
                              <TableCell>
                                <div className="flex items-center gap-2.5">
                                  <Avatar className="size-7">
                                    <AvatarFallback className="text-xs font-medium">
                                      {initialsFrom(m.display_name, m.email)}
                                    </AvatarFallback>
                                  </Avatar>
                                  <div className="flex min-w-0 flex-col">
                                    <span className="truncate font-medium">
                                      {m.display_name}
                                    </span>
                                    <span className="truncate font-mono text-xs text-muted-foreground">
                                      {m.email}
                                    </span>
                                  </div>
                                </div>
                              </TableCell>
                              <TableCell>
                                {(() => {
                                  const locked =
                                    m.role === "owner" || !canManageTeam
                                  const select = (
                                    <Select
                                      value={m.role}
                                      disabled={locked}
                                      onValueChange={(nextRole) => {
                                        if (
                                          !locked &&
                                          nextRole &&
                                          nextRole !== m.role
                                        ) {
                                          void handleUpdateRole(m, nextRole)
                                        }
                                      }}
                                    >
                                      <SelectTrigger
                                        size="sm"
                                        className="w-32"
                                        aria-label={`Role for ${m.display_name}`}
                                      >
                                        <SelectValue>
                                          {roleLabel(m.role)}
                                        </SelectValue>
                                      </SelectTrigger>
                                      <SelectContent>
                                        <SelectGroup>
                                          {m.role === "owner" && (
                                            <SelectItem value="owner">
                                              Owner
                                            </SelectItem>
                                          )}
                                          <SelectItem value="admin">
                                            Admin
                                          </SelectItem>
                                          <SelectItem value="developer">
                                            Developer
                                          </SelectItem>
                                          <SelectItem value="viewer">
                                            Viewer
                                          </SelectItem>
                                        </SelectGroup>
                                      </SelectContent>
                                    </Select>
                                  )
                                  if (m.role !== "owner") return select
                                  return (
                                    <Tooltip>
                                      <TooltipTrigger
                                        render={
                                          <span className="inline-flex cursor-not-allowed">
                                            {select}
                                          </span>
                                        }
                                      />
                                      <TooltipContent>
                                        Workspace owner role cannot be changed
                                      </TooltipContent>
                                    </Tooltip>
                                  )
                                })()}
                              </TableCell>
                              <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                                {formatShortDate(m.joined_at)}
                              </TableCell>
                              <TableCell className="text-right">
                                {m.role !== "owner" && (
                                  <Button
                                    size="icon-sm"
                                    variant="ghost"
                                    aria-label={`Remove ${m.display_name}`}
                                    disabled={!canManageTeam}
                                    onClick={() => setRemoveMemberTarget(m)}
                                  >
                                    <Trash2Icon />
                                  </Button>
                                )}
                              </TableCell>
                            </TableRow>
                          ))
                        )}
                      </TableBody>
                    </Table>
                  )}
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
                          <TableHead>Expires</TableHead>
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
                              <Badge variant="outline">
                                {roleLabel(inv.role)}
                              </Badge>
                            </TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                              {formatShortDate(inv.expires_at)}
                            </TableCell>
                            <TableCell>
                              <StatusIndicator
                                status={
                                  inv.accepted_at ? "accepted" : "pending"
                                }
                              />
                            </TableCell>
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  </CardContent>
                </Card>
              )}
            </>
          )}

          {/* API KEYS & CLI */}
          {activeSection === "keys" && (
            <>
              <Card>
                <CardHeader>
                  <CardTitle>API Keys &amp; CLI</CardTitle>
                  <CardAction>
                    <Button
                      size="sm"
                      disabled={!canCreateKeys}
                      onClick={() => setKeyOpen(true)}
                    >
                      <PlusIcon data-icon="inline-start" />
                      Create API Key
                    </Button>
                  </CardAction>
                </CardHeader>

                <CardContent>
                  {loading && apiKeys.length === 0 ? (
                    <TableCardSkeleton
                      headers={[
                        "Name",
                        "Prefix",
                        "Role",
                        "Last Used",
                        "Status",
                        "",
                      ]}
                      columns={[
                        "text",
                        "mono",
                        "badge",
                        "mono",
                        "status",
                        "action",
                      ]}
                      rows={2}
                      label="Loading API keys…"
                    />
                  ) : apiKeys.length === 0 ? (
                    <Empty>
                      <EmptyHeader>
                        <EmptyMedia variant="icon">
                          <KeyRoundIcon />
                        </EmptyMedia>
                        <EmptyTitle>No API keys created yet</EmptyTitle>
                      </EmptyHeader>
                      <EmptyContent>
                        <Button
                          variant="outline"
                          disabled={!canCreateKeys}
                          onClick={() => setKeyOpen(true)}
                        >
                          <PlusIcon data-icon="inline-start" />
                          Create API Key
                        </Button>
                      </EmptyContent>
                    </Empty>
                  ) : (
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Name</TableHead>
                          <TableHead>Prefix</TableHead>
                          <TableHead>Role</TableHead>
                          <TableHead>Last Used</TableHead>
                          <TableHead>Status</TableHead>
                          <TableHead className="w-12" />
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {apiKeys.map((k) => (
                          <TableRow key={k.id}>
                            <TableCell className="font-medium">
                              {k.name}
                            </TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground">
                              {k.key_prefix}…
                            </TableCell>
                            <TableCell>
                              <Badge variant="outline">
                                {roleLabel(k.role)}
                              </Badge>
                            </TableCell>
                            <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                              {formatShortDate(k.last_used_at)}
                            </TableCell>
                            <TableCell>
                              <StatusIndicator
                                status={k.revoked_at ? "revoked" : "active"}
                              />
                            </TableCell>
                            <TableCell className="text-right">
                              {!k.revoked_at && (
                                <Button
                                  size="icon-sm"
                                  variant="ghost"
                                  aria-label={`Revoke ${k.name}`}
                                  disabled={!canManageTeam}
                                  onClick={() => setRevokeKeyTarget(k)}
                                >
                                  <Trash2Icon />
                                </Button>
                              )}
                            </TableCell>
                          </TableRow>
                        ))}
                      </TableBody>
                    </Table>
                  )}
                </CardContent>
              </Card>
            </>
          )}

          {/* AUDIT LOGS */}
          {activeSection === "audit" && (
            <Card>
              <CardHeader>
                <CardTitle>Audit Logs</CardTitle>
                <CardAction>
                  <div className="flex flex-wrap items-center gap-2">
                    <InputGroup className="h-8 w-56">
                      <InputGroupAddon>
                        <SearchIcon />
                      </InputGroupAddon>
                      <InputGroupInput
                        value={auditFilter}
                        onChange={(e) => setAuditFilter(e.target.value)}
                        placeholder="Filter action or target..."
                        className="text-xs"
                      />
                    </InputGroup>

                    <DropdownMenu>
                      <DropdownMenuTrigger
                        render={<Button size="sm" variant="outline" />}
                      >
                        <DownloadIcon data-icon="inline-start" />
                        Export
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        <DropdownMenuGroup>
                          <DropdownMenuItem
                            onClick={() =>
                              window.open(
                                "/api/upberth/audit-logs/export?format=json",
                                "_blank"
                              )
                            }
                          >
                            <DownloadIcon />
                            <span>Export JSON</span>
                          </DropdownMenuItem>
                          <DropdownMenuItem
                            onClick={() =>
                              window.open(
                                "/api/upberth/audit-logs/export?format=csv",
                                "_blank"
                              )
                            }
                          >
                            <DownloadIcon />
                            <span>Export CSV</span>
                          </DropdownMenuItem>
                        </DropdownMenuGroup>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </div>
                </CardAction>
              </CardHeader>

              <CardContent>
                {loading && auditLogs.length === 0 ? (
                  <TableCardSkeleton
                    headers={["Time", "Action", "Target", "Details"]}
                    columns={["mono", "badge", "mono", "text"]}
                    rows={5}
                    label="Loading audit logs…"
                  />
                ) : filteredAuditLogs.length === 0 ? (
                  <Empty>
                    <EmptyHeader>
                      <EmptyMedia variant="icon">
                        <ShieldIcon />
                      </EmptyMedia>
                      <EmptyTitle>
                        {auditLogs.length === 0
                          ? "No audit events recorded yet"
                          : "No matching audit events"}
                      </EmptyTitle>
                    </EmptyHeader>
                  </Empty>
                ) : (
                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead>Time</TableHead>
                        <TableHead>Action</TableHead>
                        <TableHead>Target</TableHead>
                        <TableHead>Details</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {filteredAuditLogs.map((l) => (
                        <TableRow key={l.id}>
                          <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                            {formatShortDate(l.created_at)}
                          </TableCell>
                          <TableCell>
                            <Badge variant="outline" className="font-mono">
                              {l.action}
                            </Badge>
                          </TableCell>
                          <TableCell className="font-mono text-xs text-muted-foreground">
                            {l.target_type}:{l.target_id.slice(0, 8)}
                          </TableCell>
                          <TableCell className="max-w-xs truncate font-mono text-xs text-muted-foreground">
                            {formatAuditMetadata(l.metadata)}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                )}
              </CardContent>
            </Card>
          )}

          {/* SECURITY & 2FA */}
          {activeSection === "security" && <SecuritySettingsSection />}

          {/* GIT SOURCES */}
          {activeSection === "git" && (
            <div className="flex flex-col gap-6">
              <GitSourcesSection />
              <GitDeployKeysCard />
            </div>
          )}

          {/* CONTAINER REGISTRIES */}
          {activeSection === "registries" && <RegistriesSettingsSection />}

          {/* DOMAINS */}
          {activeSection === "domains" && (
            <DomainSetup onDirtyChange={updateDomainDirty} />
          )}

          {/* MCP & AGENTS */}
          {activeSection === "mcp" && (
            <McpSettingsSection workspace={workspace} />
          )}

          {/* SYSTEM & VERSIONS */}
          {activeSection === "system" && (
            <SystemUpdatesSection
              license={versionInfo?.license}
              onUpdateAvailableChange={onUpdateAvailableChange}
            />
          )}
        </div>
      </div>

      {/* Invite Member Modal */}
      <Dialog open={inviteOpen} onOpenChange={setInviteOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Invite Team Member</DialogTitle>
            <DialogDescription>
              Generate a one-time invitation token for this workspace.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={sendInvite} className="flex flex-col gap-4">
            <FieldGroup>
              <Field>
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
                    <SelectValue>{roleLabel(inviteRole)}</SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="admin">Admin</SelectItem>
                      <SelectItem value="developer">Developer</SelectItem>
                      <SelectItem value="viewer">Viewer</SelectItem>
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => setInviteOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={inviting}>
                {inviting ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <UserPlusIcon data-icon="inline-start" />
                )}
                {inviting ? "Creating…" : "Create Invite"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* Create API Key Modal */}
      <AlertDialog
        open={nextSection !== null}
        onOpenChange={(open) => {
          if (!open) setNextSection(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Discard unsaved domain changes?</AlertDialogTitle>
            <AlertDialogDescription>
              Stay on Domains to save the current configuration, or discard the
              draft to open another section.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep editing</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                if (nextSection) setActiveSection(nextSection)
                updateDomainDirty(false)
                setNextSection(null)
              }}
            >
              Discard changes
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <Dialog open={keyOpen} onOpenChange={setKeyOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Create API Key</DialogTitle>
            <DialogDescription>
              Use scoped API keys to authenticate the Upberth CLI or CI/CD
              pipelines.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={createApiKey} className="flex flex-col gap-4">
            <FieldGroup>
              <Field>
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
                    <SelectValue>{roleLabel(keyRole)}</SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="owner">Owner</SelectItem>
                      <SelectItem value="admin">Admin</SelectItem>
                      <SelectItem value="developer">Developer</SelectItem>
                      <SelectItem value="viewer">Viewer</SelectItem>
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => setKeyOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={creatingKey}>
                {creatingKey ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <PlusIcon data-icon="inline-start" />
                )}
                {creatingKey ? "Generating…" : "Generate Key"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* One-time Invitation Token Modal */}
      <Dialog
        open={Boolean(createdInviteToken)}
        onOpenChange={(open) => {
          if (!open) setCreatedInviteToken(null)
        }}
      >
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Invitation Token</DialogTitle>
            <DialogDescription>
              This token is shown once. Copy and share it with your teammate to
              join the workspace.
            </DialogDescription>
          </DialogHeader>
          {createdInviteToken && (
            <pre className="overflow-x-auto rounded-lg bg-muted p-3 font-mono text-xs break-all whitespace-pre-wrap">
              {createdInviteToken}
            </pre>
          )}
          <DialogFooter>
            {createdInviteToken && (
              <Button
                variant="outline"
                onClick={() => copyText(createdInviteToken, "Invitation token")}
              >
                <CopyIcon data-icon="inline-start" />
                Copy Token
              </Button>
            )}
            <Button onClick={() => setCreatedInviteToken(null)}>Done</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* One-time API Key Secret Modal */}
      <Dialog
        open={Boolean(createdKeySecret)}
        onOpenChange={(open) => {
          if (!open) setCreatedKeySecret(null)
        }}
      >
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>API Key Secret</DialogTitle>
            <DialogDescription>
              Store this secret securely now. You will not be able to view it
              again after closing this dialog.
            </DialogDescription>
          </DialogHeader>
          {createdKeySecret && (
            <div className="flex flex-col gap-2">
              <pre className="overflow-x-auto rounded-lg bg-muted p-3 font-mono text-xs break-all whitespace-pre-wrap">
                {createdKeySecret}
              </pre>
              <pre className="overflow-x-auto rounded-lg bg-muted/60 p-2.5 font-mono text-xs break-all whitespace-pre-wrap text-muted-foreground">
                UPBERTH_API_KEY={createdKeySecret} upberth apps
              </pre>
            </div>
          )}
          <DialogFooter>
            {createdKeySecret && (
              <Button
                variant="outline"
                onClick={() => copyText(createdKeySecret, "API key")}
              >
                <CopyIcon data-icon="inline-start" />
                Copy Key
              </Button>
            )}
            <Button onClick={() => setCreatedKeySecret(null)}>Done</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* Remove Member Confirmation */}
      <AlertDialog
        open={Boolean(removeMemberTarget)}
        onOpenChange={(open) => {
          if (!open) setRemoveMemberTarget(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Remove &ldquo;{removeMemberTarget?.display_name}&rdquo;?
            </AlertDialogTitle>
            <AlertDialogDescription>
              This user will immediately lose access to this workspace.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={removingMember}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={removingMember}
              onClick={() => void handleRemoveMember()}
            >
              {removingMember && <Spinner data-icon="inline-start" />}
              {removingMember ? "Removing…" : "Remove Member"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      {/* Revoke API Key Confirmation */}
      <AlertDialog
        open={Boolean(revokeKeyTarget)}
        onOpenChange={(open) => {
          if (!open) setRevokeKeyTarget(null)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Revoke API key &ldquo;{revokeKeyTarget?.name}&rdquo;?
            </AlertDialogTitle>
            <AlertDialogDescription>
              Any CLI sessions or CI/CD workflows using this key will stop
              authenticating immediately.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={revokingKey}>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={revokingKey}
              onClick={() => void handleRevokeKey()}
            >
              {revokingKey && <Spinner data-icon="inline-start" />}
              {revokingKey ? "Revoking…" : "Revoke Key"}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
