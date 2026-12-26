# Upberth web api proxy

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/apps/web/app/api/upberth/%5B...path%5D/route.ts
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** apps/web/app/api/upberth/[...path]/route.ts

```ts
import { NextRequest, NextResponse } from "next/server"

export const dynamic = "force-dynamic"

const DEFAULT_API_URL = "http://127.0.0.1:8080"

async function proxy(
  req: NextRequest,
  context: { params: Promise<{ path: string[] }> }
) {
  const { path } = await context.params
  const baseUrl = (process.env.UPBERTH_API_URL ?? DEFAULT_API_URL).replace(
    /\/+$/,
    ""
  )
  const targetUrl = new URL(`${baseUrl}/api/v1/${path.join("/")}`)
  req.nextUrl.searchParams.forEach((value, key) => {
    targetUrl.searchParams.append(key, value)
  })

  const headers = new Headers()
  const cookie = req.headers.get("cookie")
  if (cookie) headers.set("cookie", cookie)
  const contentType = req.headers.get("content-type")
  if (contentType) headers.set("content-type", contentType)
  const accept = req.headers.get("accept")
  if (accept) headers.set("accept", accept)

  if (path[0] === "webhooks" && path[1] === "github-app") {
    for (const name of ["x-github-event", "x-hub-signature-256"]) {
      const value = req.headers.get(name)
      if (value) headers.set(name, value)
    }
  }

  const method = req.method
  const hasBody = method !== "GET" && method !== "HEAD"
  const body = hasBody ? await req.arrayBuffer() : undefined

  try {
    const upstream = await fetch(targetUrl, {
      method,
      headers,
      body,
      cache: "no-store",
    })

    const responseHeaders = new Headers()
    const upstreamType = upstream.headers.get("content-type")
    if (upstreamType) responseHeaders.set("content-type", upstreamType)
    const cacheControl = upstream.headers.get("cache-control")
    if (cacheControl) responseHeaders.set("cache-control", cacheControl)

    if (upstreamType?.includes("text/event-stream")) {
      responseHeaders.set("cache-control", "no-cache, no-transform")
      responseHeaders.set("connection", "keep-alive")
    }

    const setCookies =
      typeof upstream.headers.getSetCookie === "function"
        ? upstream.headers.getSetCookie()
        : []
    for (const sc of setCookies) {
      responseHeaders.append("set-cookie", sc)
    }

    return new NextResponse(upstream.status === 204 ? null : upstream.body, {
      status: upstream.status,
      headers: responseHeaders,
    })
  } catch (err) {
    return NextResponse.json(
      {
        error:
          err instanceof Error
            ? err.message
            : "Control plane unreachable",
      },
      { status: 502 }
    )
  }
}

export const GET = proxy
export const POST = proxy
export const PUT = proxy
export const PATCH = proxy
export const DELETE = proxy
```
