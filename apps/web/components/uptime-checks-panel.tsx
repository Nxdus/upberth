"use client"

import * as React from "react"
import { ActivityIcon, PlusIcon, Trash2Icon } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"
import type { UptimeCheckRecord } from "@/lib/api-types"

export function UptimeChecksPanel() {
  const [checks, setChecks] = React.useState<UptimeCheckRecord[]>([])
  const [name, setName] = React.useState("")
  const [url, setUrl] = React.useState("")
  const [saving, setSaving] = React.useState(false)

  const refresh = React.useCallback(async () => {
    const res = await fetch("/api/upberth/uptime/checks", { cache: "no-store" })
    if (!res.ok) return
    const data = (await res.json()) as { checks: UptimeCheckRecord[] }
    setChecks(data.checks ?? [])
  }, [])

  React.useEffect(() => {
    let active = true
    fetch("/api/upberth/uptime/checks", { cache: "no-store" })
      .then((r) => (r.ok ? (r.json() as Promise<{ checks: UptimeCheckRecord[] }>) : null))
      .then((data) => {
        if (active && data) setChecks(data.checks ?? [])
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [])

  async function handleAdd(e: React.FormEvent) {
    e.preventDefault()
    if (!name.trim() || !url.trim()) return
    setSaving(true)
    try {
      const res = await fetch("/api/upberth/uptime/checks", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name: name.trim(), url: url.trim() }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({ type: "error", title: data.error ?? "Failed to add uptime check" })
        return
      }
      toast.add({ type: "success", title: `Monitoring ${data.name}` })
      setName("")
      setUrl("")
      void refresh()
    } finally {
      setSaving(false)
    }
  }

  async function handleDelete(id: string) {
    const res = await fetch(`/api/upberth/uptime/checks/${id}`, { method: "DELETE" })
    if (res.ok) void refresh()
  }

  return (
    <Card className="p-4">
      <div className="mb-3 flex items-center gap-2">
        <ActivityIcon className="size-4 text-muted-foreground" />
        <div>
          <h3 className="text-sm font-medium">HTTP Uptime Monitoring</h3>
          <p className="text-xs text-muted-foreground">
            Periodically probe application URLs and track status codes and latency.
          </p>
        </div>
      </div>
      <form onSubmit={handleAdd} className="mb-3 flex flex-wrap gap-2">
        <Input
          className="min-w-40 flex-1"
          placeholder="Check name (e.g. API Health)"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <Input
          className="min-w-56 flex-[2] font-mono"
          placeholder="https://api.example.com/health"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
        />
        <Button type="submit" size="sm" disabled={saving}>
          {saving ? <Spinner data-icon="inline-start" /> : <PlusIcon data-icon="inline-start" />}
          Add Check
        </Button>
      </form>
      {checks.length === 0 ? (
        <p className="text-xs text-muted-foreground">No HTTP uptime checks configured yet.</p>
      ) : (
        <div className="divide-y border">
          {checks.map((c) => (
            <div key={c.id} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs">
              <div className="min-w-0">
                <div className="flex items-center gap-2 font-medium">
                  <span>{c.name}</span>
                  <Badge
                    variant={
                      c.last_status === "up"
                        ? "secondary"
                        : c.last_status === "down"
                          ? "destructive"
                          : "outline"
                    }
                    className="text-[10px]"
                  >
                    {c.last_status}
                  </Badge>
                  {c.last_latency_ms !== null && (
                    <span className="font-mono text-muted-foreground tabular-nums">
                      {c.last_latency_ms} ms
                    </span>
                  )}
                </div>
                <div className="truncate font-mono text-[11px] text-muted-foreground">{c.url}</div>
              </div>
              <Button size="icon-sm" variant="ghost" onClick={() => void handleDelete(c.id)}>
                <Trash2Icon className="size-3.5 text-destructive" />
              </Button>
            </div>
          ))}
        </div>
      )}
    </Card>
  )
}
