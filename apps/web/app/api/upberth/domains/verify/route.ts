const API_URL = () =>
  (process.env.UPBERTH_API_URL ?? "http://127.0.0.1:8080").replace(/\/+$/, "")

export async function POST(request: Request) {
  try {
    const res = await fetch(`${API_URL()}/api/v1/domains/verify`, {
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
      { error: "Could not check public DNS. Try again." },
      { status: 502 }
    )
  }
}
