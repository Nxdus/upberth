"use client"

import * as React from "react"
import Link from "next/link"
import {
  CheckIcon,
  CopyIcon,
  CpuIcon,
  DownloadIcon,
  GitBranchIcon,
  GlobeIcon,
  KeyRoundIcon,
  NetworkIcon,
  PlusIcon,
  ScaleIcon,
  SearchIcon,
  ServerIcon,
  ShieldIcon,
  TerminalIcon,
  Trash2Icon,
  UserPlusIcon,
  UsersIcon,
} from "lucide-react"

import { DomainSetup } from "@/components/domain-setup"
import { GitSourcesSection } from "@/components/git-sources-section"
import { SecuritySettingsSection } from "@/components/security-settings-section"
import {
  TableCardSkeleton,
  TableRowsSkeleton,
} from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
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
import { Button } from "@/components/ui/button"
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
import type {
  ApiKeyPublic,
  AuditLogRecord,
  InvitationRecord,
  SystemVersionInfo,
  WorkspaceMemberRecord,
} from "@/lib/api-types"
import { cn } from "@/lib/utils"

export type SettingsSection =
  | "team"
  | "security"
  | "git"
  | "domains"
  | "keys"
  | "audit"
  | "system"

export const SETTINGS_SECTION_LABELS: Record<SettingsSection, string> = {
  team: "Team & RBAC",
  security: "Security & 2FA",
  git: "Git Sources",
  domains: "Domains",
  keys: "API Keys & CLI",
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
  icon: React.ComponentType<{ className?: string }>
}> = [
  { id: "team", label: SETTINGS_SECTION_LABELS.team, icon: UsersIcon },
  { id: "security", label: SETTINGS_SECTION_LABELS.security, icon: ShieldIcon },
  { id: "git", label: SETTINGS_SECTION_LABELS.git, icon: GitBranchIcon },
  { id: "domains", label: SETTINGS_SECTION_LABELS.domains, icon: GlobeIcon },
  { id: "keys", label: SETTINGS_SECTION_LABELS.keys, icon: KeyRoundIcon },
  { id: "audit", label: SETTINGS_SECTION_LABELS.audit, icon: ShieldIcon },
  { id: "system", label: SETTINGS_SECTION_LABELS.system, icon: CpuIcon },
]

