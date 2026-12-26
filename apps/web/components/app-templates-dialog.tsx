"use client"

import * as React from "react"
import {
  CopyIcon,
  ExternalLinkIcon,
  HardDriveIcon,
  LayoutTemplateIcon,
  RocketIcon,
  SearchIcon,
} from "lucide-react"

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
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"
import type {
  AppTemplate,
  DeployTemplateResponse,
  ProjectRecord,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"

export function AppTemplatesDialog({
  open,
  onOpenChange,
  projects,
  defaultProjectId,
  nodes,
  onDeployed,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  projects: ProjectRecord[]
  defaultProjectId?: string
  nodes: NodeSnapshot[]
  onDeployed: (res: DeployTemplateResponse) => void
}) {
  const [templates, setTemplates] = React.useState<AppTemplate[]>([])
  const [loading, setLoading] = React.useState(false)
  const [search, setSearch] = React.useState("")
  const [selected, setSelected] = React.useState<AppTemplate | null>(null)
  const [projectId, setProjectId] = React.useState(defaultProjectId ?? "")
  const [nodeId, setNodeId] = React.useState("")
  const [appName, setAppName] = React.useState("")
  const [domain, setDomain] = React.useState("")
  const [envOverrides, setEnvOverrides] = React.useState<Record<string, string>>(
    {}
  )
  const [deploying, setDeploying] = React.useState(false)
  const [createdSecrets, setCreatedSecrets] = React.useState<Record<
    string,
    string
  > | null>(null)

  React.useEffect(() => {
    if (!open) return
    let active = true
    fetch("/api/upberth/templates", { cache: "no-store" })
      .then((res) =>
        res.ok ? (res.json() as Promise<{ templates: AppTemplate[] }>) : null
      )
      .then((data) => {
        if (!active) return
        setTemplates(data?.templates ?? [])
        setLoading(false)
      })
      .catch(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [open])

  const filtered = React.useMemo(() => {
    const q = search.trim().toLowerCase()
    if (!q) return templates
    return templates.filter(
      (t) =>
        t.name.toLowerCase().includes(q) ||
        t.category.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q)
    )
  }, [templates, search])

  function selectTemplate(tpl: AppTemplate) {
    setSelected(tpl)
    setAppName(tpl.name)
    setDomain("")
    setProjectId(defaultProjectId || projects[0]?.id || "")
    const onlineNode = nodes.find((n) => n.status === "online") ?? nodes[0]
    setNodeId(onlineNode?.node_id ?? "")
    const defaults: Record<string, string> = {}
    for (const ev of tpl.env_vars) {
      if (ev.default_value) defaults[ev.key] = ev.default_value
    }
    setEnvOverrides(defaults)
    setCreatedSecrets(null)
  }

  async function handleDeploy(e: React.FormEvent) {
    e.preventDefault()
    if (!selected) return
    setDeploying(true)
    try {
      const res = await fetch(`/api/upberth/templates/${selected.id}/deploy`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          project_id: projectId || undefined,
          node_id: nodeId || undefined,
          name: appName.trim() || selected.name,
          domain: domain.trim() || undefined,
          env_overrides: envOverrides,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: data.error ?? "Failed to deploy template",
        })
        return
      }
      const typed = data as DeployTemplateResponse
      toast.add({
        type: "success",
        title: `${typed.application.name} created${typed.deployment ? " and deploying" : ""}`,
      })
      onDeployed(typed)
      if (Object.keys(typed.generated_secrets ?? {}).length > 0) {
        setCreatedSecrets(typed.generated_secrets)
      } else {
        setSelected(null)
        onOpenChange(false)
      }
    } finally {
      setDeploying(false)
    }
  }

  function handleClose(next: boolean) {
    if (!next) {
      setSelected(null)
      setCreatedSecrets(null)
      setSearch("")
    }
    onOpenChange(next)
  }

  return (
    <Dialog open={open} onOpenChange={handleClose}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <LayoutTemplateIcon className="size-4" />
            {createdSecrets
              ? "Generated Template Secrets"
              : selected
                ? `Deploy ${selected.name}`
                : "One-Click App Templates"}
          </DialogTitle>
          <DialogDescription>
            {createdSecrets
              ? "Save these auto-generated secrets now. They are encrypted at rest inside your application environment variables."
              : selected
                ? selected.description
                : "Launch popular self-hosted apps with pre-configured ports, healthchecks, persistent volumes, and generated secrets."}
          </DialogDescription>
        </DialogHeader>

        {createdSecrets ? (
          <div className="flex flex-col gap-3">
            <div className="divide-y border">
              {Object.entries(createdSecrets).map(([k, v]) => (
                <div
                  key={k}
                  className="flex items-center justify-between gap-2 px-3 py-2 text-xs"
                >
                  <div className="min-w-0">
                    <div className="font-mono font-medium">{k}</div>
                    <div className="truncate font-mono text-muted-foreground">
                      {v}
                    </div>
                  </div>
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => {
                      void navigator.clipboard.writeText(v)
                      toast.add({ type: "success", title: `Copied ${k}` })
                    }}
                  >
                    <CopyIcon className="size-3.5" />
                  </Button>
                </div>
              ))}
            </div>
            <DialogFooter>
              <Button size="sm" onClick={() => handleClose(false)}>
                Done
              </Button>
            </DialogFooter>
          </div>
        ) : selected ? (
          <form onSubmit={handleDeploy} className="flex flex-col gap-4">
            <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
              <Badge variant="outline">{selected.category}</Badge>
              <span className="font-mono">{selected.image}</span>
              <span>Port {selected.container_port}</span>
              {selected.volumes.map((v) => (
                <span key={v.mount_path} className="flex items-center gap-1">
                  <HardDriveIcon className="size-3" />
                  {v.mount_path}
                </span>
              ))}
              <a
                href={selected.docs_url}
                target="_blank"
                rel="noreferrer"
                className="ml-auto flex items-center gap-1 underline hover:text-foreground"
              >
                Docs <ExternalLinkIcon className="size-3" />
              </a>
            </div>

            <FieldGroup>
              <div className="grid gap-3 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="tpl-name">Application Name</FieldLabel>
                  <Input
                    id="tpl-name"
                    value={appName}
                    onChange={(e) => setAppName(e.target.value)}
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="tpl-domain">
                    Domain (optional)
                  </FieldLabel>
                  <Input
                    id="tpl-domain"
                    placeholder="e.g. status.example.com"
                    value={domain}
                    onChange={(e) => setDomain(e.target.value)}
                  />
                </Field>
                <Field>
                  <FieldLabel>Project</FieldLabel>
                  <Select
                    value={projectId}
                    onValueChange={(v) => {
                      if (typeof v === "string") setProjectId(v)
                    }}
                  >
                    <SelectTrigger>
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
                  <FieldLabel>Target Node</FieldLabel>
                  <Select
                    value={nodeId}
                    onValueChange={(v) => {
                      if (typeof v === "string") setNodeId(v)
                    }}
                  >
                    <SelectTrigger>
                      <SelectValue placeholder="Deploy later (unassigned)" />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        {nodes.map((n) => (
                          <SelectItem key={n.node_id} value={n.node_id}>
                            {n.node_name} ({n.status})
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </Field>
              </div>

              {selected.env_vars.length > 0 && (
                <div className="flex flex-col gap-2 border-t pt-3">
                  <div className="text-xs font-medium text-muted-foreground">
                    Template Environment Variables
                  </div>
                  {selected.env_vars.map((ev) => (
                    <Field key={ev.key}>
                      <FieldLabel htmlFor={`tpl-env-${ev.key}`}>
                        <span className="font-mono">{ev.key}</span>
                        {ev.auto_generate && (
                          <Badge variant="secondary" className="ml-1.5 text-xs">
                            auto-generated
                          </Badge>
                        )}
                      </FieldLabel>
                      <Input
                        id={`tpl-env-${ev.key}`}
                        type={ev.is_secret ? "password" : "text"}
                        placeholder={
                          ev.auto_generate
                            ? "Leave blank to auto-generate securely"
                            : ev.description
                        }
                        value={envOverrides[ev.key] ?? ""}
                        onChange={(e) =>
                          setEnvOverrides((prev) => ({
                            ...prev,
                            [ev.key]: e.target.value,
                          }))
                        }
                      />
                    </Field>
                  ))}
                </div>
              )}
            </FieldGroup>

            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => setSelected(null)}
              >
                Back
              </Button>
              <Button type="submit" size="sm" disabled={deploying}>
                {deploying ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <RocketIcon data-icon="inline-start" />
                )}
                {deploying ? "Deploying…" : "Deploy Template"}
              </Button>
            </DialogFooter>
          </form>
        ) : (
          <div className="flex flex-col gap-3">
            <div className="relative">
              <SearchIcon className="pointer-events-none absolute top-2 left-2.5 size-4 text-muted-foreground" />
              <Input
                className="pl-8"
                placeholder="Search templates (e.g. Uptime Kuma, n8n, PocketBase)…"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>

            {loading ? (
              <div className="flex items-center gap-2 py-8 text-xs text-muted-foreground">
                <Spinner /> Loading templates…
              </div>
            ) : filtered.length === 0 ? (
              <p className="py-8 text-center text-xs text-muted-foreground">
                No templates match your search.
              </p>
            ) : (
              <div className="grid max-h-[380px] gap-2 overflow-y-auto sm:grid-cols-2">
                {filtered.map((tpl) => (
                  <button
                    type="button"
                    key={tpl.id}
                    className="flex cursor-pointer flex-col justify-between gap-2 border p-3 text-left transition-colors hover:bg-muted/50 focus-visible:border-ring focus-visible:ring-1 focus-visible:ring-ring/50 focus-visible:outline-none"
                    onClick={() => selectTemplate(tpl)}
                  >
                    <div className="flex flex-col gap-1">
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-sm font-medium">{tpl.name}</span>
                        <Badge variant="outline" className="text-xs">
                          {tpl.category}
                        </Badge>
                      </div>
                      <p className="text-xs text-muted-foreground">
                        {tpl.description}
                      </p>
                    </div>
                    <div className="flex w-full items-center justify-between text-xs font-mono text-muted-foreground">
                      <span className="truncate">{tpl.image}</span>
                      <span>:{tpl.container_port}</span>
                    </div>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}
