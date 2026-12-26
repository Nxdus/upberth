const CLIENT_PUBLIC_PREFIXES = [
  "NEXT_PUBLIC_",
  "VITE_",
  "NUXT_PUBLIC_",
  "PUBLIC_",
  "REACT_APP_",
  "GATSBY_",
  "EXPO_PUBLIC_",
] as const

const EXACT_SECRET_KEYS = new Set([
  "DATABASE_URL",
  "REDIS_URL",
  "MONGO_URI",
  "MONGODB_URI",
  "MONGO_URL",
  "MONGODB_URL",
  "POSTGRES_URL",
  "MYSQL_URL",
  "SENTRY_DSN",
  "DSN",
  "APP_KEY",
  "JWT_KEY",
  "NEXTAUTH_SECRET",
  "AUTH_SECRET",
  "SMTP_PASS",
  "SMTP_PASSWORD",
])

const SECRET_SUBSTRINGS = [
  "SECRET",
  "PASSWORD",
  "PASSWD",
  "TOKEN",
  "API_KEY",
  "APIKEY",
  "PRIVATE_KEY",
  "ACCESS_KEY",
  "CLIENT_SECRET",
  "AUTH_KEY",
  "SIGNING_KEY",
  "ENCRYPTION_KEY",
  "MASTER_KEY",
  "SESSION_KEY",
  "WEBHOOK_SECRET",
  "COOKIE_SECRET",
  "PRIVATEKEY",
] as const

const ENV_KEY_PATTERN = /^[A-Za-z_][A-Za-z0-9_]*$/

export function isValidEnvKey(key: string): boolean {
  return ENV_KEY_PATTERN.test(key)
}

export function isClientPublicKey(key: string): boolean {
  const upper = key.toUpperCase()
  return CLIENT_PUBLIC_PREFIXES.some((prefix) => upper.startsWith(prefix))
}

export function isBuildTimeKey(key: string): boolean {
  return isClientPublicKey(key)
}

export function isSecretKey(key: string): boolean {
  if (isClientPublicKey(key)) return false
  const upper = key.toUpperCase()
  if (EXACT_SECRET_KEYS.has(upper)) return true
  return SECRET_SUBSTRINGS.some((needle) => upper.includes(needle))
}

/**
 * Only auto-generate values during "Auto-fill drafts" for internal app secrets
 * and passwords — never for third-party API keys or connection URLs.
 */
export function shouldAutoGenerateSecret(key: string): boolean {
  if (isClientPublicKey(key)) return false
  const upper = key.toUpperCase()
  if (
    upper.includes("DATABASE") ||
    upper.includes("REDIS") ||
    upper.includes("URL") ||
    upper.includes("URI") ||
    upper.includes("DSN") ||
    upper.includes("API_KEY") ||
    upper.includes("APIKEY") ||
    upper.includes("CLIENT_SECRET") ||
    upper.includes("OAUTH") ||
    upper.includes("SMTP") ||
    upper.includes("AWS_") ||
    upper.includes("STRIPE_") ||
    upper.includes("OPENAI_") ||
    upper.includes("GITHUB_") ||
    upper.includes("GOOGLE_") ||
    upper.includes("SLACK_") ||
    upper.includes("DISCORD_") ||
    upper.includes("RESEND_") ||
    upper.includes("S3_")
  ) {
    return false
  }
  return (
    upper.endsWith("_SECRET") ||
    upper === "SECRET" ||
    upper === "NEXTAUTH_SECRET" ||
    upper === "AUTH_SECRET" ||
    upper === "APP_KEY" ||
    upper === "JWT_KEY" ||
    upper.endsWith("_PASSWORD") ||
    upper.endsWith("_PASSWD") ||
    upper === "PASSWORD" ||
    upper.endsWith("_ENCRYPTION_KEY") ||
    upper.endsWith("_SIGNING_KEY") ||
    upper.endsWith("_SESSION_KEY") ||
    upper.endsWith("_MASTER_KEY") ||
    upper.endsWith("_WEBHOOK_SECRET") ||
    upper.endsWith("_COOKIE_SECRET")
  )
}

