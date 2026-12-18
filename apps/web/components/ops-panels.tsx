"use client"

import * as React from "react"
import {
  ActivityIcon,
  BellIcon,
  CopyIcon,
  DatabaseIcon,
  HardDriveIcon,
  KeyRoundIcon,
  PlayIcon,
  PlusIcon,
  RotateCcwIcon,
  SendIcon,
  Trash2Icon,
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
import {
  Empty,
  EmptyDescription,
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
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type {
  AlertEventRecord,
  AlertRuleRecord,
  BackupPolicyRecord,
  BackupRunRecord,
  ManagedServiceKind,
  ManagedServiceRecord,
  MetricSampleRecord,
  NotificationChannelPublic,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"

export function ServicesPanel({ nodes }: { nodes: NodeSnapshot[] }) {
  const [services, setServices] = React.useState<ManagedServiceRecord[]>([])
  const [name, setName] = React.useState("")
  const [kind, setKind] = React.useState<ManagedServiceKind>("postgres")
  const [nodeId, setNodeId] = React.useState("none")
  const [port, setPort] = React.useState("15432")
  const [revealedUri, setRevealedUri] = React.useState<string | null>(null)
  const [error, setError] = React.useState<string | null>(null)

  const loadServices = React.useCallback(async () => {
    const res = await fetch("/api/upberth/services", { cache: "no-store" })
    if (res.ok) {
      const data = (await res.json()) as { services: ManagedServiceRecord[] }
      setServices(data.services)
    }
  }, [])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      if (active) await loadServices()
    })()
    return () => {
      active = false
    }
  }, [loadServices])

  async function createService(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
    const res = await fetch("/api/upberth/services", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        name: name.trim(),
        kind,
        node_id: nodeId === "none" ? null : nodeId,
        host_port: Number(port) || undefined,
      }),
    })
    const data = await res.json()
    if (!res.ok) {
      setError(data.error ?? "Failed to provision managed service")
      return
    }
    setName("")
    await loadServices()
  }

  async function revealConnection(id: string) {
    const res = await fetch(`/api/upberth/services/${id}/connection`, {
      cache: "no-store",
    })
    if (res.ok) {
      const data = (await res.json()) as { connection_uri: string }
      setRevealedUri(data.connection_uri)
    }
  }

  async function deleteService(id: string) {
    await fetch(`/api/upberth/services/${id}`, { method: "DELETE" })
    await loadServices()
  }

  return (
    <div className="flex flex-col gap-4">
      {error && (
        <Alert variant="destructive">
          <AlertTitle>Error</AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}

      {revealedUri && (
        <Alert>
          <KeyRoundIcon />
          <AlertTitle>Decrypted Connection URI</AlertTitle>
          <AlertDescription className="flex items-center justify-between gap-2 pt-1 font-mono text-xs">
            <span className="truncate">{revealedUri}</span>
            <Button
              size="xs"
              variant="outline"
              onClick={() => navigator.clipboard.writeText(revealedUri)}
            >
              <CopyIcon data-icon="inline-start" />
              Copy
            </Button>
          </AlertDescription>
        </Alert>
      )}

      <Card>
        <CardHeader>
          <CardTitle>Provision Managed Service</CardTitle>
          <CardDescription>
            One-click PostgreSQL 17, Redis 7, or SeaweedFS S3 with encrypted
            credentials and persistent Docker volumes.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form onSubmit={createService} className="flex flex-col gap-3">
            <FieldGroup className="grid gap-3 sm:grid-cols-4">
              <Field>
                <FieldLabel htmlFor="svc-name">Service Name</FieldLabel>
                <Input
                  id="svc-name"
                  required
                  placeholder="primary-db"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel>Engine</FieldLabel>
                <Select
                  value={kind}
                  onValueChange={(v) => {
                    const next = (v as ManagedServiceKind) ?? "postgres"
                    setKind(next)
                    setPort(
                      next === "postgres"
                        ? "15432"
                        : next === "redis"
                          ? "16379"
                          : "18333"
                    )
                  }}
                >
                  <SelectTrigger className="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="postgres">PostgreSQL 17</SelectItem>
                      <SelectItem value="redis">Redis 7</SelectItem>
                      <SelectItem value="seaweedfs">SeaweedFS S3</SelectItem>
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel>Target Node</FieldLabel>
                <Select
                  value={nodeId}
                  onValueChange={(v) => setNodeId(v ?? "none")}
                >
                  <SelectTrigger className="w-full">
                    <SelectValue placeholder="Unassigned" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="none">Unassigned</SelectItem>
                      {nodes.map((n) => (
                        <SelectItem key={n.node_id} value={n.node_id}>
                          {n.node_name}
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel htmlFor="svc-port">Host Port</FieldLabel>
                <Input
                  id="svc-port"
                  type="number"
                  value={port}
                  onChange={(e) => setPort(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <div className="flex justify-end">
              <Button type="submit" size="sm">
                <PlusIcon data-icon="inline-start" />
                Provision Service
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle>Managed Services ({services.length})</CardTitle>
        </CardHeader>
        <CardContent>
          {services.length === 0 ? (
            <Empty className="border">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <DatabaseIcon />
                </EmptyMedia>
                <EmptyTitle>No managed services yet</EmptyTitle>
                <EmptyDescription>
                  Provision PostgreSQL, Redis, or SeaweedFS above.
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Service</TableHead>
                  <TableHead>Engine</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead>Port</TableHead>
                  <TableHead className="w-36" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {services.map((svc) => (
                  <TableRow key={svc.id}>
                    <TableCell>
                      <div className="flex flex-col">
                        <span className="font-medium">{svc.name}</span>
                        <span className="font-mono text-xs text-muted-foreground">
                          {svc.container_name}
                        </span>
                      </div>
                    </TableCell>
                    <TableCell>
                      <Badge variant="outline">{svc.kind}</Badge>
                    </TableCell>
                    <TableCell>
                      <Badge
                        variant={
                          svc.status === "running"
                            ? "default"
                            : svc.status === "failed"
                              ? "destructive"
                              : "secondary"
                        }
                      >
                        {svc.status}
                      </Badge>
                    </TableCell>
                    <TableCell className="font-mono text-xs">
                      :{svc.host_port}
                    </TableCell>
                    <TableCell>
                      <div className="flex items-center gap-1">
                        <Button
                          size="xs"
                          variant="outline"
                          onClick={() => revealConnection(svc.id)}
                        >
                          URI
                        </Button>
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          onClick={() => deleteService(svc.id)}
                        >
                          <Trash2Icon />
                        </Button>
                      </div>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          )}
        </CardContent>
      </Card>
    </div>
  )
}

export function BackupsPanel() {
  const [services, setServices] = React.useState<ManagedServiceRecord[]>([])
  const [policies, setPolicies] = React.useState<BackupPolicyRecord[]>([])
  const [runs, setRuns] = React.useState<BackupRunRecord[]>([])
  const [serviceId, setServiceId] = React.useState("")
  const [name, setName] = React.useState("")
  const [bucket, setBucket] = React.useState("")
  const [cron, setCron] = React.useState("0 2 * * *")
  const [notice, setNotice] = React.useState<string | null>(null)

  const loadData = React.useCallback(async () => {
    const [svcRes, polRes, runRes] = await Promise.all([
      fetch("/api/upberth/services", { cache: "no-store" }),
      fetch("/api/upberth/backups/policies", { cache: "no-store" }),
      fetch("/api/upberth/backups/runs", { cache: "no-store" }),
    ])
    if (svcRes.ok) {
      const s = (await svcRes.json()) as { services: ManagedServiceRecord[] }
      setServices(s.services)
      setServiceId((prev) => prev || s.services[0]?.id || "")
    }
    if (polRes.ok) {
      const p = (await polRes.json()) as { policies: BackupPolicyRecord[] }
      setPolicies(p.policies)
    }
    if (runRes.ok) {
      const r = (await runRes.json()) as { runs: BackupRunRecord[] }
      setRuns(r.runs)
    }
  }, [])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      if (active) await loadData()
    })()
    return () => {
      active = false
    }
  }, [loadData])

  async function createPolicy(e: React.FormEvent) {
    e.preventDefault()
    const res = await fetch("/api/upberth/backups/policies", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        service_id: serviceId,
        name: name.trim(),
        s3_bucket: bucket.trim(),
        schedule_cron: cron.trim(),
      }),
    })
    if (res.ok) {
      setName("")
      setBucket("")
      await loadData()
    }
  }

  async function runNow(policyId: string) {
    const res = await fetch(`/api/upberth/backups/policies/${policyId}/run`, {
      method: "POST",
    })
    if (res.ok) {
      setNotice("Backup run dispatched to target node.")
      await loadData()
    }
  }

  async function restoreRun(runId: string) {
    const res = await fetch(`/api/upberth/backups/runs/${runId}/restore`, {
      method: "POST",
    })
    const data = await res.json()
    setNotice(
      res.ok
        ? `Restore dispatched (run ${runId.slice(0, 8)}).`
        : (data.error ?? "Restore failed")
    )
  }

  return (
    <div className="flex flex-col gap-4">
      {notice && (
        <Alert>
          <HardDriveIcon />
          <AlertTitle>Backup status</AlertTitle>
          <AlertDescription>{notice}</AlertDescription>
        </Alert>
      )}

      <Card>
        <CardHeader>
          <CardTitle>Create S3 Backup Policy</CardTitle>
          <CardDescription>
            Schedule automated database &amp; volume dumps with retention and
            one-click restore.
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form onSubmit={createPolicy} className="flex flex-col gap-3">
            <FieldGroup className="grid gap-3 sm:grid-cols-4">
              <Field>
                <FieldLabel>Managed Service</FieldLabel>
                <Select
                  value={serviceId}
                  onValueChange={(v) => setServiceId(v ?? "")}
                >
                  <SelectTrigger className="w-full">
                    <SelectValue placeholder="Select service" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      {services.map((s) => (
                        <SelectItem key={s.id} value={s.id}>
                          {s.name} ({s.kind})
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel htmlFor="bp-name">Policy Name</FieldLabel>
                <Input
                  id="bp-name"
                  required
                  placeholder="Nightly Postgres"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="bp-bucket">S3 Bucket</FieldLabel>
                <Input
                  id="bp-bucket"
                  required
                  placeholder="upberth-backups"
                  className="font-mono"
                  value={bucket}
                  onChange={(e) => setBucket(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="bp-cron">Cron Schedule</FieldLabel>
                <Input
                  id="bp-cron"
                  value={cron}
                  className="font-mono"
                  onChange={(e) => setCron(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <div className="flex justify-end">
              <Button
                type="submit"
                size="sm"
                disabled={services.length === 0 || !serviceId}
              >
                <PlusIcon data-icon="inline-start" />
                Save Policy
              </Button>
            </div>
          </form>
        </CardContent>
      </Card>

      <div className="grid gap-4 lg:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle>Backup Policies ({policies.length})</CardTitle>
          </CardHeader>
          <CardContent>
            {policies.length === 0 ? (
              <Empty className="border">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <HardDriveIcon />
                  </EmptyMedia>
                  <EmptyTitle>No backup policies</EmptyTitle>
                  <EmptyDescription>
                    Create a managed service first, then attach an S3 policy.
                  </EmptyDescription>
                </EmptyHeader>
              </Empty>
            ) : (
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Policy</TableHead>
                    <TableHead>Schedule</TableHead>
                    <TableHead className="w-24" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {policies.map((p) => (
                    <TableRow key={p.id}>
                      <TableCell>
                        <div className="flex flex-col">
                          <span className="font-medium">{p.name}</span>
                          <span className="font-mono text-xs text-muted-foreground">
                            s3://{p.s3_bucket}/{p.s3_prefix}
                          </span>
                        </div>
                      </TableCell>
                      <TableCell className="font-mono text-xs">
                        {p.schedule_cron}
                      </TableCell>
                      <TableCell>
                        <Button
                          size="xs"
                          variant="outline"
                          onClick={() => runNow(p.id)}
                        >
                          <PlayIcon data-icon="inline-start" />
                          Run
                        </Button>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )}
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>Backup History ({runs.length})</CardTitle>
          </CardHeader>
          <CardContent>
            {runs.length === 0 ? (
              <Empty className="border">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <HardDriveIcon />
                  </EmptyMedia>
                  <EmptyTitle>No backup runs yet</EmptyTitle>
                  <EmptyDescription>
                    Click Run on a policy to execute a backup immediately.
                  </EmptyDescription>
                </EmptyHeader>
              </Empty>
            ) : (
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Object</TableHead>
                    <TableHead>Status</TableHead>
                    <TableHead className="w-24" />
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {runs.map((r) => (
                    <TableRow key={r.id}>
                      <TableCell className="font-mono text-xs">
                        <div className="max-w-52 truncate">{r.object_key}</div>
                      </TableCell>
                      <TableCell>
                        <Badge
                          variant={
                            r.status === "succeeded"
                              ? "default"
                              : r.status === "failed"
                                ? "destructive"
                                : "secondary"
                          }
                        >
                          {r.status}
                        </Badge>
                      </TableCell>
                      <TableCell>
                        <Button
                          size="xs"
                          variant="outline"
                          disabled={r.status !== "succeeded"}
                          onClick={() => restoreRun(r.id)}
                        >
                          <RotateCcwIcon data-icon="inline-start" />
                          Restore
                        </Button>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            )}
          </CardContent>
        </Card>
      </div>
    </div>
  )
}

export function ObservabilityPanel({ nodes }: { nodes: NodeSnapshot[] }) {
  const [selectedNodeId, setSelectedNodeId] = React.useState(
    nodes[0]?.node_id ?? ""
  )
  const [samples, setSamples] = React.useState<MetricSampleRecord[]>([])
  const [rules, setRules] = React.useState<AlertRuleRecord[]>([])
  const [events, setEvents] = React.useState<AlertEventRecord[]>([])
  const [channels, setChannels] = React.useState<NotificationChannelPublic[]>(
    []
  )

  const [ruleName, setRuleName] = React.useState("")
  const [ruleMetric, setRuleMetric] = React.useState("cpu_percent")
  const [ruleThreshold, setRuleThreshold] = React.useState("85")

  const [chName, setChName] = React.useState("")
  const [chKind, setChKind] = React.useState("discord")
  const [chUrl, setChUrl] = React.useState("")
  const [chSecret, setChSecret] = React.useState("")
  const [notice, setNotice] = React.useState<string | null>(null)

  const loadData = React.useCallback(async () => {
    const reqs: Promise<Response>[] = [
      fetch("/api/upberth/alerts/rules", { cache: "no-store" }),
      fetch("/api/upberth/alerts/events", { cache: "no-store" }),
      fetch("/api/upberth/notifications/channels", { cache: "no-store" }),
    ]
    if (selectedNodeId) {
      reqs.push(
        fetch(`/api/upberth/nodes/${selectedNodeId}/metrics?limit=24`, {
          cache: "no-store",
        })
      )
    }
    const [ruleRes, evRes, chRes, metRes] = await Promise.all(reqs)
    if (ruleRes.ok) {
      setRules(((await ruleRes.json()) as { rules: AlertRuleRecord[] }).rules)
    }
    if (evRes.ok) {
      setEvents(
        ((await evRes.json()) as { events: AlertEventRecord[] }).events
      )
    }
    if (chRes.ok) {
      setChannels(
        (
          (await chRes.json()) as {
            channels: NotificationChannelPublic[]
          }
        ).channels
      )
    }
    if (metRes?.ok) {
      setSamples(
        ((await metRes.json()) as { samples: MetricSampleRecord[] }).samples
      )
    }
  }, [selectedNodeId])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      if (active) await loadData()
    })()
    return () => {
      active = false
    }
  }, [loadData])

  async function addRule(e: React.FormEvent) {
    e.preventDefault()
    const res = await fetch("/api/upberth/alerts/rules", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        name: ruleName.trim(),
        metric: ruleMetric,
        threshold: Number(ruleThreshold) || 85,
      }),
    })
    if (res.ok) {
      setRuleName("")
      await loadData()
    }
  }

  async function addChannel(e: React.FormEvent) {
    e.preventDefault()
    const res = await fetch("/api/upberth/notifications/channels", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        name: chName.trim(),
        kind: chKind,
        target_url: chUrl.trim(),
        signing_secret: chSecret.trim() || null,
      }),
    })
    if (res.ok) {
      setChName("")
      setChUrl("")
      setChSecret("")
      await loadData()
    }
  }

  async function sendTest(channelId: string) {
    const res = await fetch(
      `/api/upberth/notifications/channels/${channelId}/test`,
      { method: "POST" }
    )
    const data = await res.json()
    setNotice(
      res.ok ? "Test notification sent." : (data.error ?? "Test delivery failed")
    )
  }

  return (
    <div className="flex flex-col gap-4">
      {notice && (
        <Alert>
          <BellIcon />
          <AlertTitle>Notification status</AlertTitle>
          <AlertDescription>{notice}</AlertDescription>
        </Alert>
      )}

      <Card>
        <CardHeader>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <CardTitle>Host Metrics History</CardTitle>
              <CardDescription>
                CPU &amp; Memory samples recorded from live agent heartbeats.
              </CardDescription>
            </div>
            {nodes.length > 0 && (
              <Select
                value={selectedNodeId}
                onValueChange={(v) => setSelectedNodeId(v ?? "")}
              >
                <SelectTrigger className="w-48">
                  <SelectValue placeholder="Select node" />
                </SelectTrigger>
                <SelectContent>
                  <SelectGroup>
                    {nodes.map((n) => (
                      <SelectItem key={n.node_id} value={n.node_id}>
                        {n.node_name}
                      </SelectItem>
                    ))}
                  </SelectGroup>
                </SelectContent>
              </Select>
            )}
          </div>
        </CardHeader>
        <CardContent>
          {samples.length === 0 ? (
            <Empty className="border">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <ActivityIcon />
                </EmptyMedia>
                <EmptyTitle>No telemetry samples yet</EmptyTitle>
                <EmptyDescription>
                  Connect a node agent to collect time-series CPU and RAM
                  metrics.
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <div className="flex h-28 items-end gap-1 border bg-muted/30 p-3">
              {samples.map((s) => (
                <div
                  key={s.recorded_at}
                  className="flex flex-1 flex-col items-center gap-1"
                  title={`CPU ${s.cpu_usage_percent.toFixed(1)}%`}
                >
                  <div
                    className="w-full bg-primary"
                    style={{
                      height: `${Math.max(6, Math.min(100, s.cpu_usage_percent))}%`,
                    }}
                  />
                </div>
              ))}
            </div>
          )}
        </CardContent>
      </Card>

      <div className="grid gap-4 lg:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle>Threshold Alert Rules ({rules.length})</CardTitle>
          </CardHeader>
          <CardContent className="flex flex-col gap-3">
            <form onSubmit={addRule} className="grid gap-2 sm:grid-cols-3">
              <Input
                required
                placeholder="High CPU"
                value={ruleName}
                onChange={(e) => setRuleName(e.target.value)}
              />
              <Select
                value={ruleMetric}
                onValueChange={(v) => setRuleMetric(v ?? "cpu_percent")}
              >
                <SelectTrigger className="w-full">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectGroup>
                    <SelectItem value="cpu_percent">CPU %</SelectItem>
                    <SelectItem value="memory_percent">Memory %</SelectItem>
                  </SelectGroup>
                </SelectContent>
              </Select>
              <div className="flex gap-2">
                <Input
                  type="number"
                  min={1}
                  max={100}
                  value={ruleThreshold}
                  onChange={(e) => setRuleThreshold(e.target.value)}
                />
                <Button type="submit" size="sm">
                  Add
                </Button>
              </div>
            </form>

            {rules.map((r) => (
              <div
                key={r.id}
                className="flex items-center justify-between border px-3 py-2 text-xs"
              >
                <div>
                  <span className="font-medium">{r.name}</span>{" "}
                  <span className="font-mono text-muted-foreground">
                    ({r.metric} &ge; {r.threshold}%)
                  </span>
                </div>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  onClick={async () => {
                    await fetch(`/api/upberth/alerts/rules/${r.id}`, {
                      method: "DELETE",
                    })
                    await loadData()
                  }}
                >
                  <Trash2Icon />
                </Button>
              </div>
            ))}

            {events.length > 0 && (
              <div className="flex flex-col gap-1 pt-2">
                <span className="font-heading text-xs font-medium">
                  Recent Alert Events
                </span>
                {events.slice(0, 5).map((ev) => (
                  <div
                    key={ev.id}
                    className="border-l-2 border-destructive bg-muted/40 px-2 py-1 font-mono text-xs"
                  >
                    {ev.message}
                  </div>
                ))}
              </div>
            )}
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>Notification Channels ({channels.length})</CardTitle>
            <CardDescription>
              Discord, Slack, or HMAC-SHA256 signed HTTP webhooks (URLs
              encrypted at rest).
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-3">
            <form onSubmit={addChannel} className="flex flex-col gap-2">
              <div className="grid gap-2 sm:grid-cols-2">
                <Input
                  required
                  placeholder="Ops Channel"
                  value={chName}
                  onChange={(e) => setChName(e.target.value)}
                />
                <Select
                  value={chKind}
                  onValueChange={(v) => setChKind(v ?? "discord")}
                >
                  <SelectTrigger className="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="discord">Discord</SelectItem>
                      <SelectItem value="slack">Slack</SelectItem>
                      <SelectItem value="webhook">Signed Webhook</SelectItem>
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </div>
              <Input
                required
                placeholder="https://discord.com/api/webhooks/..."
                className="font-mono"
                value={chUrl}
                onChange={(e) => setChUrl(e.target.value)}
              />
              <div className="flex gap-2">
                <Input
                  placeholder="Optional HMAC signing secret"
                  className="font-mono"
                  value={chSecret}
                  onChange={(e) => setChSecret(e.target.value)}
                />
                <Button type="submit" size="sm">
                  Add
                </Button>
              </div>
            </form>

            {channels.map((ch) => (
              <div
                key={ch.id}
                className="flex items-center justify-between border px-3 py-2 text-xs"
              >
                <div className="flex items-center gap-2">
                  <span className="font-medium">{ch.name}</span>
                  <Badge variant="outline">{ch.kind}</Badge>
                </div>
                <div className="flex items-center gap-1">
                  <Button
                    size="xs"
                    variant="outline"
                    onClick={() => sendTest(ch.id)}
                  >
                    <SendIcon data-icon="inline-start" />
                    Test
                  </Button>
                  <Button
                    size="icon-xs"
                    variant="ghost"
                    onClick={async () => {
                      await fetch(
                        `/api/upberth/notifications/channels/${ch.id}`,
                        { method: "DELETE" }
                      )
                      await loadData()
                    }}
                  >
                    <Trash2Icon />
                  </Button>
                </div>
              </div>
            ))}
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
