"use client"

import * as React from "react"
import {
  ActivityIcon,
  CpuIcon,
  HardDriveIcon,
  MemoryStickIcon,
  NetworkIcon,
  RefreshCwIcon,
} from "lucide-react"
import { Area, AreaChart, CartesianGrid, XAxis, YAxis } from "recharts"

import { MetricsGridSkeleton } from "@/components/loading-states"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  ChartContainer,
  ChartLegend,
  ChartLegendContent,
  ChartTooltip,
  ChartTooltipContent,
  type ChartConfig,
} from "@/components/ui/chart"

const CHART_CONFIG = {
  cpu: { label: "CPU", color: "var(--status-info)" },
  memory: { label: "Memory", color: "var(--status-success)" },
  rx: { label: "Inbound (RX)", color: "var(--status-info)" },
  tx: { label: "Outbound (TX)", color: "var(--status-warning)" },
  read: { label: "Read", color: "var(--status-info)" },
  write: { label: "Write", color: "var(--status-warning)" },
  processes: { label: "PIDs", color: "var(--status-success)" },
} satisfies ChartConfig

const BYTE_UNITS = ["B", "kB", "MB", "GB", "TB", "PB", "EB"]
const BYTE_MULTIPLIERS = new Map(
  BYTE_UNITS.map((unit, index) => [unit.toLowerCase(), 1000 ** index])
)

function parseBytes(text: string | undefined) {
  const match = text?.trim().match(/^(\d+(?:\.\d+)?)\s*([a-z]+)$/i)
  if (!match) return null
  const multiplier = BYTE_MULTIPLIERS.get(match[2].toLowerCase())
  return multiplier === undefined ? null : Number(match[1]) * multiplier
}

function parseIo(value: string | undefined) {
  const [first, second] = value?.split("/") ?? []
  return [parseBytes(first), parseBytes(second)] as const
}

function formatBytes(value: number) {
  const index = Math.min(
    Math.floor(Math.log10(Math.max(1, value)) / 3),
    BYTE_UNITS.length - 1
  )
  return `${Number((value / 1000 ** index).toPrecision(3))} ${BYTE_UNITS[index]}`
}

const percent = (value: number) => `${value}%`
const CHARTS = [
  { title: "CPU", icon: CpuIcon, keys: ["cpu"], format: percent },
  { title: "Memory", icon: MemoryStickIcon, keys: ["memory"], format: percent },
  {
    title: "Network I/O",
    icon: NetworkIcon,
    keys: ["rx", "tx"],
    format: formatBytes,
  },
  {
    title: "Block I/O",
    icon: HardDriveIcon,
    keys: ["read", "write"],
    format: formatBytes,
  },
  { title: "PIDs", icon: ActivityIcon, keys: ["processes"], format: String },
] as const

type Sample = Record<keyof typeof CHART_CONFIG, number | null> & {
  time: number
  memoryUsage: string
}

const timeLabel = (time: number) =>
  new Date(time).toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  })

