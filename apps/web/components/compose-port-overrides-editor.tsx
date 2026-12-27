"use client"

import * as React from "react"
import {
  ArrowRightIcon,
  RotateCcwIcon,
  SparklesIcon,
} from "lucide-react"

import { PortConflictAlert } from "@/components/port-conflict-alert"
import { StatusIndicator } from "@/components/status-indicator"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import type {
  ComposePortOverride,
  NodePortConflict,
  ParsedComposePort,
} from "@/lib/ports"
import { cn } from "@/lib/utils"

function overrideKey(p: {
  service: string
  container_port: number
  protocol: string
  host_ip?: string | null
}) {
  return `${p.service}:${p.container_port}/${p.protocol}@${p.host_ip ?? "0.0.0.0"}`
}

export function ComposePortOverridesEditor({
  ports,
  overrides,
  conflicts,
  scanWarning,
  parseError,
  canOverride,
  forceOverride,
  overrideReason,
  onForceOverrideChange,
  onOverrideReasonChange,
  onOverridesChange,
  disabled = false,
}: {
  ports: ParsedComposePort[]
  overrides: ComposePortOverride[]
  conflicts: NodePortConflict[]
  scanWarning?: string | null
  parseError?: string | null
  canOverride?: boolean
  forceOverride?: boolean
  overrideReason?: string
  onForceOverrideChange?: (checked: boolean) => void
  onOverrideReasonChange?: (reason: string) => void
  onOverridesChange: (next: ComposePortOverride[]) => void
  disabled?: boolean
}) {
  const overrideMap = React.useMemo(() => {
    const map = new Map<string, ComposePortOverride>()
    for (const ov of overrides) {
      map.set(overrideKey(ov), ov)
    }
    return map
  }, [overrides])

  function setHostPort(p: ParsedComposePort, hostPort: number | null) {
    const key = overrideKey(p)
    const next = overrides.filter((ov) => overrideKey(ov) !== key)
    if (
      hostPort !== null &&
      Number.isInteger(hostPort) &&
      hostPort >= 1 &&
      hostPort <= 65535 &&
      hostPort !== p.host_port
    ) {
      next.push({
        service: p.service,
        host_ip: p.host_ip ?? null,
        container_port: p.container_port,
        protocol: p.protocol,
        host_port: hostPort,
      })
    }
    onOverridesChange(next)
  }

  if (parseError && ports.length === 0) {
    return (
      <div className="rounded-md border border-dashed px-3 py-2.5 text-xs text-muted-foreground">
        Could not parse Compose ports: {parseError}
      </div>
    )
  }

  if (ports.length === 0) {
    return null
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="overflow-x-auto rounded-md border">
        <Table>
          <TableHeader className="bg-muted/30">
            <TableRow className="hover:bg-transparent">
              <TableHead>Service</TableHead>
              <TableHead>Host Binding</TableHead>
              <TableHead className="w-[120px]">Container</TableHead>
              <TableHead className="w-[120px] text-right">Status</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {ports.map((p) => {
              const key = overrideKey(p)
              const ov = overrideMap.get(key)
              const currentValue =
                ov?.host_port ?? p.effective_host_port ?? p.host_port ?? ""
              const conflict = conflicts.find(
                (c) =>
                  c.port === Number(currentValue) && c.protocol === p.protocol
              )
              return (
                <TableRow
                  key={`${key}-${p.raw_spec}`}
                  className={cn(
                    conflict && "bg-destructive/5 hover:bg-destructive/10"
                  )}
                >
                  <TableCell className="py-2.5">
                    <div className="flex flex-col gap-0.5">
                      <span className="font-mono text-xs font-semibold">
                        {p.service}
                      </span>
                      <span className="font-mono text-[11px] text-muted-foreground">
                        {p.host_ip ?? "0.0.0.0"}
                        {p.env_var_name
                          ? ` · $${p.env_var_name}${p.unresolved_env ? " (unset)" : ""}`
                          : ""}
                      </span>
                    </div>
                  </TableCell>
                  <TableCell className="py-2.5">
                    {p.is_range ? (
                      <div className="flex items-center gap-1.5 font-mono text-xs">
                        <span>
                          {p.host_port}–{p.range_end_host_port}
                        </span>
                        <Badge variant="outline" className="text-[10px]">
                          range
                        </Badge>
                      </div>
                    ) : (
                      <div className="flex items-center gap-1.5">
                        <Input
                          type="number"
                          min={1}
                          max={65535}
                          disabled={disabled}
                          value={currentValue}
                          onChange={(e) => {
                            const raw = e.target.value.trim()
                            if (!raw) {
                              setHostPort(p, null)
                              return
                            }
                            const num = Number(raw)
                            if (
                              Number.isInteger(num) &&
                              num >= 1 &&
                              num <= 65535
                            ) {
                              setHostPort(p, num)
                            }
                          }}
                          className="h-8 w-24 font-mono text-xs tabular-nums"
                        />
                        {ov && (
                          <Button
                            type="button"
                            size="icon-xs"
                            variant="ghost"
                            disabled={disabled}
                            title="Reset to YAML default"
                            onClick={() => setHostPort(p, null)}
                          >
                            <RotateCcwIcon className="size-3" />
                          </Button>
                        )}
                        {conflict && conflict.suggested_ports.length > 0 && (
                          <Button
                            type="button"
                            size="xs"
                            variant="outline"
                            disabled={disabled}
                            className="h-7 gap-1 px-2 font-mono text-[11px] hover:border-status-success/50 hover:bg-status-success/10 hover:text-status-success"
                            onClick={() =>
                              setHostPort(p, conflict.suggested_ports[0])
                            }
                          >
                            <SparklesIcon className="size-3" />:
                            {conflict.suggested_ports[0]}
                          </Button>
                        )}
                      </div>
                    )}
                  </TableCell>
                  <TableCell className="py-2.5 font-mono text-xs text-muted-foreground tabular-nums">
                    <span className="inline-flex items-center gap-1">
                      <ArrowRightIcon className="size-3 opacity-50" />:
                      {p.container_port}
                      <span className="text-[10px] uppercase opacity-70">
                        /{p.protocol}
                      </span>
                    </span>
                  </TableCell>
                  <TableCell className="py-2.5 text-right">
                    <div className="inline-flex justify-end">
                      <StatusIndicator
                        status={
                          conflict ? "error" : ov ? "warning" : "active"
                        }
                        label={
                          conflict
                            ? "Conflict"
                            : ov
                              ? "Overridden"
                              : "Available"
                        }
                      />
                    </div>
                  </TableCell>
                </TableRow>
              )
            })}
          </TableBody>
        </Table>
      </div>

      <PortConflictAlert
        conflicts={conflicts}
        scanWarning={scanWarning}
        canOverride={canOverride}
        forceOverride={forceOverride}
        overrideReason={overrideReason}
        onForceOverrideChange={onForceOverrideChange}
        onOverrideReasonChange={onOverrideReasonChange}
        onPickPort={(suggestedPort, conflict) => {
          const match = ports.find(
            (p) =>
              (p.effective_host_port ?? p.host_port) === conflict.port &&
              p.protocol === conflict.protocol
          )
          if (match) setHostPort(match, suggestedPort)
        }}
      />
    </div>
  )
}
