"use client"

import { LoginForm } from "@/components/login-form"
import type { AuthState } from "@/lib/api-types"

export function AuthScreen({
  initialized,
  onAuthenticated,
}: {
  initialized: boolean
  onAuthenticated: (
    next: AuthState,
    opts?: { isInitialSetup?: boolean }
  ) => void
}) {
  return (
    <main className="grid min-h-svh place-items-center bg-muted px-4 py-10 sm:px-6">
      <div className="w-full max-w-md border bg-background p-5 sm:p-8">
        <LoginForm
          initialized={initialized}
          onAuthenticated={onAuthenticated}
        />
      </div>
    </main>
  )
}
