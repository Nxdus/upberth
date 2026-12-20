import { isIP } from "node:net"

import type { DomainSettingsPublic } from "@/lib/api-types"

import { domainSettingsResponse, HOSTNAME } from "../domain-config"

const DEFAULT_SIGNER = "https://domainconnect.upberth.nxdus.com"
const SIGNER_OPTIONS = { cache: "no-store", redirect: "error" } as const

function signerEndpoint(path: string) {
  const base = process.env.UPBERTH_DOMAIN_CONNECT_SIGNER_URL || DEFAULT_SIGNER
  return new URL(path, base)
}

function error(message: string, status: number) {
  return Response.json({ error: message }, { status })
}

function isCloudflareApproval(
  value: unknown,
  service: "wildcard" | "panel",
  hostname: string,
  ip: string
) {
  if (typeof value !== "string" || !URL.canParse(value)) return false
  const url = new URL(value)
  if (url.origin !== "https://dash.cloudflare.com") return false
  const root = "/domainconnect/v2/domainTemplates/providers/upberth.nxdus.com"
  if (url.pathname !== `${root}/services/${service}/apply`) return false
  if (url.username || url.password || url.hash) return false

  const params = url.searchParams
  const domain = params.get("domain")
  const host = params.get("host")
  const expected = new Set(["domain", "groupId", "ip", "key", "sig"])
  if (host) expected.add("host")
  for (const name of params.keys()) {
    if (!expected.delete(name)) return false
  }
  return (
    expected.size === 0 &&
    Boolean(
      domain &&
      (host ? `${host}.${domain}` : domain) === hostname &&
      params.get("ip") === ip &&
      params.get("groupId") === (isIP(ip) === 4 ? "ipv4" : "ipv6") &&
      params.get("key") &&
      params.get("sig")
    )
  )
}

export async function GET() {
  const headers = { "Cache-Control": "no-store" }
  try {
    const response = await fetch(signerEndpoint("/v1/status"), {
      ...SIGNER_OPTIONS,
      signal: AbortSignal.timeout(2500),
    })
    const enabled = response.ok && (await response.json()).enabled === true
    return Response.json({ enabled }, { headers })
  } catch {
    return Response.json({ enabled: false }, { headers })
  }
}

export async function POST(request: Request) {
  const body = await request.json().catch(() => null)
  const service = body?.service
  if (service !== "wildcard" && service !== "panel") {
    return error("Choose a DNS record to connect.", 400)
  }

  try {
    const settingsResponse = await domainSettingsResponse(request)
    if (settingsResponse.status === 401 || settingsResponse.status === 403) {
      return error("Sign in to connect your domain.", settingsResponse.status)
    }
    if (!settingsResponse.ok) {
      return error("Could not load domain settings.", 502)
    }

    const settings = (await settingsResponse.json()) as DomainSettingsPublic
    const savedHostname =
      service === "wildcard" ? settings.wildcard_domain : settings.panel_domain
    const draft = body.draft as { hostname?: unknown; ip?: unknown } | undefined
    const hostname = draft === undefined ? savedHostname : draft?.hostname
    const ip = draft === undefined ? settings.server_public_ip : draft?.ip
    if (
      typeof hostname !== "string" ||
      !HOSTNAME.test(hostname) ||
      typeof ip !== "string" ||
      !isIP(ip)
    ) {
      return error("Enter a valid domain and server IP first.", 400)
    }

    // Send only the DNS details selected for approval. Session cookies stay here.
    const signed = await fetch(signerEndpoint("/v1/sign"), {
      ...SIGNER_OPTIONS,
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ service, hostname, ip }),
      signal: AbortSignal.timeout(10000),
    })
    const result = await signed.json()
    if (!signed.ok) {
      return error(
        typeof result.error === "string"
          ? result.error
          : "The Upberth signing service is unavailable.",
        signed.status
      )
    }
    if (!isCloudflareApproval(result.url, service, hostname, ip)) {
      return error(
        "The signing service returned an invalid Cloudflare approval URL.",
        502
      )
    }
    return Response.json(
      { url: result.url },
      { headers: { "Cache-Control": "no-store" } }
    )
  } catch {
    return error(
      "Could not prepare Cloudflare approval. Try again or download the zone file.",
      502
    )
  }
}
