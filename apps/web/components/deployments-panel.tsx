"use client"

import * as React from "react"
import Link from "next/link"
import { useSearchParams } from "next/navigation"

import { PageHeader } from "@/components/layout/page-header"
import { TableCardSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button, buttonVariants } from "@/components/ui/button"
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyTitle,
} from "@/components/ui/empty"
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
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { stripLogColors } from "@/lib/log-colors"
import type {
  ApplicationRecord,
  DeploymentLogRecord,
  DeploymentRecord,
  EnvironmentRecord,
  ProjectRecord,
} from "@/lib/api-types"

interface HistoryPage {
  deployments: DeploymentRecord[]
  next_cursor: string | null
}

function useDeploymentData<T>(url: string | null) {
  const [attempt, retry] = React.useReducer(
    (previous: number) => previous + 1,
    0
  )
  const [result, setResult] = React.useState<{
    key: string
    data?: T
    error?: string
  }>()
  const key = `${url ?? ""}#${attempt}`
  React.useEffect(() => {
    if (!url) return
    const controller = new AbortController()
    fetch(url, { signal: controller.signal, cache: "no-store" })
      .then(async (response) => {
        if (!response.ok)
          throw new Error(
            response.status === 404
              ? "Deployment not found"
              : "The request failed"
          )
        const data = (await response.json()) as T
        if (!controller.signal.aborted) setResult({ key, data })
      })
      .catch((error: Error) => {
        if (!controller.signal.aborted) setResult({ key, error: error.message })
      })
    return () => controller.abort()
  }, [url, key])
  return {
    data: result?.key === key ? result.data : undefined,
    error: result?.key === key ? result.error : undefined,
    retry,
  }
}

function DeploymentLogs({ id }: { id: string }) {
  const [lines, setLines] = React.useState<DeploymentLogRecord[]>([])
  const [connection, setConnection] = React.useState<
    "connecting" | "live" | "reconnecting"
  >("connecting")
  React.useEffect(() => {
    const stream = new EventSource(
      `/api/upberth/deployments/${encodeURIComponent(id)}/logs/stream`
    )
    stream.onopen = () => setConnection("live")
    stream.onerror = () => setConnection("reconnecting")
    stream.addEventListener("log", (event: MessageEvent<string>) => {
      try {
        const line = JSON.parse(event.data) as DeploymentLogRecord
        if (line.deployment_id !== id) return
        setLines((previous) => {
          if (previous.some((entry) => entry.sequence === line.sequence))
            return previous
          return [...previous, line].sort((a, b) => a.sequence - b.sequence)
        })
      } catch {
        // Leave visible output intact if one event is malformed.
      }
    })
    return () => stream.close()
  }, [id])
  return (
    <section className="border" aria-label="Build logs">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2">
        <h2 className="font-heading text-sm font-semibold">Build logs</h2>
        <p role="status" className="text-xs text-muted-foreground">
          {connection === "live"
            ? "Connected"
            : connection === "connecting"
              ? "Connecting"
              : "Reconnecting"}
        </p>
      </div>
      <ScrollArea className="h-96 min-w-0">
        <div className="p-3 font-mono text-xs break-words whitespace-pre-wrap">
          {lines.length === 0 ? (
            <p className="text-muted-foreground">
              Waiting for deployment output.
            </p>
          ) : (
            lines.map((line) => (
              <div key={line.sequence}>{stripLogColors(line.line)}</div>
            ))
          )}
        </div>
      </ScrollArea>
      <p className="border-t px-3 py-2 text-xs text-muted-foreground">
        Historical replay may be limited by the control plane.
      </p>
    </section>
  )
}

