"use client"

import * as React from "react"
import Link from "next/link"
import { useSearchParams } from "next/navigation"
import { format } from "date-fns"
import { ArrowLeftIcon, CalendarIcon } from "lucide-react"
import type { DateRange } from "react-day-picker"

import {
  DeploymentDetailView,
  DeploymentSheet,
  useDeploymentFetch,
} from "@/components/deployment-sheet"
import { PageHeader } from "@/components/layout/page-header"
import { TableCardSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { useLiveInvalidation } from "@/components/live-events"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { Calendar } from "@/components/ui/calendar"
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Field, FieldLabel } from "@/components/ui/field"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover"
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
import { DOMAIN_ICONS } from "@/lib/icons"
import { cn } from "@/lib/utils"
import type {
  ApplicationRecord,
  DeploymentRecord,
  EnvironmentRecord,
  ProjectRecord,
} from "@/lib/api-types"

interface HistoryPage {
  deployments: DeploymentRecord[]
  next_cursor: string | null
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
    <Field className="w-auto min-w-36">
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

function parseDateParam(value: string | null): Date | undefined {
  if (!value || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return undefined
  const [year, month, day] = value.split("-").map(Number)
  const date = new Date(year, month - 1, day)
  return Number.isFinite(date.getTime()) ? date : undefined
}

function formatDateParam(date: Date | undefined): string {
  return date ? format(date, "yyyy-MM-dd") : ""
}

function DateRangeFilter({
  from,
  until,
  onChange,
}: {
  from: string
  until: string
  onChange: (from: string, until: string) => void
}) {
  const fromDate = parseDateParam(from)
  const untilDate = parseDateParam(until)
  const selected: DateRange | undefined =
    fromDate || untilDate ? { from: fromDate, to: untilDate } : undefined

  const label = fromDate
    ? untilDate
      ? `${format(fromDate, "LLL dd, y")} – ${format(untilDate, "LLL dd, y")}`
      : format(fromDate, "LLL dd, y")
    : "Pick a date range"

  return (
    <Field className="w-auto">
      <FieldLabel htmlFor="deployment-date-range">Date range</FieldLabel>
      <Popover>
        <PopoverTrigger
          render={
            <Button
              id="deployment-date-range"
              variant="outline"
              className={cn(
                "min-w-52 justify-start font-normal",
                !selected && "text-muted-foreground"
              )}
            />
          }
        >
          <CalendarIcon data-icon="inline-start" aria-hidden="true" />
          <span>{label}</span>
        </PopoverTrigger>
        <PopoverContent className="w-auto p-0" align="start">
          <Calendar
            mode="range"
            defaultMonth={fromDate}
            selected={selected}
            onSelect={(range) =>
              onChange(formatDateParam(range?.from), formatDateParam(range?.to))
            }
            numberOfMonths={2}
          />
          {selected && (
            <div className="flex items-center justify-end border-t p-2">
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onChange("", "")}
              >
                Clear
              </Button>
            </div>
          )}
        </PopoverContent>
      </Popover>
    </Field>
  )
}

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
  const DeployIcon = DOMAIN_ICONS.deployments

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

  const { data, error, retry } = useDeploymentFetch<HistoryPage>(
    `/api/upberth/deployments/history?${params}`
  )
  useLiveInvalidation(["deployments"], retry)
  const { data: envData } = useDeploymentFetch<{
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

  const changeMany = (updates: Record<string, string>) => {
    const url = new URL(window.location.href)
    for (const [key, value] of Object.entries(updates)) {
      if (value) url.searchParams.set(key, value)
      else url.searchParams.delete(key)
    }
    url.searchParams.delete("cursor")
    window.history.pushState(null, "", url)
  }

  return (
    <div className="flex flex-1 flex-col gap-6">
      <PageHeader
        title="Deployments"
        description="Track builds and release history across all projects."
      />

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
        <DateRangeFilter
          from={search.get("from") ?? ""}
          until={search.get("until") ?? ""}
          onChange={(from, until) => changeMany({ from, until })}
        />
      </div>

      {error ? (
        <Alert variant="destructive">
          <AlertTitle>Unable to load deployment history</AlertTitle>
          <AlertDescription>
            <Button size="sm" variant="outline" onClick={retry}>
              Retry
            </Button>
          </AlertDescription>
        </Alert>
      ) : !data ? (
        <TableCardSkeleton
          headers={["Application", "Status", "Release", "Queued"]}
          columns={["text", "status", "mono", "mono"]}
        />
      ) : data.deployments.length === 0 ? (
        <Empty className="min-h-80 border md:max-h-[600px]">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <DeployIcon />
            </EmptyMedia>
            <EmptyTitle>No deployments</EmptyTitle>
            <EmptyDescription>
              Try another project, status, or date range.
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        <Card>
          <CardContent>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Application</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead className="hidden sm:table-cell">
                    Release
                  </TableHead>
                  <TableHead className="hidden md:table-cell">Queued</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {data.deployments.map((dep) => (
                  <TableRow key={dep.id}>
                    <TableCell>
                      <Button
                        variant="link"
                        size="sm"
                        className="h-auto px-0 font-medium"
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
                    <TableCell className="hidden font-mono text-xs text-muted-foreground sm:table-cell">
                      {dep.commit_sha?.slice(0, 7) ??
                        dep.image_tag ??
                        dep.id.slice(0, 8)}
                    </TableCell>
                    <TableCell className="hidden font-mono text-xs text-muted-foreground tabular-nums md:table-cell">
                      <time dateTime={dep.created_at}>
                        {new Date(dep.created_at).toLocaleString()}
                      </time>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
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

      <DeploymentSheet
        deploymentId={selected}
        onOpenChange={(open) => {
          if (!open) change("deployment", "")
        }}
        finalFocus={() => focusedRow.current ?? false}
      />
    </div>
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
    <div className="flex flex-col gap-6">
      <PageHeader
        title="Deployment details"
        actions={
          <Button variant="outline" render={<Link href="/deployments" />}>
            <ArrowLeftIcon data-icon="inline-start" />
            Back to Deployments
          </Button>
        }
      />
      <DeploymentDetailView id={deploymentId} />
    </div>
  )
}
