#!/usr/bin/env bun
/**
 * Curated template importer & safety gate for Upberth.
 *
 * Scans a local directory of Compose YAML files (e.g. Coolify `templates/compose`
 * or Dokploy `blueprints/<id>/docker-compose.yml`), screens out unsafe host
 * capabilities / non-HTTP stacks, detects duplicate IDs or canonical images
 * against `crates/upberth-server/templates/catalog.json`, and writes a JSON +
 * Markdown audit report without mutating the production catalog automatically.
 *
 * Usage:
 *   bun run scripts/import-templates.ts <source-dir> [--out-dir ./tmp/template-audit]
 */

import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs"
import path from "node:path"

interface CatalogEntry {
  id: string
  name: string
  category: string
  image?: string
  kind?: string
}

type Verdict =
  | "accepted-single"
  | "accepted-compose"
  | "skipped-privileged"
  | "skipped-host-network"
  | "skipped-dangerous-cap"
  | "skipped-host-bind"
  | "skipped-non-http-port"
  | "duplicate-id"
  | "duplicate-image"

interface AuditItem {
  id: string
  file: string
  verdict: Verdict
  reason: string
  images: string[]
  services: number
}

const args = process.argv.slice(2)
const sourceDir = args.find((a) => !a.startsWith("--"))
if (!sourceDir || !existsSync(sourceDir)) {
  console.error("Usage: bun run scripts/import-templates.ts <source-dir> [--out-dir <dir>]")
  process.exit(1)
}
const outFlagIdx = args.indexOf("--out-dir")
const outDir =
  outFlagIdx >= 0 && args[outFlagIdx + 1]
    ? args[outFlagIdx + 1]
    : path.join(process.cwd(), "tmp", "template-audit")

const catalogPath = path.join(
  process.cwd(),
  "crates",
  "upberth-server",
  "templates",
  "catalog.json"
)
const existingCatalog: CatalogEntry[] = existsSync(catalogPath)
  ? JSON.parse(readFileSync(catalogPath, "utf8"))
  : []

const existingIds = new Set(existingCatalog.map((item) => normalizeId(item.id)))
const existingImageRepos = new Set(
  existingCatalog
    .map((item) => (item.image ? canonicalImageRepo(item.image) : ""))
    .filter(Boolean)
)

function normalizeId(raw: string): string {
  return raw.toLowerCase().replace(/[^a-z0-9]+/g, "")
}

