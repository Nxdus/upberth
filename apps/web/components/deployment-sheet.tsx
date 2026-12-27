"use client"

import * as React from "react"
import Link from "next/link"
import { ArrowUpRightIcon, CopyIcon, RotateCcwIcon } from "lucide-react"

import { TableCardSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { useLiveInvalidation } from "@/components/live-events"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button, buttonVariants } from "@/components/ui/button"
import { Card, CardContent, CardTitle } from "@/components/ui/card"
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet"
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { logTextColor, stripLogColors } from "@/lib/log-colors"
import { cn } from "@/lib/utils"
import type {
  DeploymentLogRecord,
  DeploymentRecord,
} from "@/lib/api-types"

export function useDeploymentFetch<T>(url: string | null) {
  const [attempt, retry] = React.useReducer(
    (previous: number) => previous + 1,
    0
  )
  const [result, setResult] = React.useState<{
    url: string
    attempt: number
    data?: T
    error?: string
  }>()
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
        if (!controller.signal.aborted)
          setResult({ url, attempt, data })
      })
      .catch((error: Error) => {
        if (!controller.signal.aborted)
          setResult((prev) => ({
            url,
            attempt,
            data: prev?.url === url ? prev.data : undefined,
            error: prev?.url === url && prev.data !== undefined ? undefined : error.message,
          }))
      })
    return () => controller.abort()
  }, [url, attempt])
  const sameUrl = result?.url === url
  return {
    data: sameUrl ? result.data : undefined,
    error: sameUrl ? result.error : undefined,
    retry,
  }
}

export function DeploymentLogsCard({
  id,
  fillHeight = false,
}: {
  id: string
  fillHeight?: boolean
}) {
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
    <div
      className={cn(
        "flex min-w-0 flex-col gap-2",
        fillHeight && "min-h-0 flex-1"
      )}
    >
      <Card
        aria-label="Build logs"
        className={cn(
          "min-w-0 gap-0 overflow-hidden py-0",
          fillHeight && "min-h-0 flex-1"
        )}
      >
        <div className="flex shrink-0 items-center justify-between gap-2 border-b px-4 py-2.5">
          <div className="flex min-w-0 items-center gap-2">
            <CardTitle className="shrink-0 text-sm whitespace-nowrap">
              Build logs
            </CardTitle>
            <span className="truncate font-mono text-xs text-muted-foreground">
              {id.slice(0, 8)}
            </span>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <Badge variant="outline" role="status">
              {connection === "live"
                ? "Connected"
                : connection === "connecting"
                  ? "Connecting"
                  : "Reconnecting"}
            </Badge>
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    type="button"
                    size="icon-sm"
                    variant="ghost"
                    aria-label="Copy build logs"
                    disabled={lines.length === 0}
                    onClick={() => {
                      void navigator.clipboard.writeText(
                        lines.map((entry) => stripLogColors(entry.line)).join("\n")
                      )
                      toast.add({ type: "success", title: "Logs copied" })
                    }}
                  >
                    <CopyIcon aria-hidden="true" />
                  </Button>
                }
              />
              <TooltipContent>Copy build logs</TooltipContent>
            </Tooltip>
          </div>
        </div>
        <CardContent
          className={cn(
            "min-w-0 overflow-auto p-4 font-mono text-xs leading-relaxed",
            fillHeight ? "min-h-64 flex-1" : "h-[calc(100svh-22rem)] min-h-96"
          )}
        >
          {lines.length === 0 ? (
            <p className="text-muted-foreground">
              Waiting for deployment output.
            </p>
          ) : (
            <div className="flex w-max min-w-full flex-col gap-0.5">
              {lines.map((entry, idx) => {
                const line = stripLogColors(entry.line)
                return (
                  <div
                    key={entry.sequence}
                    className="grid grid-cols-[2rem_1fr] gap-2"
                  >
                    <span className="text-right text-muted-foreground tabular-nums select-none">
                      {idx + 1}
                    </span>
                    <span
                      className={cn(
                        "whitespace-pre",
                        logTextColor(line, entry.stream === "system")
                      )}
                    >
                      {line}
                    </span>
                  </div>
                )
              })}
            </div>
          )}
        </CardContent>
      </Card>
      <p className="text-xs text-muted-foreground">
        Historical replay may be limited by the control plane.
      </p>
    </div>
  )
}

