"use client"

import { LoginForm } from "@/components/login-form"
import { UpberthLogo } from "@/components/upberth-logo"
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
    <div className="grid min-h-svh lg:grid-cols-2">
      <div className="flex flex-col gap-4 p-6 md:p-10">
        <div className="flex flex-1 items-center justify-center">
          <div className="w-full max-w-xs">
            <LoginForm
              initialized={initialized}
              onAuthenticated={onAuthenticated}
            />
          </div>
        </div>
      </div>

      <div className="relative hidden overflow-hidden border-l bg-muted lg:flex lg:flex-col lg:justify-between lg:p-10">
        <svg
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 size-full stroke-border"
        >
          <defs>
            <pattern
              id="upberth-auth-grid"
              width="40"
              height="40"
              patternUnits="userSpaceOnUse"
            >
              <path d="M 40 0 L 0 0 0 40" fill="none" strokeWidth="1" />
            </pattern>
          </defs>
          <rect width="100%" height="100%" fill="url(#upberth-auth-grid)" />
        </svg>

        <div className="relative flex items-center gap-2 font-mono text-xs text-muted-foreground">
          <UpberthLogo className="size-4 text-foreground" />
          <span>upberth-control-plane</span>
        </div>

        <div className="relative flex flex-col gap-3">
          <p className="max-w-md font-heading text-lg font-medium tracking-tight text-balance text-foreground">
            Self-hosted server orchestration built with Rust, WebSocket agents,
            and Caddy Auto-HTTPS.
          </p>
          <p className="max-w-md text-xs text-muted-foreground">
            Zero-downtime blue/green deploys, encrypted secrets, and managed
            services.
          </p>
        </div>
      </div>
    </div>
  )
}
