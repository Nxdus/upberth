"use client"

import * as React from "react"
import { ActivityIcon, PlusIcon, Trash2Icon } from "lucide-react"

import { StatusIndicator } from "@/components/status-indicator"
import { useLiveInvalidation } from "@/components/live-events"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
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

  useLiveInvalidation(["uptime"], () => {
    void refresh()
  })

  React.useEffect(() => {
    let active = true
    fetch("/api/upberth/uptime/checks", { cache: "no-store" })
      .then((r) =>
        r.ok ? (r.json() as Promise<{ checks: UptimeCheckRecord[] }>) : null
      )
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
        toast.add({
          type: "error",
          title:
            (data as { error?: string }).error ?? "Failed to add uptime check",
        })
        return
      }
      toast.add({
        type: "success",
        title: `Monitoring ${(data as { name?: string }).name ?? name.trim()}`,
      })
      setName("")
      setUrl("")
      void refresh()
    } finally {
      setSaving(false)
    }
  }

  async function handleDelete(id: string) {
    const res = await fetch(`/api/upberth/uptime/checks/${id}`, {
      method: "DELETE",
    })
    if (res.ok) void refresh()
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <ActivityIcon className="size-4 text-muted-foreground" />
          HTTP Uptime Monitoring
        </CardTitle>
        <CardDescription>
          Periodically probe application URLs and track status codes and
          latency.
        </CardDescription>
      </CardHeader>
      <CardContent className="gap-4">
        <form onSubmit={handleAdd} className="flex flex-wrap gap-2">
          <Input
            aria-label="Check name"
            className="min-w-40 flex-1"
            placeholder="Check name (e.g. API Health)"
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <Input
            aria-label="Endpoint URL"
            className="min-w-56 flex-[2] font-mono"
            placeholder="https://api.example.com/health"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
          />
          <Button type="submit" disabled={saving}>
            {saving ? (
              <Spinner data-icon="inline-start" />
            ) : (
              <PlusIcon data-icon="inline-start" />
            )}
            Add Check
          </Button>
        </form>

        {checks.length === 0 ? (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <ActivityIcon />
              </EmptyMedia>
              <EmptyTitle>No HTTP uptime checks yet</EmptyTitle>
              <EmptyDescription>
                Add an endpoint URL above to start periodic availability checks.
              </EmptyDescription>
            </EmptyHeader>
          </Empty>
        ) : (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Check</TableHead>
                <TableHead>Status</TableHead>
                <TableHead className="hidden sm:table-cell">Latency</TableHead>
                <TableHead className="w-12" />
              </TableRow>
            </TableHeader>
            <TableBody>
              {checks.map((c) => (
                <TableRow key={c.id}>
                  <TableCell>
                    <div className="flex min-w-0 flex-col">
                      <span className="font-medium">{c.name}</span>
                      <span className="max-w-md truncate font-mono text-xs text-muted-foreground">
                        {c.url}
                      </span>
                    </div>
                  </TableCell>
                  <TableCell>
                    <StatusIndicator
                      status={
                        c.last_status === "up"
                          ? "healthy"
                          : c.last_status === "down"
                            ? "unhealthy"
                            : "pending"
                      }
                      label={c.last_status}
                    />
                  </TableCell>
                  <TableCell className="hidden font-mono text-xs text-muted-foreground tabular-nums sm:table-cell">
                    {c.last_latency_ms !== null
                      ? `${c.last_latency_ms} ms`
                      : "—"}
                  </TableCell>
                  <TableCell className="text-right">
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={`Delete ${c.name}`}
                      className="text-destructive hover:text-destructive"
                      onClick={() => void handleDelete(c.id)}
                    >
                      <Trash2Icon />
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