export function SettingsPanel({
  activeSection: controlledSection,
  onSelectSection,
}: {
  activeSection?: SettingsSection
  onSelectSection?: (section: SettingsSection) => void
}) {
  const [internalSection, setInternalSection] =
    React.useState<SettingsSection>("team")
  const activeSection = controlledSection ?? internalSection
  const setActiveSection = onSelectSection ?? setInternalSection

  const [members, setMembers] = React.useState<WorkspaceMemberRecord[]>([])
  const [invitations, setInvitations] = React.useState<InvitationRecord[]>([])
  const [apiKeys, setApiKeys] = React.useState<ApiKeyPublic[]>([])
  const [auditLogs, setAuditLogs] = React.useState<AuditLogRecord[]>([])
  const [versionInfo, setVersionInfo] =
    React.useState<SystemVersionInfo | null>(null)
  const [loading, setLoading] = React.useState(true)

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
    const res = await fetch(`/api/upberth/workspace/members/${member.user_id}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ role }),
    })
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

  const cliExample = "UPBERTH_API_KEY=<your-api-key> upberth apps"

  return (
    <div className="flex flex-col gap-5">
      <h1 className="font-heading text-lg font-semibold tracking-tight">
        Workspace Settings
      </h1>

      <Separator />

      <div className="flex flex-col gap-6 md:flex-row md:items-start">
        <aside className="w-full shrink-0 md:w-52 md:border-r md:pr-4">
          <nav
            aria-label="Settings menu"
            className="flex flex-row gap-1 overflow-x-auto pb-1 md:flex-col md:overflow-visible md:pb-0"
          >
            {NAV_ITEMS.map((item) => {
              const Icon = item.icon
              const isActive = activeSection === item.id
              return (
                <button
                  key={item.id}
                  type="button"
                  aria-current={isActive ? "page" : undefined}
                  onClick={() => setActiveSection(item.id)}
                  className={cn(
                    "flex shrink-0 items-center gap-2 px-3 py-2 text-left text-xs transition-colors hover:bg-muted hover:text-foreground md:w-full",
                    isActive
                      ? "bg-accent font-medium text-accent-foreground md:border-l-2 md:border-primary"
                      : "text-muted-foreground"
                  )}
                >
                  <Icon className="size-4 shrink-0" />
                  <span className="truncate">{item.label}</span>
                </button>
              )
            })}
          </nav>
        </aside>

        <div className="flex min-w-0 flex-1 flex-col gap-5">
          {/* TEAM & RBAC */}
          {activeSection === "team" && (
            <>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="inline-flex items-center gap-2 font-heading text-sm font-medium">
                  <span>Members</span>
                  {loading && members.length === 0 ? (
                    <Skeleton className="h-4 w-7" />
                  ) : (
                    <span>({members.length})</span>
                  )}
                </h2>
                <Button size="sm" onClick={() => setInviteOpen(true)}>
                  <UserPlusIcon data-icon="inline-start" />
                  Invite Member
                </Button>
              </div>

              <div className="overflow-x-auto border bg-card">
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
                              <AvatarFallback className="text-[10px] font-medium">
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
                          {m.role === "owner" ? (
                            <Badge variant="outline">Owner</Badge>
                          ) : (
                            <Select
                              value={m.role}
                              onValueChange={(nextRole) => {
                                if (nextRole && nextRole !== m.role) {
                                  void handleUpdateRole(m, nextRole)
                                }
                              }}
                            >
                              <SelectTrigger size="sm" className="w-32">
                                <SelectValue>{roleLabel(m.role)}</SelectValue>
                              </SelectTrigger>
                              <SelectContent>
                                <SelectGroup>
                                  <SelectItem value="admin">Admin</SelectItem>
                                  <SelectItem value="developer">
                                    Developer
                                  </SelectItem>
                                  <SelectItem value="viewer">Viewer</SelectItem>
                                </SelectGroup>
                              </SelectContent>
                            </Select>
                          )}
                        </TableCell>
                        <TableCell className="font-mono text-xs text-muted-foreground tabular-nums">
                          {formatShortDate(m.joined_at)}
                        </TableCell>
                        <TableCell className="text-right">
                          {m.role !== "owner" && (
                            <Button
                              size="icon-xs"
                              variant="ghost"
                              aria-label={`Remove ${m.display_name}`}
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
              </div>

              {invitations.length > 0 && (
                <section className="flex flex-col gap-3">
                  <h3 className="font-heading text-xs font-medium text-muted-foreground">
                    Invitations ({invitations.length})
                  </h3>
                  <div className="border bg-card">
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
                  </div>
                </section>
              )}
            </>
          )}

          {/* API KEYS & CLI */}
          {activeSection === "keys" && (
            <>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="font-heading text-sm font-medium">
                  API Keys &amp; CLI
                </h2>
                <Button size="sm" onClick={() => setKeyOpen(true)}>
                  <PlusIcon data-icon="inline-start" />
                  Create API Key
                </Button>
              </div>

              {loading && apiKeys.length === 0 ? (
                <TableCardSkeleton
                  headers={["Name", "Prefix", "Role", "Last Used", "Status", ""]}
                  columns={["text", "mono", "badge", "mono", "status", "action"]}
                  rows={2}
                  label="Loading API keys…"
                />
              ) : apiKeys.length === 0 ? (
                <Empty className="border bg-card py-10">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <KeyRoundIcon />
                    </EmptyMedia>
                    <EmptyTitle>No API keys created yet</EmptyTitle>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => setKeyOpen(true)}
                    >
                      <PlusIcon data-icon="inline-start" />
                      Create API Key
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : (
                <div className="border bg-card">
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
                            <Badge variant="outline">{roleLabel(k.role)}</Badge>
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
                                size="icon-xs"
                                variant="ghost"
                                aria-label={`Revoke ${k.name}`}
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
                </div>
              )}

              <div className="flex flex-wrap items-center justify-between gap-3 border bg-card px-4 py-3 text-xs">
                <div className="flex min-w-0 items-center gap-2.5">
                  <TerminalIcon className="size-3.5 shrink-0 text-muted-foreground" />
                  <code className="truncate font-mono text-muted-foreground">
                    {cliExample}
                  </code>
                </div>
                <Button
                  size="xs"
                  variant="ghost"
                  onClick={() => copyText(cliExample, "CLI command")}
                >
                  <CopyIcon data-icon="inline-start" />
                  Copy
                </Button>
              </div>
            </>
          )}

          {/* AUDIT LOGS */}
          {activeSection === "audit" && (
            <>
              <div className="flex flex-wrap items-center justify-between gap-3">
                <h2 className="font-heading text-sm font-medium">Audit Logs</h2>
                <div className="flex flex-wrap items-center gap-2">
                  <div className="relative">
                    <SearchIcon className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <Input
                      value={auditFilter}
                      onChange={(e) => setAuditFilter(e.target.value)}
                      placeholder="Filter action or target..."
                      className="h-7 w-56 pl-8 text-xs"
                    />
                  </div>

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
              </div>

              {loading && auditLogs.length === 0 ? (
                <TableCardSkeleton
                  headers={["Time", "Action", "Target", "Details"]}
                  columns={["mono", "badge", "mono", "text"]}
                  rows={5}
                  label="Loading audit logs…"
                />
              ) : filteredAuditLogs.length === 0 ? (
                <Empty className="border bg-card py-10">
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
                <div className="overflow-x-auto border bg-card">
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
                </div>
              )}
            </>
          )}

          {/* SECURITY & 2FA */}
          {activeSection === "security" && <SecuritySettingsSection />}

          {/* GIT SOURCES */}
          {activeSection === "git" && <GitSourcesSection />}

          {/* DOMAINS */}
          {activeSection === "domains" && <DomainSetup />}

          {/* SYSTEM & VERSIONS */}
          {activeSection === "system" && (
            <>
              <h2 className="font-heading text-sm font-medium">
                System &amp; Versions
              </h2>

              <section className="grid grid-cols-1 gap-px border bg-border sm:grid-cols-3">
                <div className="flex flex-col justify-between gap-2 bg-card p-4">
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <span>Control Plane</span>
                    <ServerIcon className="size-3.5" />
                  </div>
                  <div className="flex flex-col gap-0.5">
                    {loading && !versionInfo ? (
                      <Skeleton className="h-6 w-20" />
                    ) : (
                      <span className="font-heading text-xl font-semibold tabular-nums">
                        v{versionInfo?.server_version ?? "0.1.0"}
                      </span>
                    )}
                    <span className="font-mono text-xs text-muted-foreground">
                      upberth-server
                    </span>
                  </div>
                </div>

                <div className="flex flex-col justify-between gap-2 bg-card p-4">
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <span>Wire Protocol</span>
                    <NetworkIcon className="size-3.5" />
                  </div>
                  <div className="flex flex-col gap-0.5">
                    {loading && !versionInfo ? (
                      <Skeleton className="h-6 w-12" />
                    ) : (
                      <span className="font-heading text-xl font-semibold tabular-nums">
                        v{versionInfo?.protocol_version ?? 1}
                      </span>
                    )}
                    <span className="font-mono text-xs text-muted-foreground">
                      Agent WebSocket
                    </span>
                  </div>
                </div>

                <div className="flex flex-col justify-between gap-2 bg-card p-4">
                  <div className="flex items-center justify-between text-xs text-muted-foreground">
                    <span>License</span>
                    <ScaleIcon className="size-3.5" />
                  </div>
                  <div className="flex flex-col gap-0.5">
                    {loading && !versionInfo ? (
                      <Skeleton className="h-6 w-32" />
                    ) : (
                      <span className="font-heading text-xl font-semibold">
                        {versionInfo?.license ?? "AGPL-3.0-only"}
                      </span>
                    )}
                    <span className="font-mono text-xs text-muted-foreground">
                      Open Source
                    </span>
                  </div>
                </div>
              </section>

              <section className="flex flex-col gap-3">
                <h3 className="font-heading text-xs font-medium text-muted-foreground">
                  Connected Agents
                </h3>

                {loading && !versionInfo ? (
                  <TableCardSkeleton
                    headers={["Node", "Agent Version", "Compatibility", "Status"]}
                    columns={["text", "mono", "text", "status"]}
                    rows={2}
                    label="Loading connected agents…"
                  />
                ) : !versionInfo || versionInfo.agents.length === 0 ? (
                  <Empty className="border bg-card py-10">
                    <EmptyHeader>
                      <EmptyMedia variant="icon">
                        <CpuIcon />
                      </EmptyMedia>
                      <EmptyTitle>No agents connected</EmptyTitle>
                    </EmptyHeader>
                  </Empty>
                ) : (
                  <div className="border bg-card">
                    <Table>
                      <TableHeader>
                        <TableRow>
                          <TableHead>Node</TableHead>
                          <TableHead>Agent Version</TableHead>
                          <TableHead>Compatibility</TableHead>
                          <TableHead>Status</TableHead>
                          <TableHead className="w-24" />
                        </TableRow>
                      </TableHeader>
                      <TableBody>
                        {versionInfo.agents.map((a) => {
                          const matchesServer =
                            a.agent_version === versionInfo.server_version
                          return (
                            <TableRow key={a.node_id}>
                              <TableCell className="font-medium">
                                <Link
                                  href={`/nodes/${a.node_id}`}
                                  className="hover:underline"
                                >
                                  {a.node_name}
                                </Link>
                              </TableCell>
                              <TableCell className="font-mono text-xs">
                                v{a.agent_version}
                              </TableCell>
                              <TableCell>
                                {matchesServer ? (
                                  <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
                                    <CheckIcon className="size-3.5 text-status-success" />
                                    Up to date
                                  </span>
                                ) : (
                                  <Badge variant="outline">
                                    Update available
                                  </Badge>
                                )}
                              </TableCell>
                              <TableCell>
                                <StatusIndicator status={a.status} />
                              </TableCell>
                              <TableCell className="text-right">
                                <Button
                                  size="xs"
                                  variant="outline"
                                  disabled={a.status !== "online"}
                                  onClick={async () => {
                                    const res = await fetch(
                                      `/api/upberth/nodes/${a.node_id}/update-agent`,
                                      {
                                        method: "POST",
                                        headers: { "Content-Type": "application/json" },
                                        body: JSON.stringify({
                                          target_version: versionInfo.server_version,
                                        }),
                                      }
                                    )
                                    const data = (await res.json().catch(() => ({}))) as {
                                      error?: string
                                    }
                                    if (res.ok) {
                                      toast.add({
                                        type: "success",
                                        title: "Agent update dispatched",
                                        description: `${a.node_name} -> v${versionInfo.server_version}`,
                                      })
                                    } else {
                                      toast.add({
                                        type: "error",
                                        title: "Agent update failed",
                                        description: data.error,
                                      })
                                    }
                                  }}
                                >
                                  <DownloadIcon data-icon="inline-start" />
                                  Update
                                </Button>
                              </TableCell>
                            </TableRow>
                          )
                        })}
                      </TableBody>
                    </Table>
                  </div>
                )}
              </section>
            </>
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
                size="sm"
                variant="outline"
                onClick={() => setInviteOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" size="sm" disabled={inviting}>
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
                size="sm"
                variant="outline"
                onClick={() => setKeyOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" size="sm" disabled={creatingKey}>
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
            <pre className="overflow-x-auto bg-muted p-3 font-mono text-xs break-all whitespace-pre-wrap">
              {createdInviteToken}
            </pre>
          )}
          <DialogFooter>
            {createdInviteToken && (
              <Button
                size="sm"
                variant="outline"
                onClick={() => copyText(createdInviteToken, "Invitation token")}
              >
                <CopyIcon data-icon="inline-start" />
                Copy Token
              </Button>
            )}
            <Button size="sm" onClick={() => setCreatedInviteToken(null)}>
              Done
            </Button>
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
              Store this secret securely now — you will not be able to view it
              again after closing this dialog.
            </DialogDescription>
          </DialogHeader>
          {createdKeySecret && (
            <div className="flex flex-col gap-2">
              <pre className="overflow-x-auto bg-muted p-3 font-mono text-xs break-all whitespace-pre-wrap">
                {createdKeySecret}
              </pre>
              <pre className="overflow-x-auto border p-2.5 font-mono text-xs break-all whitespace-pre-wrap text-muted-foreground">
                UPBERTH_API_KEY={createdKeySecret} upberth apps
              </pre>
            </div>
          )}
          <DialogFooter>
            {createdKeySecret && (
              <Button
                size="sm"
                variant="outline"
                onClick={() => copyText(createdKeySecret, "API key")}
              >
                <CopyIcon data-icon="inline-start" />
                Copy Key
              </Button>
            )}
            <Button size="sm" onClick={() => setCreatedKeySecret(null)}>
              Done
            </Button>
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
            <AlertDialogCancel size="sm" disabled={removingMember}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              size="sm"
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
            <AlertDialogCancel size="sm" disabled={revokingKey}>
              Cancel
            </AlertDialogCancel>
            <AlertDialogAction
              size="sm"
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
