"use client"

import * as React from "react"
import Link from "next/link"

import { PageHeader } from "@/components/layout/page-header"
import { TableCardSkeleton } from "@/components/loading-states"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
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
    <>
      {error && (
        <Alert>
          <AlertTitle>Unable to refresh incidents</AlertTitle>
          <AlertDescription>
            <Button size="sm" variant="outline" onClick={reload}>
              Retry
            </Button>
          </AlertDescription>
        </Alert>
      )}
      {!value && !error ? (
        <TableCardSkeleton
          headers={["Node", "Reading", "State", "Last seen"]}
          columns={["text", "mono", "status", "mono"]}
        />
      ) : items?.length === 0 ? (
        <Empty className="border">
          <EmptyHeader>
            <EmptyTitle>
              {view === "active"
                ? "No active incidents"
                : "No resolved incidents"}
            </EmptyTitle>
            <EmptyDescription>
              Historical events are available under Alert Events.
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        items && (
          <div className="border">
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
                    <TableCell className="hidden font-mono sm:table-cell">
                      {item.value.toFixed(1)}
                      {item.metric === "temperature_celsius" ? "°C" : "%"}
                    </TableCell>
                    <TableCell className="hidden md:table-cell">
                      {formatTime(item.last_seen_at ?? item.created_at)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
        )
      )}
    </>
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
    <>
      <PageHeader
        title="Alert details"
        status={
          value && (
            <Badge variant="outline">{incidentStatus(value, nodes)}</Badge>
          )
        }
        actions={
          <Button variant="outline" render={<Link href="/alerts" />}>
            Back to Alerts
          </Button>
        }
      />
      {error && (
        <Alert>
          <AlertTitle>Alert could not be loaded</AlertTitle>
          <AlertDescription>
            <Button size="sm" variant="outline" onClick={reload}>
              Retry
            </Button>
          </AlertDescription>
        </Alert>
      )}
      {!error && !value && (
        <TableCardSkeleton
          headers={["Node", "Rule", "Reading"]}
          columns={["text", "text", "mono"]}
        />
      )}
      {value && (
        <section className="flex flex-col gap-4 border p-4">
          <h2 className="font-heading text-base font-semibold">
            {value.message}
          </h2>
          <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-2 text-sm [&_dd]:min-w-0 [&_dd]:break-words">
            <dt>Node</dt>
            <dd>
              <Link
                className="underline focus-visible:outline-2 focus-visible:outline-ring"
                href={`/nodes/${value.node_id}/metrics`}
              >
                {value.node_name}
              </Link>
            </dd>
            <dt>Opened</dt>
            <dd>{formatTime(value.created_at)}</dd>
            {value.last_seen_at && (
              <>
                <dt>Last observed</dt>
                <dd>{formatTime(value.last_seen_at)}</dd>
              </>
            )}
            {value.resolved_at && (
              <>
                <dt>Resolved</dt>
                <dd>{formatTime(value.resolved_at)}</dd>
              </>
            )}
            <dt>Reading</dt>
            <dd>
              {value.value.toFixed(1)} / threshold {value.threshold.toFixed(1)}{" "}
              {value.metric === "temperature_celsius" ? "°C" : "%"}
            </dd>
          </dl>
        </section>
      )}
    </>
  )
}
