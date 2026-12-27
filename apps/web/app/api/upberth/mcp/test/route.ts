import { NextResponse } from "next/server"

export const dynamic = "force-dynamic"

const API_URL = () =>
  (process.env.UPBERTH_API_URL ?? "http://127.0.0.1:8080").replace(/\/+$/, "")

function parseJsonRpcResponse(raw: string): Record<string, unknown> | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  if (trimmed.startsWith("{")) {
    try {
      return JSON.parse(trimmed) as Record<string, unknown>
    } catch {
      return null
    }
  }
  const matches = [...trimmed.matchAll(/^data:\s*(\{.+\})$/gm)]
  for (let i = matches.length - 1; i >= 0; i--) {
    try {
      const parsed = JSON.parse(matches[i][1]) as Record<string, unknown>
      if ("result" in parsed || "error" in parsed) return parsed
    } catch {
      // skip malformed SSE event
    }
  }
  return null
}

async function mcpRpc(
  baseUrl: string,
  token: string,
  id: number,
  method: string,
  params: Record<string, unknown>
) {
  const res = await fetch(`${baseUrl}/mcp`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json",
      Accept: "application/json, text/event-stream",
    },
    body: JSON.stringify({ jsonrpc: "2.0", id, method, params }),
    cache: "no-store",
    signal: AbortSignal.timeout(8000),
  })
  const text = await res.text()
  return { status: res.status, json: parseJsonRpcResponse(text), raw: text }
}

export async function GET(request: Request) {
  const baseUrl = API_URL()
  const started = Date.now()
  const cookie = request.headers.get("cookie") ?? ""

  try {
    const authRes = await fetch(`${baseUrl}/api/v1/auth/me`, {
      headers: { cookie },
      cache: "no-store",
      signal: AbortSignal.timeout(3000),
    })
    const authJson = (await authRes.json().catch(() => null)) as {
      user?: unknown
    } | null
    if (!authJson?.user) {
      return NextResponse.json({ error: "Authentication required" }, { status: 401 })
    }

    const [prmRes, asRes, mcpProbe] = await Promise.all([
      fetch(`${baseUrl}/.well-known/oauth-protected-resource`, {
        cache: "no-store",
        signal: AbortSignal.timeout(4000),
      }),
      fetch(`${baseUrl}/.well-known/oauth-authorization-server`, {
        cache: "no-store",
        signal: AbortSignal.timeout(4000),
      }),
      fetch(`${baseUrl}/mcp`, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Accept: "application/json, text/event-stream",
        },
        body: "{}",
        cache: "no-store",
        signal: AbortSignal.timeout(4000),
      }),
    ])

    const discoveryOk = prmRes.ok && asRes.ok
    const challengeHeader = mcpProbe.headers.get("www-authenticate") ?? ""
    const mcpReady =
      mcpProbe.status === 401 &&
      challengeHeader.includes("oauth-protected-resource")

    return NextResponse.json(
      {
        ready: discoveryOk && mcpReady,
        discovery_ok: discoveryOk,
        oauth_ok: asRes.ok,
        mcp_challenge_ok: mcpReady,
        latency_ms: Date.now() - started,
      },
      { headers: { "Cache-Control": "no-store" } }
    )
  } catch (err) {
    return NextResponse.json(
      {
        ready: false,
        discovery_ok: false,
        oauth_ok: false,
        mcp_challenge_ok: false,
        latency_ms: Date.now() - started,
        error: err instanceof Error ? err.message : "Could not reach MCP server",
      },
      { status: 502, headers: { "Cache-Control": "no-store" } }
    )
  }
}

export async function POST(request: Request) {
  const baseUrl = API_URL()
  const cookie = request.headers.get("cookie") ?? ""

  const authRes = await fetch(`${baseUrl}/api/v1/auth/me`, {
    headers: { cookie },
    cache: "no-store",
    signal: AbortSignal.timeout(3000),
  }).catch(() => null)
  const authJson = authRes
    ? ((await authRes.json().catch(() => null)) as { user?: unknown } | null)
    : null
  if (!authJson?.user) {
    return NextResponse.json({ error: "Authentication required" }, { status: 401 })
  }

  const body = (await request.json().catch(() => null)) as {
    token?: unknown
  } | null
  const token = typeof body?.token === "string" ? body.token.trim() : ""
  if (!token) {
    return NextResponse.json(
      { error: "Provide an API key token to test." },
      { status: 400 }
    )
  }

  const started = Date.now()
  try {
    const init = await mcpRpc(baseUrl, token, 1, "initialize", {
      protocolVersion: "2025-03-26",
      capabilities: {},
      clientInfo: { name: "upberth-dashboard-test", version: "1.0.0" },
    })
    if (init.status === 401) {
      return NextResponse.json(
        { ok: false, error: "Token was rejected (401 Unauthorized)." },
        { status: 401, headers: { "Cache-Control": "no-store" } }
      )
    }
    if (init.status < 200 || init.status >= 300 || !init.json?.result) {
      return NextResponse.json(
        { ok: false, error: `MCP initialize failed (HTTP ${init.status}).` },
        { status: 502, headers: { "Cache-Control": "no-store" } }
      )
    }

    const [toolsRes, resourcesRes, promptsRes] = await Promise.all([
      mcpRpc(baseUrl, token, 2, "tools/list", {}),
      mcpRpc(baseUrl, token, 3, "resources/list", {}),
      mcpRpc(baseUrl, token, 4, "prompts/list", {}),
    ])

    const initResult = init.json.result as {
      protocolVersion?: string
      serverInfo?: { name?: string; version?: string }
    }
    const toolsList = (toolsRes.json?.result as { tools?: unknown[] } | undefined)?.tools ?? []
    const resList =
      (resourcesRes.json?.result as { resources?: unknown[] } | undefined)?.resources ?? []
    const promptsList =
      (promptsRes.json?.result as { prompts?: unknown[] } | undefined)?.prompts ?? []

    return NextResponse.json(
      {
        ok: true,
        latency_ms: Date.now() - started,
        server_name: initResult.serverInfo?.name ?? "upberth",
        server_version: initResult.serverInfo?.version ?? "unknown",
        protocol_version: initResult.protocolVersion ?? "unknown",
        tool_count: toolsList.length,
        resource_count: resList.length,
        prompt_count: promptsList.length,
      },
      { headers: { "Cache-Control": "no-store" } }
    )
  } catch (err) {
    return NextResponse.json(
      {
        ok: false,
        latency_ms: Date.now() - started,
        error: err instanceof Error ? err.message : "Connection test failed",
      },
      { status: 502, headers: { "Cache-Control": "no-store" } }
    )
  }
}
