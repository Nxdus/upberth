const API_URL = () =>
  (process.env.UPBERTH_API_URL ?? "http://127.0.0.1:8080").replace(/\/+$/, "")

export async function GET(request: Request) {
  try {
    const res = await fetch(`${API_URL()}/api/v1/domains/connect`, {
      headers: { cookie: request.headers.get("cookie") ?? "" },
      cache: "no-store",
      signal: AbortSignal.timeout(5000),
    })
    if (!res.ok) {
      return Response.json(
        { enabled: false },
        { headers: { "Cache-Control": "no-store" } }
      )
    }
    return new Response(await res.text(), {
      status: res.status,
      headers: {
        "Content-Type": res.headers.get("content-type") ?? "application/json",
        "Cache-Control": "no-store",
      },
    })
  } catch {
    return Response.json(
      { enabled: false },
      { headers: { "Cache-Control": "no-store" } }
    )
  }
}

export async function POST(request: Request) {
  try {
    const res = await fetch(`${API_URL()}/api/v1/domains/connect`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        cookie: request.headers.get("cookie") ?? "",
      },
      body: await request.text(),
      cache: "no-store",
      signal: AbortSignal.timeout(15000),
    })
    return new Response(await res.text(), {
      status: res.status,
      headers: {
        "Content-Type": res.headers.get("content-type") ?? "application/json",
        "Cache-Control": "no-store",
      },
    })
  } catch {
    return Response.json(
      {
        error:
          "Could not prepare Cloudflare approval. Try again or download the zone file.",
      },
      { status: 502 }
    )
  }
}
