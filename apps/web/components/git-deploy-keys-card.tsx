"use client"

import * as React from "react"
import { PlusIcon, Trash2Icon } from "lucide-react"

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
import { Spinner } from "@/components/ui/spinner"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { Textarea } from "@/components/ui/textarea"
import { toast } from "@/components/ui/toast"
import type { GitDeployKeyPublic } from "@/lib/api-types"

export function GitDeployKeysCard() {
  const [keys, setKeys] = React.useState<GitDeployKeyPublic[]>([])
  const [name, setName] = React.useState("")
  const [provider, setProvider] = React.useState("gitlab")
  const [privateKey, setPrivateKey] = React.useState("")
  const [saving, setSaving] = React.useState(false)

  const refresh = React.useCallback(async () => {
    const res = await fetch("/api/upberth/git/deploy-keys", {
      cache: "no-store",
    })
    if (!res.ok) return
    const data = (await res.json()) as { keys: GitDeployKeyPublic[] }
    setKeys(data.keys ?? [])
  }, [])

  React.useEffect(() => {
    let active = true
    fetch("/api/upberth/git/deploy-keys", { cache: "no-store" })
      .then((r) =>
        r.ok ? (r.json() as Promise<{ keys: GitDeployKeyPublic[] }>) : null
      )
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
        toast.add({
          type: "error",
          title: data.error ?? "Failed to save deploy key",
        })
        return
      }
      toast.add({
        type: "success",
        title: "SSH deploy key encrypted and saved",
      })
      setName("")
      setPrivateKey("")
      void refresh()
    } finally {
      setSaving(false)
    }
  }

  async function handleDelete(id: string) {
    const res = await fetch(`/api/upberth/git/deploy-keys/${id}`, {
      method: "DELETE",
    })
    if (res.ok) void refresh()
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>SSH Deploy Keys (GitLab / Gitea / Forgejo)</CardTitle>
        <CardDescription>
          Clone private repositories over SSH using encrypted keys. Webhook
          endpoint: /api/v1/webhooks/git/&lt;provider&gt;/&lt;app_id&gt;.
        </CardDescription>
      </CardHeader>
      <CardContent className="gap-4">
        <form onSubmit={handleSave} className="flex flex-col gap-4">
          <FieldGroup className="gap-4">
            <div className="grid gap-4 sm:grid-cols-[1fr_11rem]">
              <Field>
                <FieldLabel htmlFor="deploy-key-name">Key label</FieldLabel>
                <Input
                  id="deploy-key-name"
                  placeholder="Key label (e.g. GitLab Prod)"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="deploy-key-provider">Provider</FieldLabel>
                <Select
                  value={provider}
                  onValueChange={(v) => {
                    if (typeof v === "string") setProvider(v)
                  }}
                >
                  <SelectTrigger id="deploy-key-provider" className="w-full">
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
              </Field>
            </div>
            <Field>
              <FieldLabel htmlFor="deploy-key-pem">Private key</FieldLabel>
              <Textarea
                id="deploy-key-pem"
                rows={4}
                spellCheck={false}
                className="font-mono text-xs"
                placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                value={privateKey}
                onChange={(e) => setPrivateKey(e.target.value)}
              />
            </Field>
          </FieldGroup>
          <div className="flex justify-end">
            <Button type="submit" disabled={saving}>
              {saving ? (
                <Spinner data-icon="inline-start" />
              ) : (
                <PlusIcon data-icon="inline-start" />
              )}
              Save Deploy Key
            </Button>
          </div>
        </form>

        {keys.length > 0 && (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Name</TableHead>
                <TableHead>Provider</TableHead>
                <TableHead className="w-16 text-right">Actions</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {keys.map((k) => (
                <TableRow key={k.id}>
                  <TableCell className="font-medium">{k.name}</TableCell>
                  <TableCell>
                    <Badge variant="outline">{k.provider}</Badge>
                  </TableCell>
                  <TableCell className="text-right">
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={`Delete ${k.name}`}
                      onClick={() => void handleDelete(k.id)}
                    >
                      <Trash2Icon className="text-destructive" />
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  )
}
