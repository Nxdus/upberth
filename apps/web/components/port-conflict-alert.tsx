"use client"

import * as React from "react"
import { AlertTriangleIcon, ShieldAlertIcon, WifiOffIcon } from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import {
  PORT_SOURCE_LABELS,
  PORT_STATE_LABELS,
  type NodePortConflict,
} from "@/lib/ports"

export function PortConflictAlert({
  conflicts,
  scanWarning,
  canOverride = false,
  forceOverride = false,
  overrideReason = "",
  onForceOverrideChange,
  onOverrideReasonChange,
  onPickPort,
  title = "Port conflict detected",
}: {
  conflicts: NodePortConflict[]
  scanWarning?: string | null
  canOverride?: boolean
  forceOverride?: boolean
  overrideReason?: string
  onForceOverrideChange?: (checked: boolean) => void
  onOverrideReasonChange?: (reason: string) => void
  onPickPort?: (port: number, conflict: NodePortConflict) => void
  title?: string
}) {
  if (!conflicts.length && !scanWarning) return null

  return (
    <div className="flex flex-col gap-2">
      {scanWarning && (
        <Alert className="border-amber-500/40 bg-amber-500/5">
          <WifiOffIcon className="size-4 text-amber-600 dark:text-amber-400" />
          <AlertTitle className="text-amber-700 dark:text-amber-300">
            Partial port visibility
          </AlertTitle>
          <AlertDescription className="text-xs">{scanWarning}</AlertDescription>
        </Alert>
      )}

      {conflicts.length > 0 && (
        <Alert variant="destructive">
          <AlertTriangleIcon className="size-4" />
          <AlertTitle>{title}</AlertTitle>
          <AlertDescription className="flex flex-col gap-2.5 text-xs">
            <ul className="flex flex-col gap-2">
              {conflicts.map((conflict, idx) => (
                <li
                  key={`${conflict.port}-${conflict.protocol}-${conflict.host_ip}-${idx}`}
                  className="flex flex-col gap-1.5"
                >
                  <div>
                    <code className="rounded bg-destructive/10 px-1.5 py-0.5 font-mono text-[11px] font-medium">
                      {conflict.host_ip}:{conflict.port}/
                      {conflict.protocol.toUpperCase()}
                    </code>{" "}
                    is used by{" "}
                    <span className="font-medium">
                      {conflict.existing_owner}
                    </span>{" "}
                    (
                    {PORT_SOURCE_LABELS[conflict.existing_source] ??
                      conflict.existing_source}
                    ,{" "}
                    {PORT_STATE_LABELS[conflict.existing_state] ??
                      conflict.existing_state}
                    )
                  </div>

                  {onPickPort && conflict.suggested_ports.length > 0 && (
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-[11px] text-muted-foreground">
                        Use free port:
                      </span>
                      {conflict.suggested_ports.map((p) => (
                        <Button
                          key={p}
                          type="button"
                          size="xs"
                          variant="outline"
                          className="h-6 bg-background px-2 font-mono text-[11px] text-foreground tabular-nums"
                          onClick={() => onPickPort(p, conflict)}
                        >
                          :{p}
                        </Button>
                      ))}
                    </div>
                  )}
                </li>
              ))}
            </ul>

            {canOverride && onForceOverrideChange && (
              <div className="flex flex-col gap-2 pt-1 text-foreground">
                <Label
                  htmlFor="force-override-port-conflict"
                  className="flex cursor-pointer items-center gap-2 text-xs leading-snug font-medium"
                >
                  <Checkbox
                    id="force-override-port-conflict"
                    checked={forceOverride}
                    onCheckedChange={(checked) =>
                      onForceOverrideChange(Boolean(checked))
                    }
                  />
                  <ShieldAlertIcon className="size-3.5 shrink-0 text-destructive" />
                  <span>
                    Force override{" "}
                    <span className="font-normal text-muted-foreground">
                      (admin/owner · audited)
                    </span>
                  </span>
                </Label>
                {forceOverride && onOverrideReasonChange && (
                  <Input
                    value={overrideReason}
                    onChange={(e) => onOverrideReasonChange(e.target.value)}
                    placeholder="Reason for overriding this port conflict (min 3 chars)"
                    className="h-8 bg-background text-xs"
                  />
                )}
              </div>
            )}
          </AlertDescription>
        </Alert>
      )}
    </div>
  )
}