function DeploymentDetail({
  id,
  apps,
}: {
  id: string
  apps: ApplicationRecord[]
}) {
  const { data, error, retry } = useDeploymentData<DeploymentRecord>(
    `/api/upberth/deployments/${encodeURIComponent(id)}`
  )
  if (error)
    return (
      <Alert>
        <AlertTitle>{error}</AlertTitle>
        <AlertDescription>
          <Button size="sm" variant="outline" onClick={retry}>
            Retry
          </Button>
        </AlertDescription>
      </Alert>
    )
  if (!data)
    return (
      <TableCardSkeleton
        headers={["Deployment", "Release", "Status"]}
        columns={["text", "mono", "status"]}
      />
    )
  const app = apps.find((item) => item.id === data.application_id)
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <strong className="font-mono text-sm break-all">
          {data.commit_sha ?? data.image_tag ?? data.id}
        </strong>
        <StatusIndicator status={data.status} />
        {app && (
          <Button
            size="sm"
            variant="outline"
            render={<Link href={`/applications/${app.project_id}/${app.id}`} />}
          >
            {app.name}
          </Button>
        )}
      </div>
      <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-2 border p-3 text-sm">
        <dt>Queued</dt>
        <dd>
          <time dateTime={data.created_at}>
            {new Date(data.created_at).toLocaleString()}
          </time>
        </dd>
        {data.started_at && (
          <>
            <dt>Started</dt>
            <dd>
              <time dateTime={data.started_at}>
                {new Date(data.started_at).toLocaleString()}
              </time>
            </dd>
          </>
        )}
        {data.finished_at && (
          <>
            <dt>Finished</dt>
            <dd>
              <time dateTime={data.finished_at}>
                {new Date(data.finished_at).toLocaleString()}
              </time>
            </dd>
          </>
        )}
      </dl>
      <DeploymentLogs key={id} id={id} />
    </div>
  )
}

function HistoryFilter({
  label,
  value,
  choices,
  onChange,
}: {
  label: string
  value: string
  choices: { value: string; label: string }[]
  onChange: (value: string) => void
}) {
  return (
    <Field className="w-auto">
      <FieldLabel>{label}</FieldLabel>
      <Select
        value={value || "all"}
        onValueChange={(next) => onChange(next && next !== "all" ? next : "")}
      >
        <SelectTrigger aria-label={label}>
          <SelectValue>
            {choices.find((item) => item.value === value)?.label ?? "All"}
          </SelectValue>
        </SelectTrigger>
        <SelectContent>
          <SelectGroup>
            <SelectItem value="all">All</SelectItem>
            {choices.map((item) => (
              <SelectItem value={item.value} key={item.value}>
                {item.label}
              </SelectItem>
            ))}
          </SelectGroup>
        </SelectContent>
      </Select>
    </Field>
  )
}

const statuses = [
  "queued",
  "building",
  "healthchecking",
  "switching",
  "running",
  "failed",
  "rolled_back",
]
const filters = [
  "project_id",
  "application_id",
  "environment_id",
  "status",
  "from",
  "until",
  "cursor",
]

