"use client"

import * as React from "react"
import {
  CpuIcon,
  GaugeIcon,
  HardDriveIcon,
  ListIcon,
  MemoryStickIcon,
  NetworkIcon,
  ThermometerIcon,
} from "lucide-react"
import {
  Area,
  AreaChart,
  CartesianGrid,
  Line,
  LineChart,
  XAxis,
  YAxis,
} from "recharts"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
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
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/components/ui/popover"
import { ScrollArea } from "@/components/ui/scroll-area"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import type { MetricSampleRecord } from "@/lib/api-types"
import { cn } from "@/lib/utils"

const CPU_CONFIG = {
  cpu: {
    label: "CPU",
    color: "var(--status-info)",
  },
} satisfies ChartConfig

const MEMORY_CONFIG = {
  memory: {
    label: "Memory",
    color: "var(--status-success)",
  },
} satisfies ChartConfig

const NETWORK_CONFIG = {
  rx: {
    label: "Inbound (RX)",
    color: "var(--status-info)",
  },
  tx: {
    label: "Outbound (TX)",
    color: "var(--status-warning)",
  },
} satisfies ChartConfig

const LOAD_CONFIG = {
  load1: {
    label: "1m",
    color: "var(--status-info)",
  },
  load5: {
    label: "5m",
    color: "var(--status-warning)",
  },
  load15: {
    label: "15m",
    color: "var(--muted-foreground)",
  },
} satisfies ChartConfig

const DISK_CONFIG = {
  disk: {
    label: "Disk",
    color: "var(--status-warning)",
  },
} satisfies ChartConfig

const TEMP_CONFIG = {
  temp: {
    label: "Max Temp",
    color: "var(--destructive)",
  },
} satisfies ChartConfig

