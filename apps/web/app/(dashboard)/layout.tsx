import { cookies } from "next/headers"

import { DashboardShell } from "@/components/dashboard-shell"
import type { AuthState } from "@/lib/api-types"
import { fetchControlPlaneOverview } from "@/lib/control-plane"

export const dynamic = "force-dynamic"

const DEFAULT_API_URL = "http://127.0.0.1:8080"

async function fetchInitialAuth(): Promise<AuthState> {
  const apiUrl = process.env.UPBERTH_API_URL ?? DEFAULT_API_URL
  const cookieStore = await cookies()
  const cookieHeader = cookieStore
    .getAll()
    .map((c) => `${c.name}=${c.value}`)
    .join("; ")

  try {
    const res = await fetch(`${apiUrl}/api/v1/auth/me`, {
      cache: "no-store",
      headers: cookieHeader ? { cookie: cookieHeader } : undefined,
      signal: AbortSignal.timeout(2500),
    })
    if (res.ok) {
      return (await res.json()) as AuthState
    }
  } catch {
    // Fallback handled by DashboardShell unreachable state
  }

  return {
    initialized: false,
    user: null,
    workspace: null,
    onboarding_completed: false,
  }
}

export default async function DashboardLayout({
  children,
}: Readonly<{
  children: React.ReactNode
}>) {
  const [initialOverview, initialAuth] = await Promise.all([
    fetchControlPlaneOverview(),
    fetchInitialAuth(),
  ])

  return (
    <>
      <DashboardShell
        initialOverview={initialOverview}
        initialAuth={initialAuth}
      />
      {children}
    </>
  )
}
