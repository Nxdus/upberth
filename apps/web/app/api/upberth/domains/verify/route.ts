import { randomBytes } from "node:crypto"
import { BlockList, isIP } from "node:net"

import {
  domainSettingsResponse,
  HOSTNAME,
  resolveAddresses,
} from "../domain-config"

function error(message: string, status: number) {
  return Response.json({ error: message }, { status })
}

async function cloudflareRanges(family: "ipv4" | "ipv6") {
  const response = await fetch("https://api.cloudflare.com/client/v4/ips", {
    next: { revalidate: 3600 },
    signal: AbortSignal.timeout(4000),
  })
  if (!response.ok) throw new Error("Cloudflare IP lookup failed")
  const { result } = (await response.json()) as {
    result: { ipv4_cidrs: string[]; ipv6_cidrs: string[] }
  }
  const ranges = new BlockList()
  for (const cidr of result[`${family}_cidrs`]) {
    const [address, prefix] = cidr.split("/")
    ranges.addSubnet(address, Number(prefix), family)
  }
  return ranges
}

export async function POST(request: Request) {
  const body = await request.json().catch(() => null)
  const wildcard: unknown = body?.wildcard_domain ?? ""
  const panel: unknown = body?.panel_domain ?? ""
  const ip: unknown = body?.server_public_ip

  // A fresh hostname checks wildcard coverage independently of any panel record.
  const probe = randomBytes(6).toString("hex")
  if (
    typeof wildcard !== "string" ||
    (wildcard && !HOSTNAME.test(`${probe}.${wildcard}`))
  ) {
    return error("Enter a valid Apps domain.", 400)
  }
  if (typeof panel !== "string" || (panel && !HOSTNAME.test(panel))) {
    return error("Enter a valid Upberth panel domain.", 400)
  }
  if (!wildcard && !panel)
    return error("Enter a domain or choose Skip for now.", 400)
  if (typeof ip !== "string" || !isIP(ip))
    return error("Enter a valid server IP address.", 400)

  try {
    const settings = await domainSettingsResponse(request)
    if (settings.status === 401 || settings.status === 403) {
      return error("Sign in to check your domain.", settings.status)
    }
    if (!settings.ok)
      return error("Could not load domain settings. Try again.", 502)

    const family = isIP(ip) === 4 ? "ipv4" : "ipv6"
    const recordType = family === "ipv4" ? "A" : "AAAA"
    const expected = new BlockList()
    expected.addAddress(ip, family)
    const records = [
      ...(wildcard
        ? [{ name: `*.${wildcard}`, query: `${probe}.${wildcard}` }]
        : []),
      ...(panel ? [{ name: panel, query: panel }] : []),
    ]
    const mismatches = (
      await Promise.all(
        records.map(async ({ name, query }) => ({
          name,
          addresses: await resolveAddresses(query, recordType),
        }))
      )
    ).filter(
      ({ addresses }) =>
        !addresses.length ||
        !addresses.every((address) => expected.check(address, family))
    )

    const proxy = mismatches.some(({ addresses }) => addresses.length)
      ? await cloudflareRanges(family).catch(() => null)
      : null
    const failures = mismatches.filter(
      ({ addresses }) =>
        !proxy ||
        !addresses.length ||
        !addresses.every((address) => proxy.check(address, family))
    )
    if (failures.length) {
      const names = failures.map(({ name }) => name).join(", ")
      return error(
        `DNS is not ready for ${names}. Check the ${recordType} record points to ${ip}, then try again.`,
        422
      )
    }

    return Response.json({ proxied: mismatches.length > 0 })
  } catch {
    return error("Could not check public DNS. Try again.", 502)
  }
}