function isPasswordStyleKey(key: string): boolean {
  const upper = key.toUpperCase()
  return (
    upper.includes("PASSWORD") ||
    upper.includes("PASSWD") ||
    upper.endsWith("_PASS")
  )
}

const URL_SAFE_ALPHANUM =
  "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"

function randomAlphanumeric(length: number): string {
  const bytes = new Uint8Array(length * 2)
  const chars: string[] = []
  const max = Math.floor(256 / URL_SAFE_ALPHANUM.length) * URL_SAFE_ALPHANUM.length
  while (chars.length < length) {
    window.crypto.getRandomValues(bytes)
    for (const byte of bytes) {
      if (byte < max) {
        chars.push(URL_SAFE_ALPHANUM[byte % URL_SAFE_ALPHANUM.length])
        if (chars.length === length) break
      }
    }
  }
  return chars.join("")
}

function randomBase64Url(numBytes: number): string {
  const bytes = new Uint8Array(numBytes)
  window.crypto.getRandomValues(bytes)
  let binary = ""
  for (const byte of bytes) {
    binary += String.fromCharCode(byte)
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "")
}

export function generateEnvSecret(key: string): string {
  if (isPasswordStyleKey(key)) {
    return randomAlphanumeric(24)
  }
  return randomBase64Url(32)
}

export interface ParsedEnvEntry {
  key: string
  value: string
  isSecret: boolean
  isBuildTime: boolean
  duplicateInPaste: boolean
}

export interface ParseDotEnvResult {
  entries: ParsedEnvEntry[]
  invalidLines: string[]
}

function parseQuotedOrUnquotedValue(raw: string): string {
  const trimmedStart = raw.replace(/^\s+/, "")
  if (trimmedStart.startsWith('"')) {
    let out = ""
    for (let i = 1; i < trimmedStart.length; i += 1) {
      const ch = trimmedStart[i]
      if (ch === "\\" && i + 1 < trimmedStart.length) {
        const next = trimmedStart[i + 1]
        if (next === "n") out += "\n"
        else if (next === "r") out += "\r"
        else if (next === "t") out += "\t"
        else if (next === '"') out += '"'
        else if (next === "\\") out += "\\"
        else out += "\\" + next
        i += 1
      } else if (ch === '"') {
        break
      } else {
        out += ch
      }
    }
    return out
  }
  if (trimmedStart.startsWith("'")) {
    const end = trimmedStart.indexOf("'", 1)
    return end === -1
      ? trimmedStart.slice(1).trimEnd()
      : trimmedStart.slice(1, end)
  }
  let prevWs = false
  for (let i = 0; i < trimmedStart.length; i += 1) {
    const ch = trimmedStart[i]
    if (ch === "#" && prevWs) {
      return trimmedStart.slice(0, i).trimEnd()
    }
    prevWs = /\s/.test(ch)
  }
  return trimmedStart.trimEnd()
}

export function parseDotEnv(text: string): ParseDotEnvResult {
  const map = new Map<string, ParsedEnvEntry>()
  const invalidLines: string[] = []

  const lines = text.replace(/^\uFEFF/, "").split(/\r?\n/)
  for (const rawLine of lines) {
    const trimmed = rawLine.trimStart()
    if (!trimmed || trimmed.startsWith("#")) continue
    const line = trimmed.startsWith("export ") ? trimmed.slice(7).trimStart() : trimmed
    const eqIdx = line.indexOf("=")
    if (eqIdx === -1) {
      invalidLines.push(trimmed)
      continue
    }
    const key = line.slice(0, eqIdx).trim()
    if (!isValidEnvKey(key)) {
      invalidLines.push(trimmed)
      continue
    }
    const value = parseQuotedOrUnquotedValue(line.slice(eqIdx + 1))
    const existed = map.has(key)
    map.set(key, {
      key,
      value,
      isSecret: isSecretKey(key),
      isBuildTime: isBuildTimeKey(key),
      duplicateInPaste: existed,
    })
  }

  return { entries: Array.from(map.values()), invalidLines }
}
