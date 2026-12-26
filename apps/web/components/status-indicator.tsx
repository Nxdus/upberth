import { Badge } from "@/components/ui/badge"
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

const IN_PROGRESS_STATUSES = new Set([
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
  const inProgress = IN_PROGRESS_STATUSES.has(normalized)
  const displayLabel = label ?? status.replace(/_/g, " ")

  return (
    <Badge
      variant={tone === "error" ? "destructive" : "outline"}
      className={cn("gap-1.5 font-medium capitalize whitespace-nowrap", className)}
    >
      <span
        aria-hidden="true"
        className={cn(
          "size-1.5 shrink-0 rounded-full",
          tone === "error" ? "bg-current" : DOT_STYLES[tone],
          inProgress && "animate-pulse"
        )}
      />
      <span>{displayLabel}</span>
    </Badge>
  )
}
