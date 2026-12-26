"use client"

import * as React from "react"
import { KeyRoundIcon, PlusIcon, Trash2Icon } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card } from "@/components/ui/card"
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
import type { GitDeployKeyPublic } from "@/lib/api-types"

export function GitDeployKeysCard() {
  const [keys, setKeys] = React.useState<GitDeployKeyPublic[]>([])
  const [name, setName] = React.useState("")
  const [provider, setProvider] = React.useState("gitlab")
  const [privateKey, setPrivateKey] = React.useState("")
  const [saving, setSaving] = React.useState(false)

  const refresh = React.useCallback(async () => {
    const res = await fetch("/api/upberth/git/deploy-keys", { cache: "no-store" })
    if (!res.ok) return
    const data = (await res.json()) as { keys: GitDeployKeyPublic[] }
    setKeys(data.keys ?? [])
  }, [])

  React.useEffect(() => {
    let active = true
    fetch("/api/upberth/git/deploy-keys", { cache: "no-store" })
      .then((r) => (r.ok ? (r.json() as Promise<{ keys: GitDeployKeyPublic[] }>) : null))
      .then((data) => {
        if (active && data) setKeys(data.keys ?? [])
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [])

  async function handleSave(e: React.FormEvent) {
    e.preventDefault()
    if (!name.trim() || !privateKey.trim()) return
    setSaving(true)
    try {
      const res = await fetch("/api/upberth/git/deploy-keys", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          name: name.trim(),
          provider,
          private_key: privateKey.trim(),
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({ type: "error", title: data.error ?? "Failed to save deploy key" })
        return
      }
      toast.add({ type: "success", title: "SSH deploy key encrypted and saved" })
      setName("")
      setPrivateKey("")
      void refresh()
    } finally {
      setSaving(false)
    }
  }

  async function handleDelete(id: string) {
    const res = await fetch(`/api/upberth/git/deploy-keys/${id}`, { method: "DELETE" })
    if (res.ok) void refresh()
  }

  return (
    <Card className="p-4">
      <div className="mb-3 flex items-center gap-2">
        <KeyRoundIcon className="size-4 text-muted-foreground" />
        <div>
          <h3 className="text-sm font-medium">SSH Deploy Keys (GitLab / Gitea / Forgejo)</h3>
          <p className="text-xs text-muted-foreground">
            Clone private repositories over SSH using encrypted keys. Webhook endpoint: /api/v1/webhooks/git/&lt;provider&gt;/&lt;app_id&gt;.
          </p>
        </div>
      </div>
      <form onSubmit={handleSave} className="mb-3 flex flex-col gap-2">
        <div className="flex flex-wrap gap-2">
          <Input
            className="min-w-44 flex-1"
            placeholder="Key label (e.g. GitLab Prod)"
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <div className="w-40">
            <Select
              value={provider}
              onValueChange={(v) => {
                if (typeof v === "string") setProvider(v)
              }}
            >
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  <SelectItem value="gitlab">GitLab</SelectItem>
                  <SelectItem value="gitea">Gitea</SelectItem>
                  <SelectItem value="forgejo">Forgejo</SelectItem>
                  <SelectItem value="generic">Generic Git</SelectItem>
                </SelectGroup>
              </SelectContent>
            </Select>
          </div>
        </div>
        <textarea
          rows={4}
          className="w-full min-w-0 rounded-none border border-input bg-transparent px-2.5 py-1.5 font-mono text-xs transition-colors outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-1 focus-visible:ring-ring/50 dark:bg-input/30"
          placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
          value={privateKey}
          onChange={(e) => setPrivateKey(e.target.value)}
        />
        <div className="flex justify-end">
          <Button type="submit" size="sm" disabled={saving}>
            {saving ? <Spinner data-icon="inline-start" /> : <PlusIcon data-icon="inline-start" />}
            Save Deploy Key
          </Button>
        </div>
      </form>
      {keys.length > 0 && (
        <div className="divide-y border">
          {keys.map((k) => (
            <div key={k.id} className="flex items-center justify-between gap-2 px-3 py-2 text-xs">
              <div className="flex items-center gap-2">
                <span className="font-medium">{k.name}</span>
                <Badge variant="outline" className="text-[10px]">
                  {k.provider}
                </Badge>
              </div>
              <Button size="icon-sm" variant="ghost" onClick={() => void handleDelete(k.id)}>
                <Trash2Icon className="size-3.5 text-destructive" />
              </Button>
            </div>
          ))}
        </div>
      )}
    </Card>
  )
}
