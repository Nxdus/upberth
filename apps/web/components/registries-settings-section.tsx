"use client"

import * as React from "react"
import { PackageIcon, PlusIcon, Trash2Icon } from "lucide-react"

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
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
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
import { toast } from "@/components/ui/toast"
import type { ContainerRegistryPublic } from "@/lib/api-types"

export function RegistriesSettingsSection() {
  const [registries, setRegistries] = React.useState<ContainerRegistryPublic[]>(
    []
  )
  const [loading, setLoading] = React.useState(true)
  const [dialogOpen, setDialogOpen] = React.useState(false)
  const [name, setName] = React.useState("")
  const [server, setServer] = React.useState("ghcr.io")
  const [username, setUsername] = React.useState("")
  const [password, setPassword] = React.useState("")
  const [saving, setSaving] = React.useState(false)

  const refresh = React.useCallback(async () => {
    try {
      const res = await fetch("/api/upberth/registries", { cache: "no-store" })
      if (!res.ok) return
      const data = (await res.json()) as {
        registries: ContainerRegistryPublic[]
      }
      setRegistries(data.registries ?? [])
    } finally {
      setLoading(false)
    }
  }, [])

  React.useEffect(() => {
    void refresh()
  }, [refresh])

  async function handleAdd(e: React.FormEvent) {
    e.preventDefault()
    if (!name.trim() || !server.trim() || !username.trim() || !password) {
      toast.add({
        type: "error",
        title: "Name, server, username, and password/token are required",
      })
      return
    }
    setSaving(true)
    try {
      const res = await fetch("/api/upberth/registries", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({
          name: name.trim(),
          server: server.trim(),
          username: username.trim(),
          password,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: data.error ?? "Failed to save registry credentials",
        })
        return
      }
      toast.add({ type: "success", title: "Registry credentials saved" })
      setDialogOpen(false)
      setName("")
      setUsername("")
      setPassword("")
      void refresh()
    } finally {
      setSaving(false)
    }
  }

  async function handleDelete(id: string) {
    const res = await fetch(`/api/upberth/registries/${id}`, {
      method: "DELETE",
    })
    if (!res.ok) {
      toast.add({ type: "error", title: "Failed to delete registry" })
      return
    }
    toast.add({ type: "success", title: "Registry removed" })
    void refresh()
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Container Registries</CardTitle>
        <CardDescription>
          Store encrypted credentials (AES-256-GCM) for pulling private images
          from GHCR, Docker Hub, AWS ECR, Harbor, or self-hosted registries.
        </CardDescription>
        <CardAction>
          <Button size="sm" onClick={() => setDialogOpen(true)}>
            <PlusIcon data-icon="inline-start" />
            Add Registry
          </Button>
        </CardAction>
      </CardHeader>

      <CardContent>
        {loading ? (
          <div className="flex items-center gap-2 py-6 text-xs text-muted-foreground">
            <Spinner /> Loading registries…
          </div>
        ) : registries.length === 0 ? (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <PackageIcon />
              </EmptyMedia>
              <EmptyTitle>No private registries configured</EmptyTitle>
              <EmptyDescription>
                Add credentials to let prebuilt image apps pull from private
                repositories securely.
              </EmptyDescription>
            </EmptyHeader>
            <EmptyContent>
              <Button onClick={() => setDialogOpen(true)}>
                <PlusIcon data-icon="inline-start" />
                Add Registry
              </Button>
            </EmptyContent>
          </Empty>
        ) : (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Name</TableHead>
                <TableHead>Server</TableHead>
                <TableHead>Username</TableHead>
                <TableHead className="w-16 text-right">Actions</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {registries.map((reg) => (
                <TableRow key={reg.id}>
                  <TableCell className="font-medium">{reg.name}</TableCell>
                  <TableCell className="font-mono text-xs">
                    {reg.server}
                  </TableCell>
                  <TableCell className="font-mono text-xs">
                    {reg.username}
                  </TableCell>
                  <TableCell className="text-right">
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={`Remove ${reg.name}`}
                      onClick={() => void handleDelete(reg.id)}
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

      <Dialog open={dialogOpen} onOpenChange={setDialogOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Add Container Registry</DialogTitle>
            <DialogDescription>
              Credentials are encrypted at rest and only sent ephemerally to the
              target node during image pulls.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={handleAdd} className="flex flex-col gap-4">
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="reg-name">Label</FieldLabel>
                <Input
                  id="reg-name"
                  placeholder="e.g. Company GHCR"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="reg-server">Registry Server</FieldLabel>
                <Input
                  id="reg-server"
                  className="font-mono"
                  placeholder="ghcr.io"
                  value={server}
                  onChange={(e) => setServer(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="reg-user">Username</FieldLabel>
                <Input
                  id="reg-user"
                  className="font-mono"
                  placeholder="my-org-bot"
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="reg-pass">
                  Password / Access Token
                </FieldLabel>
                <Input
                  id="reg-pass"
                  type="password"
                  placeholder="ghp_... or registry password"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => setDialogOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={saving}>
                {saving && <Spinner data-icon="inline-start" />}
                Save Registry
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </Card>
  )
}
