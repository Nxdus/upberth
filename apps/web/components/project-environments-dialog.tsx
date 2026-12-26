"use client"

import * as React from "react"
import { LayersIcon, PlusIcon, Trash2Icon } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { ScrollArea } from "@/components/ui/scroll-area"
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
import { Switch } from "@/components/ui/switch"
import { toast } from "@/components/ui/toast"
import type {
  EnvironmentRecord,
  ProjectRecord,
  SharedEnvVarPublic,
} from "@/lib/api-types"

export function ProjectEnvironmentsDialog({
  open,
  onOpenChange,
  project,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  project: ProjectRecord | null
}) {
  const [environments, setEnvironments] = React.useState<EnvironmentRecord[]>([])
  const [sharedVars, setSharedVars] = React.useState<SharedEnvVarPublic[]>([])
  const [newEnvName, setNewEnvName] = React.useState("")
  const [creatingEnv, setCreatingEnv] = React.useState(false)

  const [envKey, setEnvKey] = React.useState("")
  const [envValue, setEnvValue] = React.useState("")
  const [envScope, setEnvScope] = React.useState("all")
  const [envSecret, setEnvSecret] = React.useState(true)
  const [savingVar, setSavingVar] = React.useState(false)

  const refresh = React.useCallback(async () => {
    if (!project) return
    const [envRes, varRes] = await Promise.all([
      fetch(`/api/upberth/projects/${project.id}/environments`, {
        cache: "no-store",
      }),
      fetch(`/api/upberth/projects/${project.id}/env`, { cache: "no-store" }),
    ])
    if (envRes.ok) {
      const data = (await envRes.json()) as {
        environments: EnvironmentRecord[]
      }
      setEnvironments(data.environments ?? [])
    }
    if (varRes.ok) {
      const data = (await varRes.json()) as { env_vars: SharedEnvVarPublic[] }
      setSharedVars(data.env_vars ?? [])
    }
  }, [project])

  React.useEffect(() => {
    if (!open || !project) return
    let active = true
    Promise.all([
      fetch(`/api/upberth/projects/${project.id}/environments`, {
        cache: "no-store",
      }).then((r) =>
        r.ok ? (r.json() as Promise<{ environments: EnvironmentRecord[] }>) : null
      ),
      fetch(`/api/upberth/projects/${project.id}/env`, {
        cache: "no-store",
      }).then((r) =>
        r.ok ? (r.json() as Promise<{ env_vars: SharedEnvVarPublic[] }>) : null
      ),
    ])
      .then(([envData, varData]) => {
        if (!active) return
        if (envData) setEnvironments(envData.environments ?? [])
        if (varData) setSharedVars(varData.env_vars ?? [])
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [open, project])

  async function handleCreateEnv(e: React.FormEvent) {
    e.preventDefault()
    if (!project || !newEnvName.trim()) return
    setCreatingEnv(true)
    try {
      const res = await fetch(
        `/api/upberth/projects/${project.id}/environments`,
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ name: newEnvName.trim() }),
        }
      )
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: data.error ?? "Failed to create environment",
        })
        return
      }
      toast.add({ type: "success", title: `Created ${data.name}` })
      setNewEnvName("")
      void refresh()
    } finally {
      setCreatingEnv(false)
    }
  }

  async function handleDeleteEnv(envId: string) {
    if (!project) return
    const res = await fetch(
      `/api/upberth/projects/${project.id}/environments/${envId}`,
      { method: "DELETE" }
    )
    if (!res.ok) {
      const data = await res.json().catch(() => ({}))
      toast.add({
        type: "error",
        title: data.error ?? "Failed to delete environment",
      })
      return
    }
    toast.add({ type: "success", title: "Environment deleted" })
    void refresh()
  }

  async function handleSaveVar(e: React.FormEvent) {
    e.preventDefault()
    if (!project || !envKey.trim()) return
    setSavingVar(true)
    try {
      const res = await fetch(`/api/upberth/projects/${project.id}/env`, {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          environment_id: envScope === "all" ? null : envScope,
          key: envKey.trim(),
          value: envValue,
          is_secret: envSecret,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: data.error ?? "Failed to save shared variable",
        })
        return
      }
      toast.add({ type: "success", title: `Saved ${data.key}` })
      setEnvKey("")
      setEnvValue("")
      void refresh()
    } finally {
      setSavingVar(false)
    }
  }

  async function handleDeleteVar(id: string) {
    if (!project) return
    const res = await fetch(`/api/upberth/projects/${project.id}/env/${id}`, {
      method: "DELETE",
    })
    if (!res.ok) {
      toast.add({ type: "error", title: "Failed to delete variable" })
      return
    }
    toast.add({ type: "success", title: "Shared variable deleted" })
    void refresh()
  }

  const envNameById = React.useMemo(() => {
    const map = new Map<string, string>()
    for (const env of environments) map.set(env.id, env.name)
    return map
  }, [environments])

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <LayersIcon className="size-4 text-muted-foreground" />
            Environments &amp; Shared Env — {project?.name ?? "Project"}
          </DialogTitle>
          <DialogDescription>
            Precedence: project-wide &lt; environment-scoped &lt; app-level env.
          </DialogDescription>
        </DialogHeader>

        <div className="flex flex-col gap-5">
          <div className="flex flex-col gap-3">
            <h3 className="text-sm font-medium">Environments</h3>
            <div className="flex flex-wrap gap-2">
              {environments.map((env) => (
                <div key={env.id} className="inline-flex items-center gap-1">
                  <Badge variant="secondary" className="font-mono">
                    {env.name}
                  </Badge>
                  {environments.length > 1 && (
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      onClick={() => void handleDeleteEnv(env.id)}
                      aria-label={`Delete ${env.name}`}
                    >
                      <Trash2Icon className="text-destructive" />
                    </Button>
                  )}
                </div>
              ))}
            </div>
            <form onSubmit={handleCreateEnv} className="flex items-center gap-2">
              <Input
                className="max-w-xs font-mono"
                placeholder="e.g. staging, dev, qa"
                value={newEnvName}
                onChange={(e) => setNewEnvName(e.target.value)}
              />
              <Button
                type="submit"
                size="sm"
                variant="outline"
                disabled={creatingEnv}
              >
                {creatingEnv ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <PlusIcon data-icon="inline-start" />
                )}
                Add Environment
              </Button>
            </form>
          </div>

          <Separator />

          <div className="flex flex-col gap-3">
            <h3 className="text-sm font-medium">
              Shared Environment Variables
            </h3>
            <form
              onSubmit={handleSaveVar}
              className="grid gap-2 sm:grid-cols-12"
            >
              <div className="sm:col-span-3">
                <Field>
                  <FieldLabel htmlFor="shared-key" className="sr-only">
                    Key
                  </FieldLabel>
                  <Input
                    id="shared-key"
                    className="font-mono"
                    placeholder="API_BASE_URL"
                    value={envKey}
                    onChange={(e) => setEnvKey(e.target.value)}
                  />
                </Field>
              </div>
              <div className="sm:col-span-4">
                <Input
                  type={envSecret ? "password" : "text"}
                  placeholder="Value"
                  value={envValue}
                  onChange={(e) => setEnvValue(e.target.value)}
                />
              </div>
              <div className="sm:col-span-3">
                <Select
                  value={envScope}
                  onValueChange={(v) => {
                    if (typeof v === "string") setEnvScope(v)
                  }}
                >
                  <SelectTrigger>
                    <SelectValue>
                      {envScope === "all"
                        ? "All environments"
                        : (envNameById.get(envScope) ?? "Environment")}
                    </SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="all">All environments</SelectItem>
                      {environments.map((env) => (
                        <SelectItem key={env.id} value={env.id}>
                          {env.name}
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </div>
              <div className="sm:col-span-2">
                <Button type="submit" className="w-full" disabled={savingVar}>
                  {savingVar && <Spinner data-icon="inline-start" />}
                  Save
                </Button>
              </div>
              <div className="sm:col-span-12">
                <Field orientation="horizontal">
                  <Switch
                    id="shared-secret"
                    checked={envSecret}
                    onCheckedChange={setEnvSecret}
                  />
                  <FieldLabel
                    htmlFor="shared-secret"
                    className="text-xs font-normal text-muted-foreground"
                  >
                    Encrypt as secret (hide value in API responses)
                  </FieldLabel>
                </Field>
              </div>
            </form>

            {sharedVars.length === 0 ? (
              <p className="py-2 text-xs text-muted-foreground">
                No shared variables yet.
              </p>
            ) : (
              <ScrollArea className="max-h-56 rounded-lg border">
                <div className="divide-y">
                  {sharedVars.map((v) => (
                    <div
                      key={v.id}
                      className="flex items-center justify-between gap-2 px-3 py-2 text-xs"
                    >
                      <div className="flex min-w-0 items-center gap-2">
                        <span className="truncate font-mono font-medium">
                          {v.key}
                        </span>
                        <Badge variant="outline">
                          {v.environment_id
                            ? (envNameById.get(v.environment_id) ?? "env")
                            : "all"}
                        </Badge>
                        <span className="truncate font-mono text-muted-foreground">
                          {v.is_secret ? "••••••••" : (v.value ?? "")}
                        </span>
                      </div>
                      <Button
                        size="icon-sm"
                        variant="ghost"
                        aria-label={`Delete ${v.key}`}
                        onClick={() => void handleDeleteVar(v.id)}
                      >
                        <Trash2Icon className="text-destructive" />
                      </Button>
                    </div>
                  ))}
                </div>
              </ScrollArea>
            )}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  )
}
