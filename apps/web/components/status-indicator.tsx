import { cn } from "@/lib/utils"

type StatusTone = "success" | "warning" | "error" | "neutral"

const SUCCESS_STATUSES = new Set([
  "online",
  "running",
  "active",
  "succeeded",
  "completed",
  "accepted",
  "connected",
  "healthy",
])

const WARNING_STATUSES = new Set([
  "queued",
  "building",
  "healthchecking",
  "switching",
  "pending",
  "provisioning",
  "degraded",
  "restarting",
])

const ERROR_STATUSES = new Set([
  "failed",
  "error",
  "revoked",
  "critical",
  "unhealthy",
])

const PULSING_STATUSES = new Set([
  "queued",
  "building",
  "healthchecking",
  "switching",
  "provisioning",
  "restarting",
])

function resolveTone(status: string): StatusTone {
  const normalized = status.toLowerCase()
  if (SUCCESS_STATUSES.has(normalized)) return "success"
  if (WARNING_STATUSES.has(normalized)) return "warning"
  if (ERROR_STATUSES.has(normalized)) return "error"
  return "neutral"
}

const DOT_STYLES: Record<StatusTone, string> = {
  success: "bg-status-success",
  warning: "bg-status-warning",
  error: "bg-destructive",
  neutral: "bg-muted-foreground/60",
}

const TEXT_STYLES: Record<StatusTone, string> = {
  success: "text-foreground",
  warning: "text-foreground",
  error: "text-destructive",
  neutral: "text-muted-foreground",
}

export function StatusIndicator({
  status,
  label,
  className,
}: {
  status: string
  label?: string
  className?: string
}) {
  const normalized = status.toLowerCase()
  const tone = resolveTone(normalized)
  const isPulsing = PULSING_STATUSES.has(normalized)
  const displayLabel = label ?? status.replace(/_/g, " ")

  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap",
        TEXT_STYLES[tone],
        className
      )}
    >
      <span
        aria-hidden="true"
        className={cn(
          "size-2 shrink-0 rounded-full",
          DOT_STYLES[tone],
          isPulsing && "animate-pulse"
        )}
      />
      <span className="capitalize">{displayLabel}</span>
    </span>
  )
}
