"use client"

import * as React from "react"
import Link from "next/link"
import { ArrowLeftIcon, BellIcon } from "lucide-react"

import { PageHeader } from "@/components/layout/page-header"
import { TableCardSkeleton } from "@/components/loading-states"
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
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
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type { AlertEventRecord } from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"

type Incident = AlertEventRecord & {
  last_seen_at: string | null
  resolved_at: string | null
}

function useAlerts<T>(url: string, poll: boolean) {
  const [state, setState] = React.useState<{ value?: T; error?: boolean }>({})
  const [request, reload] = React.useReducer(
    (previous: number) => previous + 1,
    0
  )
  React.useEffect(() => {
    const controller = new AbortController()
    let loading = false
    async function load() {
      if (controller.signal.aborted || loading || document.hidden) return
      loading = true
      try {
        const response = await fetch(url, {
          signal: controller.signal,
          cache: "no-store",
        })
        if (!response.ok) throw new Error("Alert data unavailable")
        const value = (await response.json()) as T
        if (!controller.signal.aborted) setState({ value })
      } catch {
        if (!controller.signal.aborted)
          setState((previous) => ({ ...previous, error: true }))
      } finally {
        loading = false
      }
    }
    void load()
    const timer = poll
      ? window.setInterval(() => void load(), 15_000)
      : undefined
    return () => {
      controller.abort()
      window.clearInterval(timer)
    }
  }, [poll, request, url])
  return { ...state, reload }
}

function incidentStatus(incident: Incident, nodes: NodeSnapshot[]) {
  if (incident.resolved_at) return "Resolved"
  if (!incident.last_seen_at || !incident.rule_id) return "Historical"
  return nodes.some(
    (node) => node.node_id === incident.node_id && node.status === "online"
  )
    ? "Active"
    : "Telemetry unavailable"
}

function formatTime(value: string) {
  return new Date(value).toLocaleString()
}

export function AlertIncidentsPanel({
  nodes,
  view,
}: {
  nodes: NodeSnapshot[]
  view: "active" | "resolved"
}) {
  const { value, error, reload } = useAlerts<Incident[]>(
    "/api/upberth/alerts/incidents",
    true
  )
  const items = value?.filter((item) =>
    view === "resolved"
      ? Boolean(item.resolved_at)
      : !item.resolved_at && item.rule_id
  )
  return (
    <div className="flex flex-col gap-4">
      {error && (
        <Alert variant="destructive">
          <AlertTitle>Unable to refresh incidents</AlertTitle>
          <AlertDescription>
            Check control plane connectivity and try again.
          </AlertDescription>
          <AlertAction>
            <Button size="sm" variant="outline" onClick={reload}>
              Retry
            </Button>
          </AlertAction>
        </Alert>
      )}
      {!value && !error ? (
        <TableCardSkeleton
          headers={["Node", "State", "Latest reading", "Last observed"]}
          columns={["text", "status", "mono", "mono"]}
        />
      ) : items?.length === 0 ? (
        <Empty className="min-h-80 border md:max-h-[600px]">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <BellIcon />
            </EmptyMedia>
            <EmptyTitle>
              {view === "active"
                ? "No active incidents"
                : "No resolved incidents"}
            </EmptyTitle>
            <EmptyDescription>
              Historical events are available under Events.
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        items && (
          <Card>
            <CardContent>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Node</TableHead>
                    <TableHead>State</TableHead>
                    <TableHead className="hidden sm:table-cell">
                      Latest reading
                    </TableHead>
                    <TableHead className="hidden md:table-cell">
                      Last observed
                    </TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {items.map((item) => (
                    <TableRow key={item.id}>
                      <TableCell>
                        <Link
                          className="font-medium underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-ring"
                          href={`/alerts/${item.id}`}
                        >
                          {item.node_name}
                        </Link>
                        <p className="text-xs text-muted-foreground">
                          {item.metric.replaceAll("_", " ")}
                        </p>
                      </TableCell>
                      <TableCell>
                        <Badge variant="outline">
                          {incidentStatus(item, nodes)}
                        </Badge>
                      </TableCell>
                      <TableCell className="hidden font-mono text-xs tabular-nums sm:table-cell">
                        {item.value.toFixed(1)}
                        {item.metric === "temperature_celsius" ? "°C" : "%"}
                      </TableCell>
                      <TableCell className="hidden font-mono text-xs text-muted-foreground tabular-nums md:table-cell">
                        {formatTime(item.last_seen_at ?? item.created_at)}
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </CardContent>
          </Card>
        )
      )}
    </div>
  )
}

export function AlertDetailPanel({
  id,
  nodes,
}: {
  id: string
  nodes: NodeSnapshot[]
}) {
  const { value, error, reload } = useAlerts<Incident>(
    `/api/upberth/alerts/events/${encodeURIComponent(id)}`,
    false
  )
  return (
    <div className="flex flex-col gap-6">
      <PageHeader
        title={value?.message ?? "Alert details"}
        description={
          value
            ? `${value.node_name} · ${value.metric.replaceAll("_", " ")}`
            : undefined
        }
        status={
          value && (
            <Badge variant="outline">{incidentStatus(value, nodes)}</Badge>
          )
        }
        actions={
          <Button variant="outline" render={<Link href="/alerts" />}>
            <ArrowLeftIcon data-icon="inline-start" />
            Back to Alerts
          </Button>
        }
      />
      {error && (
        <Alert variant="destructive">
          <AlertTitle>Alert could not be loaded</AlertTitle>
          <AlertDescription>
            Could not fetch this incident from the control plane.
          </AlertDescription>
          <AlertAction>
            <Button size="sm" variant="outline" onClick={reload}>
              Retry
            </Button>
          </AlertAction>
        </Alert>
      )}
      {!error && !value && (
        <TableCardSkeleton
          headers={["Node", "Rule", "Reading"]}
          columns={["text", "text", "mono"]}
        />
      )}
      {value && (
        <Card>
          <CardHeader>
            <CardTitle>Incident Details</CardTitle>
          </CardHeader>
          <CardContent>
            <dl className="grid grid-cols-[max-content_1fr] gap-x-6 gap-y-3 text-sm [&_dd]:min-w-0 [&_dd]:break-words [&_dt]:text-muted-foreground">
              <dt>Node</dt>
              <dd>
                <Link
                  className="font-medium underline underline-offset-4 focus-visible:outline-2 focus-visible:outline-ring"
                  href={`/nodes/${value.node_id}/metrics`}
                >
                  {value.node_name}
                </Link>
              </dd>
              <dt>Opened</dt>
              <dd className="font-mono text-xs tabular-nums">
                {formatTime(value.created_at)}
              </dd>
              {value.last_seen_at && (
                <>
                  <dt>Last observed</dt>
                  <dd className="font-mono text-xs tabular-nums">
                    {formatTime(value.last_seen_at)}
                  </dd>
                </>
              )}
              {value.resolved_at && (
                <>
                  <dt>Resolved</dt>
                  <dd className="font-mono text-xs tabular-nums">
                    {formatTime(value.resolved_at)}
                  </dd>
                </>
              )}
              <dt>Reading</dt>
              <dd className="font-mono text-xs tabular-nums">
                {value.value.toFixed(1)} / threshold{" "}
                {value.threshold.toFixed(1)}{" "}
                {value.metric === "temperature_celsius" ? "°C" : "%"}
              </dd>
            </dl>
          </CardContent>
        </Card>
      )}
    </div>
  )
}