export function DeploymentDetailView({
  id,
  canRollback = false,
  onRollback,
  rollingBack = false,
  headerAction,
  fillHeight = false,
}: {
  id: string
  canRollback?: boolean
  onRollback?: (deployment: DeploymentRecord) => void
  rollingBack?: boolean
  headerAction?: React.ReactNode
  fillHeight?: boolean
}) {
  const { data, error, retry } = useDeploymentFetch<DeploymentRecord>(
    `/api/upberth/deployments/${encodeURIComponent(id)}`
  )
  useLiveInvalidation(["deployments"], retry)

  if (error) {
    return (
      <Alert variant="destructive">
        <AlertTitle>{error}</AlertTitle>
        <AlertDescription>
          <Button size="sm" variant="outline" onClick={retry}>
            Retry
          </Button>
        </AlertDescription>
      </Alert>
    )
  }

  if (!data) {
    return (
      <TableCardSkeleton
        headers={["Deployment", "Release", "Status"]}
        columns={["text", "mono", "status"]}
        rows={2}
      />
    )
  }

  return (
    <div
      className={cn(
        "flex min-w-0 flex-col gap-5",
        fillHeight && "min-h-0 flex-1"
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2.5">
          <code className="font-mono text-sm font-medium break-all">
            {data.commit_sha?.slice(0, 7) ?? data.image_tag ?? data.id}
          </code>
          <StatusIndicator status={data.status} />
        </div>
        {(headerAction || (canRollback && onRollback && data.status === "running")) && (
          <div className="flex flex-wrap items-center gap-2">
            {headerAction}
            {canRollback && onRollback && data.status === "running" && (
              <Button
                size="sm"
                variant="outline"
                disabled={rollingBack}
                onClick={() => onRollback(data)}
              >
                {rollingBack ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <RotateCcwIcon data-icon="inline-start" />
                )}
                Rollback to release
              </Button>
            )}
          </div>
        )}
      </div>

      <dl className="grid grid-cols-1 gap-x-6 gap-y-3 border-b pb-5 text-sm sm:grid-cols-3">
        <div className="flex flex-col gap-1">
          <dt className="text-xs text-muted-foreground">Queued</dt>
          <dd className="font-mono text-xs whitespace-nowrap tabular-nums">
            <time dateTime={data.created_at}>
              {new Date(data.created_at).toLocaleString()}
            </time>
          </dd>
        </div>
        {data.started_at && (
          <div className="flex flex-col gap-1">
            <dt className="text-xs text-muted-foreground">Started</dt>
            <dd className="font-mono text-xs whitespace-nowrap tabular-nums">
              <time dateTime={data.started_at}>
                {new Date(data.started_at).toLocaleString()}
              </time>
            </dd>
          </div>
        )}
        {data.finished_at && (
          <div className="flex flex-col gap-1">
            <dt className="text-xs text-muted-foreground">Finished</dt>
            <dd className="font-mono text-xs whitespace-nowrap tabular-nums">
              <time dateTime={data.finished_at}>
                {new Date(data.finished_at).toLocaleString()}
              </time>
            </dd>
          </div>
        )}
      </dl>

      <DeploymentLogsCard key={id} id={id} fillHeight={fillHeight} />
    </div>
  )
}

export function DeploymentSheet({
  deploymentId,
  onOpenChange,
  finalFocus,
}: {
  deploymentId: string | null
  onOpenChange: (open: boolean) => void
  finalFocus?: React.ComponentProps<typeof SheetContent>["finalFocus"]
}) {
  return (
    <Sheet open={Boolean(deploymentId)} onOpenChange={onOpenChange}>
      <SheetContent
        className="w-full gap-0 overflow-hidden p-0 data-[side=right]:sm:max-w-3xl"
        finalFocus={finalFocus}
      >
        <SheetHeader className="border-b px-6 py-4 pr-14">
          <SheetTitle>Deployment details</SheetTitle>
          <SheetDescription>
            Inspect the selected release and live build output.
          </SheetDescription>
        </SheetHeader>
        {deploymentId && (
          <div className="flex min-h-0 flex-1 flex-col overflow-y-auto p-6">
            <DeploymentDetailView
              key={deploymentId}
              id={deploymentId}
              fillHeight
              headerAction={
                <Link
                  href={`/deployments/${encodeURIComponent(deploymentId)}`}
                  className={buttonVariants({ variant: "outline", size: "sm" })}
                >
                  Open full page
                  <ArrowUpRightIcon data-icon="inline-end" />
                </Link>
              }
            />
          </div>
        )}
      </SheetContent>
    </Sheet>
  )
}