function canonicalImageRepo(image: string): string {
  const cleaned = image.trim().replace(/^['"]|['"]$/g, "")
  const withoutDigest = cleaned.split("@")[0] ?? cleaned
  const lastSlash = withoutDigest.lastIndexOf("/")
  const colonIdx = withoutDigest.indexOf(":", Math.max(0, lastSlash))
  return (colonIdx >= 0 ? withoutDigest.slice(0, colonIdx) : withoutDigest).toLowerCase()
}

function collectComposeFiles(dir: string): Array<{ id: string; file: string }> {
  const results: Array<{ id: string; file: string }> = []
  for (const entry of readdirSync(dir)) {
    const full = path.join(dir, entry)
    const stat = statSync(full)
    if (stat.isDirectory()) {
      for (const candidate of ["docker-compose.yml", "docker-compose.yaml", "compose.yml", "compose.yaml"]) {
        const composeFile = path.join(full, candidate)
        if (existsSync(composeFile)) {
          results.push({ id: entry, file: composeFile })
          break
        }
      }
    } else if (/\.ya?ml$/i.test(entry)) {
      results.push({ id: entry.replace(/\.ya?ml$/i, ""), file: full })
    }
  }
  return results.sort((a, b) => a.id.localeCompare(b.id))
}

function inspectCompose(id: string, file: string): AuditItem {
  const raw = readFileSync(file, "utf8")
  const images = [...raw.matchAll(/^\s+image:\s*['"]?([^\s'"#]+)/gm)].map((m) => m[1])
  const serviceCount = images.length

  if (/^\s*privileged:\s*true\b/m.test(raw)) {
    return {
      id,
      file,
      verdict: "skipped-privileged",
      reason: "Uses privileged: true",
      images,
      services: serviceCount,
    }
  }
  if (/^\s*network_mode:\s*['"]?host['"]?\b/m.test(raw)) {
    return {
      id,
      file,
      verdict: "skipped-host-network",
      reason: "Uses network_mode: host",
      images,
      services: serviceCount,
    }
  }
  if (/(SYS_ADMIN|NET_ADMIN|ALL)\b/.test(raw) && /cap_add:/m.test(raw)) {
    return {
      id,
      file,
      verdict: "skipped-dangerous-cap",
      reason: "Requests elevated Linux capability (SYS_ADMIN/NET_ADMIN/ALL)",
      images,
      services: serviceCount,
    }
  }
  if (/\/(etc|proc|sys|dev|boot|root)(?:\/|:|\s|$)/m.test(raw) && !/\/var\/run\/docker\.sock/.test(raw)) {
    if (/^\s*-\s*['"]?\/(etc|proc|sys|dev|boot|root)[^:]*:/m.test(raw)) {
      return {
        id,
        file,
        verdict: "skipped-host-bind",
        reason: "Binds sensitive host path (/etc, /proc, /sys, /dev, /boot, /root)",
        images,
        services: serviceCount,
      }
    }
  }
  if (/\/udp\b/i.test(raw)) {
    return {
      id,
      file,
      verdict: "skipped-non-http-port",
      reason: "Exposes UDP port (likely VPN, DNS, or game server)",
      images,
      services: serviceCount,
    }
  }

  if (existingIds.has(normalizeId(id))) {
    return {
      id,
      file,
      verdict: "duplicate-id",
      reason: "Matches an existing template ID in catalog.json",
      images,
      services: serviceCount,
    }
  }
  if (
    serviceCount === 1 &&
    images[0] &&
    existingImageRepos.has(canonicalImageRepo(images[0]))
  ) {
    return {
      id,
      file,
      verdict: "duplicate-image",
      reason: `Single-container image already in catalog (${canonicalImageRepo(images[0])})`,
      images,
      services: serviceCount,
    }
  }

  return {
    id,
    file,
    verdict: serviceCount <= 1 ? "accepted-single" : "accepted-compose",
    reason:
      serviceCount <= 1
        ? "Passed safety gate (single container candidate)"
        : `Passed safety gate (${serviceCount} services; requires inline Compose review)`,
    images,
    services: serviceCount,
  }
}

const files = collectComposeFiles(sourceDir)
const items = files.map(({ id, file }) => inspectCompose(id, file))
const counts = new Map<Verdict, number>()
for (const item of items) {
  counts.set(item.verdict, (counts.get(item.verdict) ?? 0) + 1)
}

mkdirSync(outDir, { recursive: true })
writeFileSync(path.join(outDir, "audit.json"), JSON.stringify({ items }, null, 2) + "\n")

const lines = [
  "# Template Import Audit Report",
  "",
  `- **Source:** \`${sourceDir}\``,
  `- **Scanned:** ${items.length}`,
  ...Array.from(counts.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([verdict, count]) => `- **${verdict}:** ${count}`),
  "",
  "| Template ID | Verdict | Services | Reason |",
  "| --- | --- | ---: | --- |",
  ...items.map((i) => `| \`${i.id}\` | \`${i.verdict}\` | ${i.services} | ${i.reason} |`),
  "",
]
writeFileSync(path.join(outDir, "audit.md"), lines.join("\n"))

console.log(`Scanned ${items.length} template(s). Report written to ${outDir}`)
for (const [verdict, count] of Array.from(counts.entries()).sort(([a], [b]) => a.localeCompare(b))) {
  console.log(`  ${verdict}: ${count}`)
}
