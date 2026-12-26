"use client"

import * as React from "react"
import {
  AlertTriangleIcon,
  CopyIcon,
  RefreshCwIcon,
  ScrollTextIcon,
} from "lucide-react"

import { LogLinesSkeleton } from "@/components/loading-states"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Field, FieldLabel } from "@/components/ui/field"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Spinner } from "@/components/ui/spinner"
import { Switch } from "@/components/ui/switch"
import { toast } from "@/components/ui/toast"
import type { ContainerActionResponse } from "@/lib/api-types"
import { logTextColor, stripLogColors } from "@/lib/log-colors"
import { cn } from "@/lib/utils"

interface ParsedLogLine {
  time: string | null
  message: string
}

const ISO_PREFIX_RE =
  /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2}))\s+(.*)$/

function parseLogLine(raw: string): ParsedLogLine {
  let time: string | null = null
  let message = stripLogColors(raw)

  const match = message.match(ISO_PREFIX_RE)
  if (match?.[1] && match[2] !== undefined) {
    const parsed = new Date(match[1])
    if (!Number.isNaN(parsed.getTime())) {
      time = parsed.toLocaleTimeString([], {
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
        hourCycle: "h23",
      })
      message = match[2]
    }
  }

  return { time, message }
}

export function ContainerLogsConsole({
  fetchUrl,
  containerLabel,
  embedded = false,
  disabled = false,
  disabledMessage = "No active container assigned.",
  fillHeight = false,
}: {
  fetchUrl: string
  containerLabel?: string | null
  embedded?: boolean
  disabled?: boolean
  disabledMessage?: string
  fillHeight?: boolean
}) {
  const [rawOutput, setRawOutput] = React.useState("")
  const [loading, setLoading] = React.useState(false)
  const [loaded, setLoaded] = React.useState(false)
  const request = React.useRef<AbortController | null>(null)
  const [error, setError] = React.useState<string | null>(null)
  const [autoRefresh, setAutoRefresh] = React.useState(true)
  const [currentUrl, setCurrentUrl] = React.useState(fetchUrl)

  if (currentUrl !== fetchUrl) {
    setCurrentUrl(fetchUrl)
    setRawOutput("")
    setLoaded(false)
    setLoading(false)
    setError(null)
  }

  const fetchLogs = React.useCallback(async () => {
    if (disabled || request.current) return
    const controller = new AbortController()
    request.current = controller
    setLoading(true)
    try {
      const res = await fetch(fetchUrl, { method: "POST", signal: controller.signal })
      const data = await res.json().catch(() => ({}))
      if (controller.signal.aborted) return
      if (!res.ok) {
        setError(
          (data as { error?: string }).error ?? "Unable to fetch container logs"
        )
        return
      }
      const result = data as ContainerActionResponse
      if (!result.success) {
        setError(result.error ?? "Unable to fetch container logs")
        return
      }
      setError(null)
      setRawOutput(result.output)
      setLoaded(true)
    } catch {
      if (!controller.signal.aborted) setError("Could not reach the control plane.")
    } finally {
      if (request.current === controller) {
        request.current = null
        setLoading(false)
      }
    }
  }, [disabled, fetchUrl])

  React.useEffect(() => {
    const timer = window.setTimeout(() => void fetchLogs(), 0)
    return () => {
      window.clearTimeout(timer)
      request.current?.abort()
      request.current = null
    }
  }, [fetchLogs])

  React.useEffect(() => {
    if (disabled || !autoRefresh) return
    const timer = window.setInterval(() => {
      void fetchLogs()
    }, 3000)
    return () => window.clearInterval(timer)
  }, [disabled, autoRefresh, fetchLogs])

  const parsedLines = React.useMemo<ParsedLogLine[]>(() => {
    if (!rawOutput) return []
    return rawOutput
      .replace(/\r\n/g, "\n")
      .split("\n")
      .filter((l) => l.length > 0)
      .map(parseLogLine)
  }, [rawOutput])

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(rawOutput)
      toast.add({ type: "success", title: "Runtime logs copied" })
    } catch {
      toast.add({ type: "error", title: "Could not copy to clipboard" })
    }
  }

  return (
    <div className={cn("flex flex-col gap-3", fillHeight && "md:min-h-0 md:flex-1")}>
      {error && (
        <Alert variant="destructive">
          <AlertTriangleIcon />
          <AlertTitle>Unable to load runtime logs</AlertTitle>
          <AlertDescription className="flex flex-col items-start gap-2 text-xs">
            <span className="break-all">
              {error} {rawOutput && "Showing the last logs loaded successfully."}
            </span>
            <Button size="sm" variant="outline" className="w-fit" disabled={loading} onClick={() => void fetchLogs()}>Retry loading logs</Button>
          </AlertDescription>
        </Alert>
      )}

      <div className={cn("flex flex-col overflow-hidden bg-card", !embedded && "rounded-xl shadow-xs ring-1 ring-foreground/10", fillHeight && "md:min-h-0 md:flex-1")}>
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5">
          <div className="flex min-w-0 flex-wrap items-center gap-2.5">
            {!embedded && (
              <span className="inline-flex items-center gap-1.5 text-sm font-medium">
                <ScrollTextIcon className="size-4 text-muted-foreground" />
                Runtime Logs
              </span>
            )}
            {containerLabel && (
              <span className="truncate font-mono text-xs text-muted-foreground">
                {containerLabel}
              </span>
            )}
            {parsedLines.length > 0 && (
              <span className="text-xs text-muted-foreground tabular-nums">
                {parsedLines.length} lines
              </span>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <Field orientation="horizontal" className="w-auto gap-1.5">
              <Switch
                id="logs-auto-refresh"
                checked={autoRefresh}
                disabled={disabled}
                onCheckedChange={setAutoRefresh}
              />
              <FieldLabel
                htmlFor="logs-auto-refresh"
                className="text-xs font-normal whitespace-nowrap text-muted-foreground"
              >
                Auto-refresh
              </FieldLabel>
            </Field>
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    aria-label="Refresh runtime logs"
                    size="icon-sm"
                    variant="ghost"
                    disabled={disabled || loading}
                    onClick={() => void fetchLogs()}
                  >
                    {loading ? (
                      <Spinner aria-hidden="true" />
                    ) : (
                      <RefreshCwIcon aria-hidden="true" />
                    )}
                  </Button>
                }
              />
              <TooltipContent>Refresh runtime logs</TooltipContent>
            </Tooltip>
            <Tooltip>
              <TooltipTrigger
                render={
                  <Button
                    aria-label="Copy runtime logs"
                    size="icon-sm"
                    variant="ghost"
                    disabled={!rawOutput}
                    onClick={handleCopy}
                  >
                    <CopyIcon aria-hidden="true" />
                  </Button>
                }
              />
              <TooltipContent>Copy runtime logs</TooltipContent>
            </Tooltip>
          </div>
        </div>

        <ScrollArea
          key={fetchUrl}
          className={cn(
            "h-96 overflow-hidden",
            fillHeight && "md:h-auto md:min-h-0 md:flex-1",
            embedded && "[&_[data-slot=scroll-area-viewport]]:overscroll-y-contain"
          )}
        >
          <div className="flex flex-col gap-0.5 p-3.5 font-mono text-xs leading-relaxed">
            {disabled ? (
              <span className="font-sans text-muted-foreground">{disabledMessage}</span>
            ) : parsedLines.length === 0 ? error ? null : loaded && !loading ? (
              <span className="font-sans text-muted-foreground">No log output yet.</span>
            ) : (
              <LogLinesSkeleton rows={8} />
            ) : (
              parsedLines.map((entry, idx) => (
                <div
                  key={`${idx}-${entry.time ?? ""}-${entry.message.slice(0, 24)}`}
                  className={cn(
                    "grid gap-2",
                    entry.time
                      ? "grid-cols-[2.25rem_8ch_minmax(0,1fr)]"
                      : "grid-cols-[2.25rem_1fr]"
                  )}
                >
                  <span className="text-right text-muted-foreground tabular-nums select-none">
                    {idx + 1}
                  </span>
                  {entry.time && (
                    <span className="whitespace-nowrap text-muted-foreground tabular-nums select-none">
                      {entry.time}
                    </span>
                  )}
                  <span
                    className={cn(
                      "break-all whitespace-pre-wrap",
                      logTextColor(entry.message)
                    )}
                  >
                    {entry.message}
                  </span>
                </div>
              ))
            )}
          </div>
        </ScrollArea>
      </div>
    </div>
  )
}
