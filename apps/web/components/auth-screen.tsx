"use client"

import { LoginForm } from "@/components/login-form"
import { Card, CardContent } from "@/components/ui/card"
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
    <main className="grid min-h-svh place-items-center bg-muted/40 px-4 py-10 sm:px-6">
      <Card className="w-full max-w-md">
        <CardContent>
          <LoginForm
            initialized={initialized}
            onAuthenticated={onAuthenticated}
          />
        </CardContent>
      </Card>
    </main>
  )
}
