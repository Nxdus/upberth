"use client"

import * as React from "react"
import {
  CalendarClockIcon,
  ChevronDownIcon,
  ChevronUpIcon,
  ClockIcon,
  CopyIcon,
  HardDriveIcon,
  PlayIcon,
  SaveIcon,
  TerminalIcon,
  Trash2Icon,
} from "lucide-react"

import { StatusIndicator } from "@/components/status-indicator"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Progress } from "@/components/ui/progress"
import { ScrollArea } from "@/components/ui/scroll-area"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import { toast } from "@/components/ui/toast"
import type {
  DockerCleanupPolicyRecord,
  DockerPruneResponse,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

const CRON_PRESETS = [
  { value: "0 * * * *", label: "Every hour (UTC)" },
  { value: "0 */6 * * *", label: "Every 6 hours (UTC)" },
  { value: "0 3 * * *", label: "Daily at 03:00 UTC" },
  { value: "0 3 * * 0", label: "Weekly · Sun 03:00 UTC" },
] as const

const PRESET_VALUES = new Set<string>(CRON_PRESETS.map((p) => p.value))

function formatGiB(bytes: number): string {
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GiB`
}

function formatTime(iso: string | null): string {
  if (!iso) return "Never"
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return "—"
  return d.toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  })
}

function parseDockerPruneOutput(text: string): {
  sections: Array<{ label: string; count: number }>
  reclaimed: string | null
} {
  const lines = text.replace(/\r\n/g, "\n").split("\n")
  const counts = new Map<string, number>()
  const sectionMatchers: Array<[RegExp, string]> = [
    [/^Deleted Containers:/i, "Containers"],
    [/^Deleted Networks:/i, "Networks"],
    [/^Deleted Volumes:/i, "Volumes"],
    [/^Deleted Images:/i, "Images"],
    [/^Deleted build cache objects:/i, "Build cache"],
  ]

  let currentSection: string | null = null
  let reclaimed: string | null = null

  for (const raw of lines) {
    const line = raw.trim()
    if (!line) {
      currentSection = null
      continue
    }
    const reclaimedMatch = line.match(/^(?:Total\s+)?(?:Total\s+)?reclaimed space:\s*(.+)$/i)
    if (reclaimedMatch?.[1]) {
      reclaimed = reclaimedMatch[1].trim()
      currentSection = null
      continue
    }
    const matched = sectionMatchers.find(([re]) => re.test(line))
    if (matched) {
      currentSection = matched[1]
      if (!counts.has(currentSection)) counts.set(currentSection, 0)
      continue
    }
    if (currentSection) {
      // Count deleted items (skip untagged duplicates when counting images)
      if (currentSection === "Images" && /^untagged:/i.test(line)) {
        continue
      }
      counts.set(currentSection, (counts.get(currentSection) ?? 0) + 1)
    }
  }

  const sections = Array.from(counts.entries())
    .filter(([, count]) => count > 0)
    .map(([label, count]) => ({ label, count }))

  return { sections, reclaimed }
}

export function NodeCleanupPanel({ node }: { node: NodeSnapshot }) {
  const [policy, setPolicy] = React.useState<DockerCleanupPolicyRecord | null>(
    null
  )

  // Schedule form state
  const [enabled, setEnabled] = React.useState(false)
  const [scheduleCron, setScheduleCron] = React.useState("0 3 * * *")
  const [thresholdPct, setThresholdPct] = React.useState("80")
  const [schedBuildCache, setSchedBuildCache] = React.useState(true)
  const [schedVolumes, setSchedVolumes] = React.useState(false)
  const [savingPolicy, setSavingPolicy] = React.useState(false)

  // Manual run modal state
  const [manualOpen, setManualOpen] = React.useState(false)
  const [manualBuildCache, setManualBuildCache] = React.useState(true)
  const [manualVolumes, setManualVolumes] = React.useState(false)
  const [pruning, setPruning] = React.useState(false)
  const [lastManualResult, setLastManualResult] =
    React.useState<DockerPruneResponse | null>(null)
  const [showRawOutput, setShowRawOutput] = React.useState(false)

  const loadPolicy = React.useCallback(async () => {
    const res = await fetch(`/api/upberth/nodes/${node.node_id}/cleanup-policy`, {
      cache: "no-store",
    })
    if (!res.ok) return
    const p = (await res.json()) as DockerCleanupPolicyRecord
    setPolicy(p)
    setEnabled(p.enabled)
    setScheduleCron(p.schedule_cron)
    setThresholdPct(String(p.threshold_percent))
    setSchedBuildCache(p.include_build_cache)
    setSchedVolumes(p.prune_volumes)
  }, [node.node_id])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      if (active) await loadPolicy()
    })()
    return () => {
      active = false
    }
  }, [loadPolicy])

  async function handleSavePolicy(e: React.FormEvent) {
    e.preventDefault()
    setSavingPolicy(true)
    try {
      const parsedThreshold = Number.parseInt(thresholdPct, 10)
      const threshold_percent = Number.isNaN(parsedThreshold)
        ? 80
        : Math.max(0, Math.min(99, parsedThreshold))

      const res = await fetch(
        `/api/upberth/nodes/${node.node_id}/cleanup-policy`,
        {
          method: "PUT",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            enabled,
            schedule_cron: scheduleCron.trim(),
            threshold_percent,
            include_build_cache: schedBuildCache,
            prune_volumes: schedVolumes,
          }),
        }
      )
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to save cleanup schedule",
          description: (data as { error?: string }).error,
        })
        return
      }
      const saved = data as DockerCleanupPolicyRecord
      setPolicy(saved)
      setThresholdPct(String(saved.threshold_percent))
      toast.add({
        type: "success",
        title: saved.enabled
          ? "Cleanup schedule saved"
          : "Scheduled cleanup disabled",
        description: saved.enabled ? saved.schedule_cron : undefined,
      })
    } finally {
      setSavingPolicy(false)
    }
  }

  async function executeManualPrune() {
    setManualOpen(false)
    setPruning(true)
    setLastManualResult(null)
    try {
      const res = await fetch(`/api/upberth/nodes/${node.node_id}/prune`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          include_build_cache: manualBuildCache,
          prune_volumes: manualVolumes,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Docker cleanup failed",
          description:
            (data as { error?: string }).error ?? "Failed to reach node",
        })
        return
      }
      const result = data as DockerPruneResponse
      setLastManualResult(result)
      await loadPolicy()
      if (result.success) {
        toast.add({
          type: "success",
          title: "Docker cleanup completed",
          description: node.node_name,
        })
      } else {
        toast.add({
          type: "error",
          title: "Docker cleanup returned an error",
          description: result.error ?? undefined,
        })
      }
    } finally {
      setPruning(false)
    }
  }

  function copyOutput(text: string) {
    void navigator.clipboard.writeText(text)
    toast.add({ type: "success", title: "Cleanup output copied" })
  }

  const isOnline = node.status === "online"
  const metrics = node.metrics
  const diskPct =
    metrics && metrics.disk_total_bytes > 0
      ? Math.min(100, (metrics.disk_used_bytes / metrics.disk_total_bytes) * 100)
      : null

  const presetValue = PRESET_VALUES.has(scheduleCron.trim())
    ? scheduleCron.trim()
    : "custom"

  const outputText = lastManualResult
    ? lastManualResult.error || lastManualResult.output || "Nothing to reclaim."
    : (policy?.last_run_output ?? null)
  const outputStatus = lastManualResult
    ? lastManualResult.success
      ? "succeeded"
      : "failed"
    : (policy?.last_run_status ?? null)
  const outputLines = React.useMemo(
    () => (outputText ? outputText.replace(/\r\n/g, "\n").split("\n") : []),
    [outputText]
  )
  const pruneSummary = React.useMemo(
    () =>
      outputText
        ? parseDockerPruneOutput(outputText)
        : { sections: [], reclaimed: null },
    [outputText]
  )
  const hasStructuredSummary =
    pruneSummary.sections.length > 0 || Boolean(pruneSummary.reclaimed)
  const rawVisible =
    showRawOutput || outputStatus === "failed" || !hasStructuredSummary

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="font-heading text-sm font-medium">Docker Cleanup</h2>
        <Button
          size="sm"
          variant="outline"
          disabled={!isOnline || pruning}
          onClick={() => setManualOpen(true)}
        >
          {pruning ? (
            <Trash2Icon data-icon="inline-start" />
          ) : (
            <PlayIcon data-icon="inline-start" />
          )}
          {pruning ? "Running cleanup..." : "Run Cleanup Now"}
        </Button>
      </div>

      {/* Top 3-column status strip */}
      <section className="grid grid-cols-1 gap-px border bg-border sm:grid-cols-3">
        <div className="flex flex-col justify-between gap-2.5 bg-card p-4">
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span>Disk Usage</span>
            <HardDriveIcon className="size-3.5" />
          </div>
          {diskPct !== null && metrics ? (
            <div className="flex flex-col gap-2">
              <div className="flex items-baseline justify-between gap-2">
                <span className="font-heading text-xl font-semibold tabular-nums">
                  {diskPct.toFixed(1)}%
                </span>
                <span className="truncate font-mono text-xs text-muted-foreground tabular-nums">
                  {formatGiB(metrics.disk_used_bytes)} /{" "}
                  {formatGiB(metrics.disk_total_bytes)}
                </span>
              </div>
              <Progress
                value={Math.round(diskPct)}
                aria-label="Node disk usage"
                className="gap-0"
              />
            </div>
          ) : (
            <span className="font-heading text-xl font-semibold text-muted-foreground">
              N/A
            </span>
          )}
        </div>

        <div className="flex flex-col justify-between gap-2.5 bg-card p-4">
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span>Auto-Cleanup</span>
            <CalendarClockIcon className="size-3.5" />
          </div>
          <div className="flex flex-col gap-1">
            <StatusIndicator
              status={policy?.enabled ? "active" : "offline"}
              label={policy?.enabled ? "Scheduled" : "Disabled"}
            />
            <span className="font-mono text-xs text-muted-foreground tabular-nums">
              {policy
                ? policy.threshold_percent > 0
                  ? `${policy.schedule_cron} · ≥ ${policy.threshold_percent}%`
                  : `${policy.schedule_cron} · always`
                : "—"}
            </span>
          </div>
        </div>

        <div className="flex flex-col justify-between gap-2.5 bg-card p-4">
          <div className="flex items-center justify-between text-xs text-muted-foreground">
            <span>Last Cleanup</span>
            <ClockIcon className="size-3.5" />
          </div>
          <div className="flex flex-col gap-1">
            <StatusIndicator
              status={outputStatus ?? "idle"}
              label={outputStatus ?? "Never run"}
            />
            <span className="font-mono text-xs text-muted-foreground tabular-nums">
              {formatTime(policy?.last_run_at ?? null)}
            </span>
          </div>
        </div>
      </section>

      {/* Scheduled Cleanup */}
      <form onSubmit={handleSavePolicy}>
        <Card>
          <CardHeader>
            <CardTitle>Scheduled Cleanup</CardTitle>
            <CardAction>
              <label className="flex items-center gap-2 text-xs text-muted-foreground">
                <Switch checked={enabled} onCheckedChange={setEnabled} />
                <span>{enabled ? "Enabled" : "Disabled"}</span>
              </label>
            </CardAction>
          </CardHeader>

          <CardContent className="flex flex-col gap-4">
            <FieldGroup>
              <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
                <Field>
                  <FieldLabel>Frequency</FieldLabel>
                  <Select
                    value={presetValue}
                    onValueChange={(v) => {
                      if (v && v !== "custom") {
                        setScheduleCron(v)
                      }
                    }}
                  >
                    <SelectTrigger className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        {CRON_PRESETS.map((p) => (
                          <SelectItem key={p.value} value={p.value}>
                            {p.label}
                          </SelectItem>
                        ))}
                        <SelectItem value="custom">Custom cron</SelectItem>
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </Field>

                <Field>
                  <FieldLabel htmlFor="cleanup-cron">
                    Cron Expression (UTC)
                  </FieldLabel>
                  <Input
                    id="cleanup-cron"
                    required
                    placeholder="0 3 * * *"
                    className="font-mono"
                    value={scheduleCron}
                    onChange={(e) => setScheduleCron(e.target.value)}
                  />
                </Field>

                <Field>
                  <FieldLabel htmlFor="cleanup-threshold">
                    Disk Usage Threshold (%)
                  </FieldLabel>
                  <Input
                    id="cleanup-threshold"
                    type="number"
                    min={0}
                    max={99}
                    required
                    className="font-mono tabular-nums"
                    value={thresholdPct}
                    onChange={(e) => setThresholdPct(e.target.value)}
                  />
                </Field>
              </div>
              <FieldDescription>
                Skip scheduled runs while disk usage stays below the threshold.
                Set 0 to always run on schedule.
              </FieldDescription>
            </FieldGroup>

            <div className="grid grid-cols-1 gap-px border bg-border md:grid-cols-2">
              <label className="flex cursor-pointer items-center justify-between gap-3 bg-card px-3.5 py-2.5 text-xs">
                <div className="flex flex-col gap-0.5">
                  <span className="font-medium">Prune build cache</span>
                  <span className="font-mono text-muted-foreground">
                    docker builder prune -f
                  </span>
                </div>
                <Switch
                  checked={schedBuildCache}
                  onCheckedChange={setSchedBuildCache}
                />
              </label>

              <label className="flex cursor-pointer items-center justify-between gap-3 bg-card px-3.5 py-2.5 text-xs">
                <div className="flex flex-col gap-0.5">
                  <span className="font-medium">Prune unused volumes</span>
                  <span className="text-destructive">
                    Deletes volumes not attached to a running container
                  </span>
                </div>
                <Switch
                  checked={schedVolumes}
                  onCheckedChange={setSchedVolumes}
                />
              </label>
            </div>
          </CardContent>

          <CardFooter className="justify-end">
            <Button type="submit" size="sm" disabled={savingPolicy}>
              <SaveIcon data-icon="inline-start" />
              {savingPolicy ? "Saving…" : "Save Schedule"}
            </Button>
          </CardFooter>
        </Card>
      </form>

      {/* Full-width Cleanup Output Console */}
      {outputText !== null && (
        <div className="flex flex-col border bg-card">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2.5">
            <div className="flex min-w-0 flex-wrap items-center gap-2.5">
              <span className="inline-flex items-center gap-1.5 font-heading text-xs font-medium">
                <TerminalIcon className="size-3.5 text-muted-foreground" />
                Last Output
              </span>
              {outputStatus && <StatusIndicator status={outputStatus} />}
              {policy?.last_run_at && (
                <span className="font-mono text-xs text-muted-foreground tabular-nums">
                  {formatTime(policy.last_run_at)}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5">
              {hasStructuredSummary && outputStatus !== "failed" && (
                <Button
                  size="xs"
                  variant="ghost"
                  onClick={() => setShowRawOutput((v) => !v)}
                >
                  {rawVisible ? (
                    <ChevronUpIcon data-icon="inline-start" />
                  ) : (
                    <ChevronDownIcon data-icon="inline-start" />
                  )}
                  {rawVisible
                    ? "Hide logs"
                    : `Logs (${outputLines.length})`}
                </Button>
              )}
              <Button
                size="xs"
                variant="ghost"
                onClick={() => copyOutput(outputText)}
              >
                <CopyIcon data-icon="inline-start" />
                Copy
              </Button>
            </div>
          </div>

          {hasStructuredSummary && (
            <div className="flex flex-wrap items-center gap-2 border-b bg-muted/20 px-3.5 py-2.5 text-xs">
              {pruneSummary.sections.map((s) => (
                <Badge
                  key={s.label}
                  variant="outline"
                  className="font-mono tabular-nums"
                >
                  {s.label}: {s.count}
                </Badge>
              ))}
              {pruneSummary.reclaimed && (
                <Badge
                  variant="secondary"
                  className="font-mono tabular-nums"
                >
                  Reclaimed {pruneSummary.reclaimed}
                </Badge>
              )}
            </div>
          )}

          {rawVisible && (
            <ScrollArea className="h-64 overflow-hidden bg-background/40">
              <div className="flex flex-col gap-0.5 p-3.5 font-mono text-xs leading-relaxed">
                {outputLines.map((line, idx) => {
                  const isHeading =
                    /^(Deleted\s|Total\s+reclaimed\s+space:|Total:)/i.test(
                      line.trim()
                    )
                  return (
                    <div
                      key={`${idx}-${line}`}
                      className="grid grid-cols-[2.25rem_1fr] gap-2"
                    >
                      <span className="text-right text-muted-foreground/40 tabular-nums select-none">
                        {idx + 1}
                      </span>
                      <span
                        className={cn(
                          "break-all whitespace-pre-wrap",
                          outputStatus === "failed"
                            ? "text-destructive"
                            : isHeading
                              ? "font-medium text-foreground"
                              : "text-muted-foreground"
                        )}
                      >
                        {line || " "}
                      </span>
                    </div>
                  )
                })}
              </div>
            </ScrollArea>
          )}
        </div>
      )}

      <Dialog open={manualOpen} onOpenChange={setManualOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Manual Docker Cleanup</DialogTitle>
            <DialogDescription>
              Prune stopped containers, unused networks, and dangling images on{" "}
              <strong>{node.node_name}</strong>.
            </DialogDescription>
          </DialogHeader>

          <div className="flex flex-col divide-y border text-xs">
            <label className="flex cursor-pointer items-center justify-between gap-3 px-3.5 py-2.5">
              <div className="flex flex-col gap-0.5">
                <span className="font-medium">Include build cache</span>
                <span className="font-mono text-muted-foreground">
                  docker builder prune -f
                </span>
              </div>
              <Switch
                checked={manualBuildCache}
                onCheckedChange={setManualBuildCache}
              />
            </label>

            <label className="flex cursor-pointer items-center justify-between gap-3 px-3.5 py-2.5">
              <div className="flex flex-col gap-0.5">
                <span className="font-medium">Prune unused volumes</span>
                <span className="text-destructive">
                  Permanently deletes unattached volumes (--volumes)
                </span>
              </div>
              <Switch
                checked={manualVolumes}
                onCheckedChange={setManualVolumes}
              />
            </label>
          </div>

          <DialogFooter>
            <Button
              size="sm"
              variant="outline"
              onClick={() => setManualOpen(false)}
            >
              Cancel
            </Button>
            <Button
              size="sm"
              variant={manualVolumes ? "destructive" : "default"}
              disabled={!isOnline || pruning}
              onClick={() => void executeManualPrune()}
            >
              <Trash2Icon data-icon="inline-start" />
              {manualVolumes ? "Prune Including Volumes" : "Run Cleanup"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
