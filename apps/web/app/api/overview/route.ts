import { NextResponse } from "next/server"

import { fetchControlPlaneOverview } from "@/lib/control-plane"

export const dynamic = "force-dynamic"

export async function GET() {
  const overview = await fetchControlPlaneOverview()
  return NextResponse.json(overview)
}
