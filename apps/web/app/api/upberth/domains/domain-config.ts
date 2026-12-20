import { isIP } from "node:net"

export const HOSTNAME =
  /^(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/

export async function resolveAddresses(hostname: string, recordType: "A" | "AAAA") {
  const query = new URLSearchParams({ name: hostname, type: recordType })
  const response = await fetch(`https://dns.google/resolve?${query}`, {
    cache: "no-store",
    signal: AbortSignal.timeout(4000),
  })
  if (!response.ok) throw new Error("Public DNS lookup failed")
  const dns = (await response.json()) as {
    Status: number
    Answer?: { type: number; data: string }[]
  }
  if (dns.Status !== 0 && dns.Status !== 3) {
    throw new Error("Public DNS lookup failed")
  }
  return (dns.Answer ?? [])
    .filter(({ type, data }) =>
      recordType === "A"
        ? type === 1 && isIP(data) === 4
        : type === 28 && isIP(data) === 6
    )
    .map(({ data }) => data)
}

export function domainSettingsResponse(request: Request) {
  const api = (process.env.UPBERTH_API_URL ?? "http://127.0.0.1:8080").replace(
    /\/+$/,
    ""
  )
  return fetch(`${api}/api/v1/domains/settings`, {
    headers: { cookie: request.headers.get("cookie") ?? "" },
    cache: "no-store",
    redirect: "error",
    signal: AbortSignal.timeout(3000),
  })
}
