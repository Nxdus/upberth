"use client"

import * as React from "react"
import { FanIcon, RefreshCwIcon, RotateCcwIcon } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Slider } from "@/components/ui/slider"
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"
import { toast } from "@/components/ui/toast"
import type { FanControlMode, FanControlResponse, FanSensor } from "@/lib/api-types"

export function NodeFanControlCard({
  nodeId,
  isOnline,
}: {
  nodeId: string
  isOnline: boolean
}) {
  const [data, setData] = React.useState<FanControlResponse | null>(null)
  const [loading, setLoading] = React.useState(false)
  const [busyId, setBusyId] = React.useState<string | null>(null)
  const [error, setError] = React.useState<string | null>(null)
  const [draftDuty, setDraftDuty] = React.useState<Record<string, number>>({})

  const fetchStatus = React.useCallback(async () => {
    if (!isOnline) return
    setLoading(true)
    setError(null)
    try {
      const res = await fetch(`/api/upberth/nodes/${nodeId}/fans`, {
        cache: "no-store",
      })
      const payload = (await res.json().catch(() => null)) as
        | FanControlResponse
        | { error?: string }
        | null
      if (!res.ok || !payload || !("fans" in payload)) {
        setError(
          (payload && "error" in payload && payload.error) ||
            `Failed to load fan sensors (${res.status})`
        )
        return
      }
      setData(payload)
      setDraftDuty((prev) => {
        const next = { ...prev }
        for (const fan of payload.fans) {
          if (fan.duty_percent != null) {
            next[fan.id] = fan.duty_percent
          }
        }
        return next
      })
    } catch {
      setError("Failed to contact control plane")
    } finally {
      setLoading(false)
    }
  }, [nodeId, isOnline])

  React.useEffect(() => {
    const timer = window.setTimeout(() => {
      void fetchStatus()
    }, 0)
    return () => window.clearTimeout(timer)
  }, [fetchStatus])

  async function applyFan(
    fan: FanSensor,
    mode: FanControlMode,
    dutyPercent?: number
  ) {
    setBusyId(fan.id)
    setError(null)
    try {
      const res = await fetch(`/api/upberth/nodes/${nodeId}/fans`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          action: "set",
          fan_id: fan.id,
          mode,
          duty_percent: mode === "manual" ? (dutyPercent ?? 50) : undefined,
        }),
      })
      const payload = (await res.json().catch(() => null)) as
        | FanControlResponse
        | { error?: string }
        | null
      if (!res.ok || !payload || !("fans" in payload)) {
        const msg =
          (payload && "error" in payload && payload.error) ||
          `Failed to update fan (${res.status})`
        setError(msg)
        toast.add({ type: "error", title: "Fan update failed", description: msg })
        return
      }
      setData(payload)
      setDraftDuty((prev) => {
        const next = { ...prev }
        for (const item of payload.fans) {
          if (item.duty_percent != null) {
            next[item.id] = item.duty_percent
          }
        }
        return next
      })
      if (!payload.success && payload.error) {
        setError(payload.error)
        toast.add({
          type: "error",
          title: "Fan update failed",
          description: payload.error,
        })
      } else {
        toast.add({
          type: "success",
          title:
            mode === "auto"
              ? `${fan.label} set to Auto`
              : `${fan.label} set to ${dutyPercent ?? 50}%`,
        })
      }
    } catch {
      setError("Failed to send fan control command")
    } finally {
      setBusyId(null)
    }
  }

  async function resetAll() {
    setBusyId("__all__")
    setError(null)
    try {
      const res = await fetch(`/api/upberth/nodes/${nodeId}/fans`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action: "reset_all" }),
      })
      const payload = (await res.json().catch(() => null)) as
        | FanControlResponse
        | { error?: string }
        | null
      if (!res.ok || !payload || !("fans" in payload)) {
        const msg =
          (payload && "error" in payload && payload.error) ||
          `Failed to reset fans (${res.status})`
        setError(msg)
        toast.add({ type: "error", title: "Fan reset failed", description: msg })
        return
      }
      setData(payload)
      setDraftDuty((prev) => {
        const next = { ...prev }
        for (const item of payload.fans) {
          if (item.duty_percent != null) {
            next[item.id] = item.duty_percent
          }
        }
        return next
      })
      if (!payload.success && payload.error) {
        setError(payload.error)
        toast.add({
          type: "error",
          title: "Fan reset failed",
          description: payload.error,
        })
      } else {
        toast.add({
          type: "success",
          title: "All controllable fans restored to Auto",
        })
      }
    } catch {
      setError("Failed to reset fans")
    } finally {
      setBusyId(null)
    }
  }

  const fans = data?.fans ?? []
  const hasControllable = fans.some((f) => f.controllable)

  return (
    <Card>
      <CardHeader className="items-center">
        <CardTitle className="flex items-center gap-2">
          <FanIcon className="size-4 text-muted-foreground" />
          Fan Control
        </CardTitle>
        <CardDescription>
          Linux hwmon PWM &amp; IPMI fan control · 85°C thermal failsafe
        </CardDescription>
        <CardAction className="row-span-1 flex items-center gap-1.5 self-center">
          {hasControllable && (
            <Button
              size="sm"
              variant="outline"
              disabled={!isOnline || busyId !== null}
              onClick={() => void resetAll()}
            >
              <RotateCcwIcon data-icon="inline-start" />
              Reset Auto
            </Button>
          )}
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  size="icon-sm"
                  variant="outline"
                  aria-label="Refresh fan sensors"
                  disabled={!isOnline || loading}
                  onClick={() => void fetchStatus()}
                >
                  <RefreshCwIcon
                    className={loading ? "animate-spin" : undefined}
                  />
                </Button>
              }
            />
            <TooltipContent>Refresh sensors</TooltipContent>
          </Tooltip>
        </CardAction>
      </CardHeader>
      <CardContent className="flex flex-col text-sm">
        {!isOnline ? (
          <p className="text-muted-foreground">
            Node is offline. Fan sensors and PWM controls require a live agent
            connection.
          </p>
        ) : error ? (
          <p className="text-destructive">{error}</p>
        ) : data && !data.supported ? (
          <p className="text-muted-foreground">
            Fan control via Linux hwmon is not supported on this OS.
          </p>
        ) : fans.length === 0 ? (
          <p className="text-muted-foreground">
            {loading
              ? "Scanning hwmon and IPMI fan sensors..."
              : "No hwmon or IPMI fan sensors detected on this node (common on VMs/VPS or without lm-sensors / IPMI drivers)."}
          </p>
        ) : (
          <div className="flex flex-col divide-y">
            {fans.map((fan) => {
              const currentDuty = fan.duty_percent ?? 50
              const duty = draftDuty[fan.id] ?? currentDuty
              const isDirty = duty !== currentDuty
              const isBusy = busyId === fan.id || busyId === "__all__"
              return (
                <div
                  key={fan.id}
                  className="flex flex-col gap-3 py-4 first:pt-0 last:pb-0 lg:grid lg:grid-cols-[minmax(12rem,14rem)_minmax(10rem,1fr)_auto] lg:items-center lg:gap-6"
                >
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex min-w-0 flex-col gap-0.5">
                      <span className="truncate font-medium">{fan.label}</span>
                      <span className="truncate font-mono text-xs text-muted-foreground">
                        {fan.id}
                      </span>
                    </div>
                    {fan.rpm != null && (
                      <span className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
                        {fan.rpm} RPM
                      </span>
                    )}
                  </div>

                  {fan.controllable ? (
                    <>
                      <div className="flex min-w-0 items-center gap-3">
                        <Slider
                          min={0}
                          max={100}
                          step={5}
                          value={[duty]}
                          disabled={isBusy}
                          aria-label={`${fan.label} duty cycle`}
                          onValueChange={(nextValue) => {
                            const next = Array.isArray(nextValue)
                              ? nextValue[0]
                              : nextValue
                            if (typeof next === "number") {
                              setDraftDuty((prev) => ({
                                ...prev,
                                [fan.id]: next,
                              }))
                            }
                          }}
                          className="min-w-28 flex-1"
                        />
                        <span className="w-10 shrink-0 text-right font-mono text-xs tabular-nums">
                          {duty}%
                        </span>
                      </div>

                      <div className="flex flex-wrap items-center gap-2 lg:justify-end">
                        <ToggleGroup
                          variant="outline"
                          size="sm"
                          spacing={0}
                          value={[fan.mode === "manual" ? "manual" : "auto"]}
                          disabled={isBusy}
                          aria-label={`${fan.label} mode`}
                          onValueChange={(values) => {
                            const nextMode = values[0]
                            if (nextMode === "auto" && fan.mode !== "auto") {
                              void applyFan(fan, "auto")
                            } else if (
                              nextMode === "manual" &&
                              fan.mode !== "manual"
                            ) {
                              void applyFan(fan, "manual", duty)
                            }
                          }}
                        >
                          <ToggleGroupItem value="auto">Auto</ToggleGroupItem>
                          <ToggleGroupItem value="manual">Manual</ToggleGroupItem>
                        </ToggleGroup>

                        <Button
                          size="sm"
                          variant={isDirty ? "default" : "outline"}
                          disabled={isBusy || !isDirty}
                          onClick={() => void applyFan(fan, "manual", duty)}
                        >
                          Apply
                        </Button>

                        <Tooltip>
                          <TooltipTrigger
                            render={
                              <Button
                                size="sm"
                                variant="ghost"
                                disabled={isBusy}
                                onClick={() => {
                                  void fetch(
                                    `/api/upberth/nodes/${nodeId}/fan-curves`,
                                    {
                                      method: "PUT",
                                      headers: {
                                        "content-type": "application/json",
                                      },
                                      body: JSON.stringify({
                                        fan_id: fan.id,
                                        enabled: true,
                                        points: [
                                          { temp_c: 40, duty_percent: 30 },
                                          {
                                            temp_c: 60,
                                            duty_percent: Math.max(40, duty),
                                          },
                                          { temp_c: 80, duty_percent: 100 },
                                        ],
                                      }),
                                    }
                                  ).then((r) => {
                                    if (r.ok) {
                                      toast.add({
                                        type: "success",
                                        title: `Saved auto fan curve for ${fan.label}`,
                                      })
                                    } else {
                                      toast.add({
                                        type: "error",
                                        title: "Failed to save fan curve",
                                      })
                                    }
                                  })
                                }}
                              >
                                Curve
                              </Button>
                            }
                          />
                          <TooltipContent>
                            Save curve: 40°C → 30%, 60°C → {Math.max(40, duty)}%,
                            80°C → 100%
                          </TooltipContent>
                        </Tooltip>
                      </div>
                    </>
                  ) : (
                    <div className="lg:col-span-2 lg:text-right">
                      <Badge variant="outline" className="font-normal">
                        Read-only sensor
                      </Badge>
                    </div>
                  )}
                </div>
              )
            })}
          </div>
        )}
      </CardContent>
    </Card>
  )
}
