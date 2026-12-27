const API_URL = () =>
  (process.env.UPBERTH_API_URL ?? "http://127.0.0.1:8080").replace(/\/+$/, "")

export async function GET(request: Request) {
  const host = new URL(request.url).searchParams.get("host") ?? ""
  const url = `${API_URL()}/api/v1/domains/status?host=${encodeURIComponent(host)}`
  try {
    const res = await fetch(url, {
      headers: { cookie: request.headers.get("cookie") ?? "" },
      cache: "no-store",
      signal: AbortSignal.timeout(10000),
    })
    return new Response(await res.text(), {
      status: res.status,
      headers: {
        "Content-Type": res.headers.get("content-type") ?? "application/json",
        "Cache-Control": "no-store",
      },
    })
  } catch {
    return Response.json({ error: "DNS check unavailable" }, { status: 502 })
  }
}