export function ApplicationMetrics({
  url,
  active = true,
}: {
  url: string
  active?: boolean
}) {
  const chartId = React.useId().replace(/:/g, "")
  const [samples, setSamples] = React.useState<Sample[]>([])
  const [error, setError] = React.useState("")
  const [pending, setPending] = React.useState(true)
  const [refresh, setRefresh] = React.useState(0)

  React.useEffect(() => {
    if (!active) return
    const controller = new AbortController()
    let timer: number

    async function poll() {
      setPending(true)
      try {
        const response = await fetch(url, {
          method: "POST",
          signal: controller.signal,
        })
        const result = await response.json()
        if (!response.ok || !result.success) {
          throw new Error(result.error || "Could not read container metrics.")
        }

        const stats = JSON.parse(result.output)
        const cpu = Number.parseFloat(stats.CPUPerc)
        const memory = Number.parseFloat(stats.MemPerc)
        const processes = Number.parseInt(stats.PIDs, 10)
        if (
          !Number.isFinite(cpu) ||
          !Number.isFinite(memory) ||
          typeof stats.MemUsage !== "string" ||
          processes === 0
        ) {
          throw new Error("Metrics are unavailable for this container.")
        }

        if (controller.signal.aborted) return
        const [rx, tx] = parseIo(stats.NetIO)
        const [read, write] = parseIo(stats.BlockIO)
        const sample: Sample = {
          time: Date.now(),
          cpu,
          memory,
          memoryUsage: stats.MemUsage,
          rx,
          tx,
          read,
          write,
          processes: Number.isFinite(processes) ? processes : null,
        }
        setSamples((previous) => [...previous.slice(-59), sample])
        setError("")
      } catch (error) {
        if (controller.signal.aborted) return
        setError(
          error instanceof Error ? error.message : "Could not load metrics."
        )
      } finally {
        if (!controller.signal.aborted) {
          setPending(false)
          timer = window.setTimeout(poll, 5000)
        }
      }
    }

    void poll()
    return () => {
      controller.abort()
      window.clearTimeout(timer)
    }
  }, [url, refresh, active])

  const latest = samples.at(-1)

  return (
    <div className="@container flex min-w-0 flex-col gap-3">
      <div className="flex flex-wrap items-center justify-end gap-2">
        {latest && (
          <p className="mr-auto font-mono text-xs text-muted-foreground tabular-nums">
            Last sampled at {timeLabel(latest.time)}
          </p>
        )}
        <Button
          size="sm"
          variant="outline"
          disabled={pending}
          onClick={() => setRefresh((value) => value + 1)}
        >
          {pending ? (
            <Spinner data-icon="inline-start" />
          ) : (
            <RefreshCwIcon data-icon="inline-start" />
          )}
          Refresh
        </Button>
      </div>
      {error && (
        <Alert variant="destructive">
          <AlertTitle>
            {latest ? "Metrics update failed" : "Metrics unavailable"}
          </AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}
      {!latest && !error && (
        <MetricsGridSkeleton count={4} label="Loading application metrics…" />
      )}
      {latest && active && (
        <div className="grid grid-cols-1 gap-4 @3xl:grid-cols-2">
          {CHARTS.map(({ title, icon: Icon, keys, format }) => (
            <Card key={title} className="min-w-0">
              <CardHeader className="gap-1">
                <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
                  <CardTitle className="inline-flex shrink-0 items-center gap-2 whitespace-nowrap">
                    <Icon className="size-3.5 shrink-0 text-muted-foreground" />
                    {title}
                  </CardTitle>
                  <CardAction className="col-auto row-auto justify-self-auto font-mono text-xs whitespace-nowrap tabular-nums">
                    {keys
                      .map((key) => {
                        const value = latest[key]
                        if (value === null) return "—"
                        if (key === "memory")
                          return `${format(value)} · ${latest.memoryUsage}`
                        return format(value)
                      })
                      .join(" / ")}
                  </CardAction>
                </div>
                {keys.length > 1 && (
                  <CardDescription>
                    Totals since container start
                  </CardDescription>
                )}
              </CardHeader>
              <CardContent>
                <ChartContainer config={CHART_CONFIG} className="h-48 w-full">
                  <AreaChart
                    accessibilityLayer
                    data={samples}
                    margin={{ top: 6, right: 8, left: 0, bottom: 0 }}
                  >
                    <defs>
                      {keys.map((key) => (
                        <linearGradient
                          key={key}
                          id={`${chartId}-${key}`}
                          x1="0"
                          y1="0"
                          x2="0"
                          y2="1"
                        >
                          <stop
                            offset="5%"
                            stopColor={`var(--color-${key})`}
                            stopOpacity={0.35}
                          />
                          <stop
                            offset="95%"
                            stopColor={`var(--color-${key})`}
                            stopOpacity={0.02}
                          />
                        </linearGradient>
                      ))}
                    </defs>
                    <CartesianGrid vertical={false} />
                    <XAxis
                      dataKey="time"
                      tickFormatter={timeLabel}
                      tickLine={false}
                      axisLine={false}
                      tickMargin={8}
                      minTickGap={32}
                    />
                    <YAxis
                      domain={[
                        0,
                        keys[0] === "cpu" || keys[0] === "memory"
                          ? (max: number) => Math.max(100, max)
                          : "auto",
                      ]}
                      tickLine={false}
                      axisLine={false}
                      tickMargin={6}
                      width={54}
                      tickFormatter={format}
                    />
                    <ChartTooltip
                      cursor={false}
                      content={
                        <ChartTooltipContent
                          indicator="dot"
                          labelFormatter={(label) =>
                            new Date(Number(label)).toLocaleString()
                          }
                          formatter={(value, key, item) => (
                            <div className="flex flex-1 justify-between gap-4">
                              <span className="text-muted-foreground">
                                {
                                  CHART_CONFIG[key as keyof typeof CHART_CONFIG]
                                    ?.label
                                }
                              </span>
                              <span className="font-mono tabular-nums">
                                {format(Number(value))}
                                {key === "memory" &&
                                  ` (${item.payload.memoryUsage})`}
                              </span>
                            </div>
                          )}
                        />
                      }
                    />
                    {keys.map((key) => (
                      <Area
                        key={key}
                        type="monotone"
                        dataKey={key}
                        stroke={`var(--color-${key})`}
                        fill={`url(#${chartId}-${key})`}
                        strokeWidth={1.75}
                        dot={samples.length === 1}
                        isAnimationActive={false}
                      />
                    ))}
                    {keys.length > 1 && (
                      <ChartLegend content={<ChartLegendContent />} />
                    )}
                  </AreaChart>
                </ChartContainer>
              </CardContent>
            </Card>
          ))}
        </div>
      )}
    </div>
  )
}
