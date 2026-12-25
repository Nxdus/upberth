const ANSI_ESCAPE = new RegExp("\\u001b\\[[0-9;?]*[ -/]*[@-~]", "g")

export function stripLogColors(line: string) {
  return line.replace(ANSI_ESCAPE, "")
}

function severityColor(level: unknown): string | undefined {
  switch (typeof level === "string" ? level.toLowerCase() : level) {
    case "err":
    case "err!":
    case "error":
    case "fatal":
    case "panic":
    case 50:
    case 60:
      return "text-destructive"
    case "warn":
    case "warning":
    case 40:
      return "text-amber-700 dark:text-status-warning"
    case "info":
    case "notice":
    case 30:
      return "text-status-info"
  }
}

export function logTextColor(line: string, system = false): string {
  const message = line.trimStart()
  const fallback = system ? "text-status-info" : "text-foreground"

  if (message.startsWith("{")) {
    try {
      const record = JSON.parse(message) as { level?: unknown; severity?: unknown }
      return severityColor(record.level ?? record.severity) ?? fallback
    } catch {
      return fallback
    }
  }

  const text = message
    .replace(/^#\d+\s+/, "")
    .replace(/^\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?\s+(?:(?:UTC|GMT)\s+)?(?:\[\d+\]\s+)?/, "")
    .replace(/^\[Nest\]\s+\d+\s+-\s+\S+,\s+\d{1,2}:\d{2}:\d{2}(?:\s+[AP]M)?\s+/, "")
  const level =
    text.match(/^(?:time="[^"]*"\s+)?level="?([a-z]+)"?(?:\s|$)/i)?.[1] ??
    text.match(/^(?:(?:npm|caddy)\s+)?\[?(ERR!?|ERROR|FATAL|PANIC|WARN(?:ING)?|INFO|NOTICE)(?=\]|:|\s|$)/i)?.[1]

  if (/^(?:deployment failed:|dispatch failed:|failed to solve:)/i.test(text)) {
    return "text-destructive"
  }
  return severityColor(level) ?? fallback
}