function HistoryList({
  projects,
  apps,
}: {
  projects: ProjectRecord[]
  apps: ApplicationRecord[]
}) {
  const search = useSearchParams()
  const project = search.get("project_id") ?? ""
  const focusedRow = React.useRef<HTMLButtonElement | null>(null)
  const selected = search.get("deployment")
  const params = new URLSearchParams()
  for (const filter of filters) {
    const value = search.get(filter)
    if (!value) continue
    if (filter === "from" || filter === "until") {
      const date = new Date(value)
      if (
        !/^\d{4}-\d{2}-\d{2}$/.test(value) ||
        !Number.isFinite(date.getTime())
      )
        continue
      if (filter === "until") date.setUTCDate(date.getUTCDate() + 1)
      params.set(filter, date.toISOString())
    } else params.set(filter, value)
  }
  const { data, error, retry } = useDeploymentData<HistoryPage>(
    `/api/upberth/deployments/history?${params}`
  )
  const { data: envData } = useDeploymentData<{
    environments: EnvironmentRecord[]
  }>(
    project
      ? `/api/upberth/projects/${encodeURIComponent(project)}/environments`
      : null
  )
  const change = (key: string, value: string) => {
    const url = new URL(window.location.href)
    if (value) url.searchParams.set(key, value)
    else url.searchParams.delete(key)
    if (key !== "cursor" && key !== "deployment")
      url.searchParams.delete("cursor")
    if (key === "project_id") {
      url.searchParams.delete("environment_id")
      url.searchParams.delete("application_id")
    }
    window.history.pushState(null, "", url)
  }
  return (
    <>
      <PageHeader title="Deployments" />
      <div className="flex flex-wrap items-end gap-3">
        <HistoryFilter
          label="Project"
          value={project}
          choices={projects.map((item) => ({
            value: item.id,
            label: item.name,
          }))}
          onChange={(value) => change("project_id", value)}
        />
        <HistoryFilter
          label="Application"
          value={search.get("application_id") ?? ""}
          choices={apps
            .filter((app) => !project || app.project_id === project)
            .map((app) => ({ value: app.id, label: app.name }))}
          onChange={(value) => change("application_id", value)}
        />
        {project && (
          <HistoryFilter
            label="Environment"
            value={search.get("environment_id") ?? ""}
            choices={(envData?.environments ?? []).map((env) => ({
              value: env.id,
              label: env.name,
            }))}
            onChange={(value) => change("environment_id", value)}
          />
        )}
        <HistoryFilter
          label="Status"
          value={search.get("status") ?? ""}
          choices={statuses.map((status) => ({
            value: status,
            label: status.replaceAll("_", " "),
          }))}
          onChange={(value) => change("status", value)}
        />
        <Field className="w-auto">
          <FieldLabel htmlFor="deployment-from">From</FieldLabel>
          <Input
            id="deployment-from"
            type="date"
            value={search.get("from") ?? ""}
            onChange={(event) => change("from", event.target.value)}
          />
        </Field>
        <Field className="w-auto">
          <FieldLabel htmlFor="deployment-until">Through</FieldLabel>
          <Input
            id="deployment-until"
            type="date"
            value={search.get("until") ?? ""}
            onChange={(event) => change("until", event.target.value)}
          />
        </Field>
      </div>
      {error ? (
        <Alert>
          <AlertTitle>Unable to load deployment history</AlertTitle>
          <AlertDescription>
            <Button size="sm" variant="outline" onClick={retry}>
              Retry
            </Button>
          </AlertDescription>
        </Alert>
      ) : !data ? (
        <TableCardSkeleton
          headers={["Application", "Status", "Release", "Time"]}
          columns={["text", "status", "mono", "mono"]}
        />
      ) : data.deployments.length === 0 ? (
        <Empty>
          <EmptyHeader>
            <EmptyTitle>No deployments</EmptyTitle>
            <EmptyDescription>
              Try another project, status, or date range.
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        <div className="border">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Application</TableHead>
                <TableHead>Status</TableHead>
                <TableHead className="hidden sm:table-cell">Release</TableHead>
                <TableHead className="hidden md:table-cell">Queued</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {data.deployments.map((dep) => (
                <TableRow key={dep.id}>
                  <TableCell>
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={(event) => {
                        focusedRow.current = event.currentTarget
                        change("deployment", dep.id)
                      }}
                    >
                      {apps.find((app) => app.id === dep.application_id)
                        ?.name ?? dep.application_id}
                    </Button>
                  </TableCell>
                  <TableCell>
                    <StatusIndicator status={dep.status} />
                  </TableCell>
                  <TableCell className="hidden font-mono sm:table-cell">
                    {dep.commit_sha?.slice(0, 7) ??
                      dep.image_tag ??
                      dep.id.slice(0, 8)}
                  </TableCell>
                  <TableCell className="hidden md:table-cell">
                    <time dateTime={dep.created_at}>
                      {new Date(dep.created_at).toLocaleString()}
                    </time>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      )}
      {(search.has("cursor") || data?.next_cursor) && (
        <div className="flex gap-2">
          {search.has("cursor") && (
            <Button
              variant="outline"
              size="sm"
              onClick={() => change("cursor", "")}
            >
              First page
            </Button>
          )}
          {data?.next_cursor && (
            <Button
              variant="outline"
              size="sm"
              onClick={() => change("cursor", data.next_cursor ?? "")}
            >
              Next page
            </Button>
          )}
        </div>
      )}
      <Sheet
        open={Boolean(selected)}
        onOpenChange={(open) => {
          if (!open) change("deployment", "")
        }}
      >
        <SheetContent
          className="w-full overflow-y-auto sm:max-w-xl"
          finalFocus={() => focusedRow.current ?? false}
        >
          <SheetHeader className="border-b">
            <SheetTitle>Deployment details</SheetTitle>
            <SheetDescription>
              Inspect the selected release and build output.
            </SheetDescription>
          </SheetHeader>
          {selected && (
            <div className="flex flex-col gap-4 p-4">
              <Link
                className={`self-start ${buttonVariants({ variant: "outline", size: "sm" })}`}
                href={`/deployments/${encodeURIComponent(selected)}`}
              >
                Open full page
              </Link>
              <DeploymentDetail key={selected} id={selected} apps={apps} />
            </div>
          )}
        </SheetContent>
      </Sheet>
    </>
  )
}

export function DeploymentsPanel({
  deploymentId,
  projects,
  apps,
}: {
  deploymentId?: string
  projects: ProjectRecord[]
  apps: ApplicationRecord[]
}) {
  if (!deploymentId) return <HistoryList projects={projects} apps={apps} />
  return (
    <>
      <PageHeader
        title="Deployment details"
        actions={
          <Button variant="outline" render={<Link href="/deployments" />}>
            Back to Deployments
          </Button>
        }
      />
      <DeploymentDetail id={deploymentId} apps={apps} />
    </>
  )
}
