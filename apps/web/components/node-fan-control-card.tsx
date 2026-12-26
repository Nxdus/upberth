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
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <FanIcon className="size-4 text-muted-foreground" />
          Fan Control
        </CardTitle>
        <CardDescription>
          Linux hwmon PWM &amp; IPMI fan control with automatic 85°C thermal
          failsafe
        </CardDescription>
        <CardAction className="flex items-center gap-1.5">
          {hasControllable && (
            <Button
              size="xs"
              variant="outline"
              disabled={!isOnline || busyId !== null}
              onClick={() => void resetAll()}
            >
              <RotateCcwIcon data-icon="inline-start" />
              Reset Auto
            </Button>
          )}
          <Button
            size="xs"
            variant="outline"
            disabled={!isOnline || loading}
            onClick={() => void fetchStatus()}
          >
            <RefreshCwIcon
              data-icon="inline-start"
              className={loading ? "animate-spin" : undefined}
            />
            Refresh
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="flex flex-col gap-3 text-xs">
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
              const duty = draftDuty[fan.id] ?? fan.duty_percent ?? 50
              const isBusy = busyId === fan.id || busyId === "__all__"
              return (
                <div
                  key={fan.id}
                  className="flex flex-col gap-2 py-3 first:pt-0 last:pb-0"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span className="font-medium">{fan.label}</span>
                      <span className="font-mono text-xs text-muted-foreground">
                        {fan.id}
                      </span>
                    </div>
                    <div className="flex items-center gap-2">
                      {fan.rpm != null && (
                        <span className="font-mono tabular-nums text-muted-foreground">
                          {fan.rpm} RPM
                        </span>
                      )}
                      {fan.duty_percent != null && (
                        <span className="font-mono tabular-nums text-muted-foreground">
                          {fan.duty_percent}%
                        </span>
                      )}
                      <Badge
                        variant={fan.mode === "manual" ? "default" : "outline"}
                      >
                        {fan.mode === "manual" ? "Manual" : "Auto"}
                      </Badge>
                    </div>
                  </div>

                  {fan.controllable ? (
                    <div className="flex flex-wrap items-center gap-2">
                      <input
                        type="range"
                        min={0}
                        max={100}
                        step={5}
                        value={duty}
                        disabled={isBusy}
                        onChange={(e) =>
                          setDraftDuty((prev) => ({
                            ...prev,
                            [fan.id]: Number(e.target.value),
                          }))
                        }
                        className="h-1.5 min-w-32 flex-1 cursor-pointer accent-primary"
                      />
                      <span className="w-9 text-right font-mono tabular-nums">
                        {duty}%
                      </span>
                      <Button
                        size="xs"
                        variant="default"
                        disabled={isBusy}
                        onClick={() => void applyFan(fan, "manual", duty)}
                      >
                        Set
                      </Button>
                      <Button
                        size="xs"
                        variant="outline"
                        disabled={isBusy || fan.mode === "auto"}
                        onClick={() => void applyFan(fan, "auto")}
                      >
                        Auto
                      </Button>
                      <Button
                        size="xs"
                        variant="ghost"
                        disabled={isBusy}
                        onClick={() => {
                          void fetch(`/api/upberth/nodes/${nodeId}/fan-curves`, {
                            method: "PUT",
                            headers: { "content-type": "application/json" },
                            body: JSON.stringify({
                              fan_id: fan.id,
                              enabled: true,
                              points: [
                                { temp_c: 40, duty_percent: 30 },
                                { temp_c: 60, duty_percent: Math.max(40, duty) },
                                { temp_c: 80, duty_percent: 100 },
                              ],
                            }),
                          }).then((r) => {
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
                    </div>
                  ) : (
                    <p className="text-xs text-muted-foreground">
                      Read-only tachometer sensor
                    </p>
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
