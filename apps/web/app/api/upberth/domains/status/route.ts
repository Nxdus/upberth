import {
  domainSettingsResponse,
  HOSTNAME,
  resolveAddresses,
} from "../domain-config"

export async function GET(request: Request) {
  const host = new URL(request.url).searchParams.get("host")
  const hostname = host?.trim().toLowerCase().replace(/\.$/, "")
  if (!hostname || !HOSTNAME.test(hostname)) {
    return Response.json({ error: "Invalid hostname" }, { status: 400 })
  }

  try {
    const settings = await domainSettingsResponse(request)
    if (settings.status === 401 || settings.status === 403) {
      return Response.json(
        { error: "Sign in to check DNS" },
        { status: settings.status }
      )
    }
    if (!settings.ok) throw new Error("Could not load domain settings")

    const results = await Promise.allSettled([
      resolveAddresses(hostname, "A"),
      resolveAddresses(hostname, "AAAA"),
    ])
    const resolves = results.some(
      (result) => result.status === "fulfilled" && result.value.length > 0
    )
    if (resolves) return Response.json({ status: "resolved" })
    if (results.some((result) => result.status === "rejected")) {
      throw new Error("Incomplete public DNS lookup")
    }
    return Response.json({ status: "missing" })
  } catch {
    return Response.json({ error: "DNS check unavailable" }, { status: 502 })
  }
}