interface MetricPoint {
  time: string
  fullTime: string
  cpu: number
  memory: number
  memoryLabel: string
  disk: number
  diskLabel: string
  rx: number
  tx: number
  load1: number
  load5: number
  load15: number
  temp: number | null
}

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`
}

function formatRate(bytesPerSec: number): string {
  if (bytesPerSec >= 1024 * 1024 * 1024) {
    return `${(bytesPerSec / (1024 * 1024 * 1024)).toFixed(1)} GB/s`
  }
  if (bytesPerSec >= 1024 * 1024) {
    return `${(bytesPerSec / (1024 * 1024)).toFixed(1)} MB/s`
  }
  if (bytesPerSec >= 1024) {
    return `${(bytesPerSec / 1024).toFixed(1)} KB/s`
  }
  return `${Math.round(bytesPerSec)} B/s`
}

function formatAxisRate(bytesPerSec: number): string {
  if (bytesPerSec >= 1024 * 1024) {
    return `${(bytesPerSec / (1024 * 1024)).toFixed(0)}M`
  }
  if (bytesPerSec >= 1024) {
    return `${(bytesPerSec / 1024).toFixed(0)}K`
  }
  return `${Math.round(bytesPerSec)}B`
}

export function NodeMetricsGrid({
  samples,
  className,
}: {
  samples: MetricSampleRecord[]
  className?: string
}) {
  const uid = React.useId().replace(/:/g, "")
  const cpuGradId = `grad-cpu-${uid}`
  const memGradId = `grad-mem-${uid}`
  const rxGradId = `grad-rx-${uid}`
  const txGradId = `grad-tx-${uid}`
  const diskGradId = `grad-disk-${uid}`
  const tempGradId = `grad-temp-${uid}`

  const data = React.useMemo<MetricPoint[]>(
    () =>
      samples.map((s) => {
        const d = new Date(s.recorded_at)
        const memPct =
          s.memory_total_bytes > 0
            ? (s.memory_used_bytes / s.memory_total_bytes) * 100
            : 0
        const diskPct =
          s.disk_total_bytes > 0
            ? (s.disk_used_bytes / s.disk_total_bytes) * 100
            : 0

        return {
          time: d.toLocaleTimeString([], {
            hour: "2-digit",
            minute: "2-digit",
            second: "2-digit",
          }),
          fullTime: d.toLocaleString(),
          cpu: Number(
            Math.min(100, Math.max(0, s.cpu_usage_percent)).toFixed(1)
          ),
          memory: Number(Math.min(100, Math.max(0, memPct)).toFixed(1)),
          memoryLabel: `${formatGiB(s.memory_used_bytes)} / ${formatGiB(s.memory_total_bytes)}`,
          disk: Number(Math.min(100, Math.max(0, diskPct)).toFixed(1)),
          diskLabel:
            s.disk_total_bytes > 0
              ? `${formatGiB(s.disk_used_bytes)} / ${formatGiB(s.disk_total_bytes)}`
              : "—",
          rx: s.network_rx_bytes_per_sec ?? 0,
          tx: s.network_tx_bytes_per_sec ?? 0,
          load1: Number((s.load_avg_1m ?? 0).toFixed(2)),
          load5: Number((s.load_avg_5m ?? 0).toFixed(2)),
          load15: Number((s.load_avg_15m ?? 0).toFixed(2)),
          temp:
            typeof s.max_temperature_celsius === "number" &&
            Number.isFinite(s.max_temperature_celsius)
              ? Number(s.max_temperature_celsius.toFixed(1))
              : null,
        }
      }),
    [samples]
  )

  const latest = data[data.length - 1]
  const latestSensors = samples[samples.length - 1]?.temperatures ?? []
  const hasTempData = data.some((pt) => pt.temp !== null)

  return (
    <div className={cn("grid grid-cols-1 gap-4 lg:grid-cols-2", className)}>
      {/* 1. CPU */}
      <Card>
        <CardHeader>
          <CardTitle className="inline-flex items-center gap-2">
            <CpuIcon className="size-3.5 text-muted-foreground" />
            CPU
          </CardTitle>
          <CardAction>
            <span className="font-mono text-xs font-medium tabular-nums">
              {latest ? `${latest.cpu.toFixed(1)}%` : "—"}
            </span>
          </CardAction>
        </CardHeader>
        <CardContent>
          <ChartContainer config={CPU_CONFIG} className="h-48 w-full">
            <AreaChart
              data={data}
              margin={{ top: 6, right: 8, left: 0, bottom: 0 }}
            >
              <defs>
                <linearGradient id={cpuGradId} x1="0" y1="0" x2="0" y2="1">
                  <stop
                    offset="5%"
                    stopColor="var(--color-cpu)"
                    stopOpacity={0.35}
                  />
                  <stop
                    offset="95%"
                    stopColor="var(--color-cpu)"
                    stopOpacity={0.02}
                  />
                </linearGradient>
              </defs>
              <CartesianGrid vertical={false} />
              <XAxis
                dataKey="time"
                tickLine={false}
                axisLine={false}
                tickMargin={8}
                minTickGap={32}
              />
              <YAxis
                domain={[0, 100]}
                tickLine={false}
                axisLine={false}
                tickMargin={6}
                width={38}
                tickFormatter={(v) => `${v}%`}
              />
              <ChartTooltip
                cursor={false}
                content={
                  <ChartTooltipContent
                    indicator="dot"
                    labelFormatter={(_, payload) => {
                      const pt = payload?.[0]?.payload as
                        | MetricPoint
                        | undefined
                      return pt?.fullTime ?? ""
                    }}
                    formatter={(value) => (
                      <div className="flex flex-1 items-center justify-between gap-4 leading-none">
                        <span className="text-muted-foreground">CPU</span>
                        <span className="font-mono font-medium text-foreground tabular-nums">
                          {value}%
                        </span>
                      </div>
                    )}
                  />
                }
              />
              <Area
                type="monotone"
                dataKey="cpu"
                stroke="var(--color-cpu)"
                fill={`url(#${cpuGradId})`}
                strokeWidth={1.75}
                isAnimationActive={false}
              />
            </AreaChart>
          </ChartContainer>
        </CardContent>
      </Card>

      {/* 2. Memory */}
      <Card>
        <CardHeader>
          <CardTitle className="inline-flex items-center gap-2">
            <MemoryStickIcon className="size-3.5 text-muted-foreground" />
            Memory
          </CardTitle>
          <CardAction>
            <span className="font-mono text-xs font-medium tabular-nums">
              {latest
                ? `${latest.memory.toFixed(0)}% · ${latest.memoryLabel}`
                : "—"}
            </span>
          </CardAction>
        </CardHeader>
        <CardContent>
          <ChartContainer config={MEMORY_CONFIG} className="h-48 w-full">
            <AreaChart
              data={data}
              margin={{ top: 6, right: 8, left: 0, bottom: 0 }}
            >
              <defs>
                <linearGradient id={memGradId} x1="0" y1="0" x2="0" y2="1">
                  <stop
                    offset="5%"
                    stopColor="var(--color-memory)"
                    stopOpacity={0.35}
                  />
                  <stop
                    offset="95%"
                    stopColor="var(--color-memory)"
                    stopOpacity={0.02}
                  />
                </linearGradient>
              </defs>
              <CartesianGrid vertical={false} />
              <XAxis
                dataKey="time"
                tickLine={false}
                axisLine={false}
                tickMargin={8}
                minTickGap={32}
              />
              <YAxis
                domain={[0, 100]}
                tickLine={false}
                axisLine={false}
                tickMargin={6}
                width={38}
                tickFormatter={(v) => `${v}%`}
              />
              <ChartTooltip
                cursor={false}
                content={
                  <ChartTooltipContent
                    indicator="dot"
                    labelFormatter={(_, payload) => {
                      const pt = payload?.[0]?.payload as
                        | MetricPoint
                        | undefined
                      return pt?.fullTime ?? ""
                    }}
                    formatter={(value, _name, item) => {
                      const pt = item.payload as MetricPoint | undefined
                      return (
                        <div className="flex flex-1 items-center justify-between gap-4 leading-none">
                          <span className="text-muted-foreground">Memory</span>
                          <span className="font-mono font-medium text-foreground tabular-nums">
                            {value}%{pt ? ` (${pt.memoryLabel})` : ""}
                          </span>
                        </div>
                      )
                    }}
                  />
                }
              />
              <Area
                type="monotone"
                dataKey="memory"
                stroke="var(--color-memory)"
                fill={`url(#${memGradId})`}
                strokeWidth={1.75}
                isAnimationActive={false}
              />
            </AreaChart>
          </ChartContainer>
        </CardContent>
      </Card>

      {/* 3. Network */}
      <Card>
        <CardHeader>
          <CardTitle className="inline-flex items-center gap-2">
            <NetworkIcon className="size-3.5 text-muted-foreground" />
            Network
          </CardTitle>
          <CardAction>
            <span className="font-mono text-xs text-muted-foreground tabular-nums">
              {latest
                ? `↓ ${formatRate(latest.rx)} · ↑ ${formatRate(latest.tx)}`
                : "—"}
            </span>
          </CardAction>
        </CardHeader>
        <CardContent>
          <ChartContainer config={NETWORK_CONFIG} className="h-48 w-full">
            <AreaChart
              data={data}
              margin={{ top: 6, right: 8, left: 0, bottom: 0 }}
            >
              <defs>
                <linearGradient id={rxGradId} x1="0" y1="0" x2="0" y2="1">
                  <stop
                    offset="5%"
                    stopColor="var(--color-rx)"
                    stopOpacity={0.3}
                  />
                  <stop
                    offset="95%"
                    stopColor="var(--color-rx)"
                    stopOpacity={0.02}
                  />
                </linearGradient>
                <linearGradient id={txGradId} x1="0" y1="0" x2="0" y2="1">
                  <stop
                    offset="5%"
                    stopColor="var(--color-tx)"
                    stopOpacity={0.3}
                  />
                  <stop
                    offset="95%"
                    stopColor="var(--color-tx)"
                    stopOpacity={0.02}
                  />
                </linearGradient>
              </defs>
              <CartesianGrid vertical={false} />
              <XAxis
                dataKey="time"
                tickLine={false}
                axisLine={false}
                tickMargin={8}
                minTickGap={32}
              />
              <YAxis
                tickLine={false}
                axisLine={false}
                tickMargin={6}
                width={42}
                tickFormatter={(v) => formatAxisRate(Number(v))}
              />
              <ChartTooltip
                cursor={false}
                content={
                  <ChartTooltipContent
                    indicator="dot"
                    labelFormatter={(_, payload) => {
                      const pt = payload?.[0]?.payload as
                        | MetricPoint
                        | undefined
                      return pt?.fullTime ?? ""
                    }}
                    formatter={(value, name) => (
                      <div className="flex flex-1 items-center justify-between gap-4 leading-none">
                        <span className="text-muted-foreground">
                          {name === "rx" ? "Inbound (RX)" : "Outbound (TX)"}
                        </span>
                        <span className="font-mono font-medium text-foreground tabular-nums">
                          {formatRate(Number(value))}
                        </span>
                      </div>
                    )}
                  />
                }
              />
              <Area
                type="monotone"
                dataKey="rx"
                stroke="var(--color-rx)"
                fill={`url(#${rxGradId})`}
                strokeWidth={1.75}
                isAnimationActive={false}
              />
              <Area
                type="monotone"
                dataKey="tx"
                stroke="var(--color-tx)"
                fill={`url(#${txGradId})`}
                strokeWidth={1.75}
                isAnimationActive={false}
              />
              <ChartLegend content={<ChartLegendContent />} />
            </AreaChart>
          </ChartContainer>
        </CardContent>
      </Card>

      {/* 4. Load Average */}
      <Card>
        <CardHeader>
          <CardTitle className="inline-flex items-center gap-2">
            <GaugeIcon className="size-3.5 text-muted-foreground" />
            Load Average
          </CardTitle>
          <CardAction>
            <span className="font-mono text-xs text-muted-foreground tabular-nums">
              {latest
                ? `${latest.load1.toFixed(2)} / ${latest.load5.toFixed(2)} / ${latest.load15.toFixed(2)}`
                : "—"}
            </span>
          </CardAction>
        </CardHeader>
        <CardContent>
          <ChartContainer config={LOAD_CONFIG} className="h-48 w-full">
            <LineChart
              data={data}
              margin={{ top: 6, right: 8, left: 0, bottom: 0 }}
            >
              <CartesianGrid vertical={false} />
              <XAxis
                dataKey="time"
                tickLine={false}
                axisLine={false}
                tickMargin={8}
                minTickGap={32}
              />
              <YAxis
                tickLine={false}
                axisLine={false}
                tickMargin={6}
                width={38}
                allowDecimals
              />
              <ChartTooltip
                cursor={false}
                content={
                  <ChartTooltipContent
                    indicator="dot"
                    labelFormatter={(_, payload) => {
                      const pt = payload?.[0]?.payload as
                        | MetricPoint
                        | undefined
                      return pt?.fullTime ?? ""
                    }}
                  />
                }
              />
              <Line
                type="monotone"
                dataKey="load1"
                stroke="var(--color-load1)"
                strokeWidth={1.75}
                dot={false}
                isAnimationActive={false}
              />
              <Line
                type="monotone"
                dataKey="load5"
                stroke="var(--color-load5)"
                strokeWidth={1.5}
                dot={false}
                isAnimationActive={false}
              />
              <Line
                type="monotone"
                dataKey="load15"
                stroke="var(--color-load15)"
                strokeWidth={1.25}
                strokeDasharray="3 3"
                dot={false}
                isAnimationActive={false}
              />
              <ChartLegend content={<ChartLegendContent />} />
            </LineChart>
          </ChartContainer>
        </CardContent>
      </Card>

      {/* 5. Disk */}
      <Card>
        <CardHeader className="min-h-8 items-center">
          <CardTitle className="inline-flex items-center gap-2">
            <HardDriveIcon className="size-3.5 text-muted-foreground" />
            Disk
          </CardTitle>
          <CardAction className="row-span-1 self-center">
            <span className="font-mono text-xs font-medium tabular-nums">
              {latest
                ? `${latest.disk.toFixed(1)}% · ${latest.diskLabel}`
                : "—"}
            </span>
          </CardAction>
        </CardHeader>
        <CardContent>
          <ChartContainer config={DISK_CONFIG} className="h-44 w-full">
            <AreaChart
              data={data}
              margin={{ top: 6, right: 8, left: 0, bottom: 0 }}
            >
              <defs>
                <linearGradient id={diskGradId} x1="0" y1="0" x2="0" y2="1">
                  <stop
                    offset="5%"
                    stopColor="var(--color-disk)"
                    stopOpacity={0.35}
                  />
                  <stop
                    offset="95%"
                    stopColor="var(--color-disk)"
                    stopOpacity={0.02}
                  />
                </linearGradient>
              </defs>
              <CartesianGrid vertical={false} />
              <XAxis
                dataKey="time"
                tickLine={false}
                axisLine={false}
                tickMargin={8}
                minTickGap={32}
              />
              <YAxis
                domain={[0, 100]}
                tickLine={false}
                axisLine={false}
                tickMargin={6}
                width={38}
                tickFormatter={(v) => `${v}%`}
              />
              <ChartTooltip
                cursor={false}
                content={
                  <ChartTooltipContent
                    indicator="dot"
                    labelFormatter={(_, payload) => {
                      const pt = payload?.[0]?.payload as
                        | MetricPoint
                        | undefined
                      return pt?.fullTime ?? ""
                    }}
                    formatter={(value, _name, item) => {
                      const pt = item.payload as MetricPoint | undefined
                      return (
                        <div className="flex flex-1 items-center justify-between gap-4 leading-none">
                          <span className="text-muted-foreground">Disk</span>
                          <span className="font-mono font-medium text-foreground tabular-nums">
                            {value}%{pt ? ` (${pt.diskLabel})` : ""}
                          </span>
                        </div>
                      )
                    }}
                  />
                }
              />
              <Area
                type="monotone"
                dataKey="disk"
                stroke="var(--color-disk)"
                fill={`url(#${diskGradId})`}
                strokeWidth={1.75}
                isAnimationActive={false}
              />
            </AreaChart>
          </ChartContainer>
        </CardContent>
      </Card>

      {/* 6. Temperature */}
      <Card>
        <CardHeader className="items-center">
          <CardTitle className="inline-flex items-center gap-2">
            <ThermometerIcon className="size-3.5 text-muted-foreground" />
            Temperature
          </CardTitle>
          <CardAction className="row-span-1 flex items-center gap-1.5 self-center">
            <span className="font-mono text-xs font-medium tabular-nums">
              {latest?.temp !== null && latest?.temp !== undefined
                ? `${latest.temp.toFixed(1)} °C`
                : "N/A"}
            </span>
            {latestSensors.length > 0 && (
              <Popover>
                <Tooltip>
                  <TooltipTrigger
                    render={
                      <PopoverTrigger
                        render={
                          <Button
                            type="button"
                            size="sm"
                            variant="ghost"
                            aria-label={`View ${latestSensors.length} thermal sensor${latestSensors.length === 1 ? "" : "s"}`}
                            className="text-muted-foreground hover:text-foreground"
                          />
                        }
                      >
                        <ListIcon data-icon="inline-start" aria-hidden="true" />
                        <span className="tabular-nums">
                          {latestSensors.length}
                        </span>
                      </PopoverTrigger>
                    }
                  />
                  <TooltipContent>
                    View {latestSensors.length} thermal sensor
                    {latestSensors.length === 1 ? "" : "s"}
                  </TooltipContent>
                </Tooltip>
                <PopoverContent align="end" className="w-72 gap-2.5 p-3">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-medium">Thermal sensors</span>
                    <Badge variant="secondary" className="tabular-nums">
                      {latestSensors.length}
                    </Badge>
                  </div>
                  <ScrollArea className="max-h-60">
                    <div className="flex flex-col divide-y pr-3 text-xs">
                      {latestSensors.map((sensor) => {
                        const isHigh =
                          (sensor.critical_celsius != null &&
                            sensor.temperature_celsius >=
                              sensor.critical_celsius - 10) ||
                          sensor.temperature_celsius >= 80
                        return (
                          <div
                            key={sensor.label}
                            className="flex items-center justify-between gap-3 py-1.5 first:pt-0 last:pb-0"
                          >
                            <span
                              className="truncate text-muted-foreground"
                              title={sensor.label}
                            >
                              {sensor.label}
                            </span>
                            <span
                              className={cn(
                                "shrink-0 font-mono font-medium tabular-nums",
                                isHigh ? "text-destructive" : "text-foreground"
                              )}
                            >
                              {sensor.temperature_celsius.toFixed(1)}°C
                            </span>
                          </div>
                        )
                      })}
                    </div>
                  </ScrollArea>
                </PopoverContent>
              </Popover>
            )}
          </CardAction>
        </CardHeader>
        <CardContent>
          {hasTempData ? (
            <ChartContainer config={TEMP_CONFIG} className="h-44 w-full">
              <AreaChart
                data={data}
                margin={{ top: 6, right: 8, left: 0, bottom: 0 }}
              >
                <defs>
                  <linearGradient id={tempGradId} x1="0" y1="0" x2="0" y2="1">
                    <stop
                      offset="5%"
                      stopColor="var(--color-temp)"
                      stopOpacity={0.35}
                    />
                    <stop
                      offset="95%"
                      stopColor="var(--color-temp)"
                      stopOpacity={0.02}
                    />
                  </linearGradient>
                </defs>
                <CartesianGrid vertical={false} />
                <XAxis
                  dataKey="time"
                  tickLine={false}
                  axisLine={false}
                  tickMargin={8}
                  minTickGap={32}
                />
                <YAxis
                  domain={[0, "auto"]}
                  tickLine={false}
                  axisLine={false}
                  tickMargin={6}
                  width={42}
                  tickFormatter={(v) => `${v}°C`}
                />
                <ChartTooltip
                  cursor={false}
                  content={
                    <ChartTooltipContent
                      indicator="dot"
                      labelFormatter={(_, payload) => {
                        const pt = payload?.[0]?.payload as
                          | MetricPoint
                          | undefined
                        return pt?.fullTime ?? ""
                      }}
                      formatter={(value) => (
                        <div className="flex flex-1 items-center justify-between gap-4 leading-none">
                          <span className="text-muted-foreground">
                            Max Temp
                          </span>
                          <span className="font-mono font-medium text-foreground tabular-nums">
                            {value} °C
                          </span>
                        </div>
                      )}
                    />
                  }
                />
                <Area
                  type="monotone"
                  dataKey="temp"
                  stroke="var(--color-temp)"
                  fill={`url(#${tempGradId})`}
                  strokeWidth={1.75}
                  connectNulls
                  isAnimationActive={false}
                />
              </AreaChart>
            </ChartContainer>
          ) : (
            <div className="flex h-44 items-center justify-center text-xs text-muted-foreground">
              No thermal sensors reported by this host
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
