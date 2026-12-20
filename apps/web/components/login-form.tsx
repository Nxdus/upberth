"use client"

import * as React from "react"
import { cn } from "cn"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { toast } from "@/components/ui/toast"
import { UpberthLogo } from "@/components/upberth-logo"
import type { AuthState } from "@/lib/api-types"

type AuthMode = "setup" | "login" | "invite"

export function LoginForm({
  initialized,
  onAuthenticated,
  className,
  ...props
}: Omit<React.ComponentProps<"form">, "onSubmit"> & {
  initialized: boolean
  onAuthenticated: (next: AuthState, opts?: { isInitialSetup?: boolean }) => void
}) {
  const [mode, setMode] = React.useState<AuthMode>(
    initialized ? "login" : "setup"
  )
  const [email, setEmail] = React.useState("")
  const [password, setPassword] = React.useState("")
  const [displayName, setDisplayName] = React.useState("")
  const [workspaceName, setWorkspaceName] = React.useState("Personal")
  const [inviteToken, setInviteToken] = React.useState("")
  const [submitting, setSubmitting] = React.useState(false)
  const [error, setError] = React.useState<string | null>(null)

  const activeMode: AuthMode = initialized
    ? mode === "setup"
      ? "login"
      : mode
    : "setup"

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault()
    setSubmitting(true)
    setError(null)
    try {
      let endpoint = "/api/upberth/auth/login"
      let payload: Record<string, string> = { email, password }

      if (activeMode === "setup") {
        endpoint = "/api/upberth/auth/setup"
        payload = {
          email,
          password,
          display_name: displayName.trim() || email.split("@")[0] || "Admin",
          workspace_name: workspaceName.trim() || "Personal",
        }
      } else if (activeMode === "invite") {
        endpoint = "/api/upberth/invitations/accept"
        payload = {
          token: inviteToken.trim(),
          display_name: displayName.trim() || "Member",
          password,
        }
      }

      const res = await fetch(endpoint, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(payload),
      })
      const data = await res.json()
      if (!res.ok) {
        setError(data.error ?? "Authentication failed")
        return
      }
      toast.add({
        type: "success",
        title:
          activeMode === "setup"
            ? "Instance initialized"
            : activeMode === "invite"
              ? "Welcome to the workspace"
              : "Signed in",
      })
      onAuthenticated(data as AuthState, {
        isInitialSetup: activeMode === "setup",
      })
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Could not reach Control Plane"
      )
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <form
      onSubmit={handleSubmit}
      className={cn("flex flex-col gap-6", className)}
      {...props}
    >
      <FieldGroup>
        <div className="flex flex-col items-center gap-1 text-center">
          <div className="mb-2 flex size-10 items-center justify-center bg-primary text-primary-foreground">
            <UpberthLogo className="size-5" />
          </div>
          <h1 className="font-heading text-xl font-semibold tracking-tight">
            {activeMode === "setup"
              ? "Create admin account"
              : activeMode === "invite"
                ? "Join workspace"
                : "Sign in to Upberth"}
          </h1>
          <p className="text-xs text-balance text-muted-foreground">
            {activeMode === "setup"
              ? "Set up your owner account and initial workspace."
              : activeMode === "invite"
                ? "Enter your invitation token to create an account."
                : "Enter your email and password to continue."}
          </p>
        </div>

        {error && (
          <Alert variant="destructive">
            <AlertTitle>Authentication failed</AlertTitle>
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}

        {activeMode === "setup" && (
          <>
            <Field>
              <FieldLabel htmlFor="setup-name">Display name</FieldLabel>
              <Input
                id="setup-name"
                placeholder="Nxdus"
                value={displayName}
                onChange={(e) => setDisplayName(e.target.value)}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="setup-workspace">Workspace</FieldLabel>
              <Input
                id="setup-workspace"
                placeholder="Personal"
                value={workspaceName}
                onChange={(e) => setWorkspaceName(e.target.value)}
              />
            </Field>
          </>
        )}

        {activeMode === "invite" && (
          <>
            <Field>
              <FieldLabel htmlFor="invite-token">Invitation token</FieldLabel>
              <Input
                id="invite-token"
                required
                placeholder="ub_inv_..."
                className="font-mono"
                value={inviteToken}
                onChange={(e) => setInviteToken(e.target.value)}
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="invite-name">Display name</FieldLabel>
              <Input
                id="invite-name"
                required
                placeholder="Alex"
                value={displayName}
                onChange={(e) => setDisplayName(e.target.value)}
              />
            </Field>
          </>
        )}

        {activeMode !== "invite" && (
          <Field>
            <FieldLabel htmlFor="auth-email">Email</FieldLabel>
            <Input
              id="auth-email"
              type="email"
              required
              autoComplete="email"
              placeholder="admin@upberth.dev"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
            />
          </Field>
        )}

        <Field>
          <FieldLabel htmlFor="auth-password">Password</FieldLabel>
          <Input
            id="auth-password"
            type="password"
            required
            minLength={8}
            autoComplete={
              activeMode === "login" ? "current-password" : "new-password"
            }
            placeholder="At least 8 characters"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
        </Field>

        <Field>
          <Button type="submit" disabled={submitting} className="w-full">
            {submitting
              ? "Please wait..."
              : activeMode === "setup"
                ? "Create Admin & Workspace"
                : activeMode === "invite"
                  ? "Accept Invite & Sign up"
                  : "Sign in"}
          </Button>

          {initialized && (
            <FieldDescription className="text-center">
              {activeMode === "login" ? (
                <>
                  Have an invitation token?{" "}
                  <button
                    type="button"
                    onClick={() => {
                      setError(null)
                      setMode("invite")
                    }}
                    className="underline underline-offset-4 hover:text-foreground"
                  >
                    Sign up
                  </button>
                </>
              ) : (
                <>
                  Already have an account?{" "}
                  <button
                    type="button"
                    onClick={() => {
                      setError(null)
                      setMode("login")
                    }}
                    className="underline underline-offset-4 hover:text-foreground"
                  >
                    Sign in
                  </button>
                </>
              )}
            </FieldDescription>
          )}
        </Field>
      </FieldGroup>
    </form>
  )
}
