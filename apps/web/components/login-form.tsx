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
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"
import { UpberthLogo } from "@/components/upberth-logo"
import type { AuthState } from "@/lib/api-types"

type AuthMode = "setup" | "login" | "invite" | "2fa" | "forgot" | "reset"

interface AuthProviders {
  github_sso: boolean
  oidc_sso: { enabled: boolean; name: string } | null
  smtp_configured: boolean
}

export function LoginForm({
  initialized,
  onAuthenticated,
  className,
  ...props
}: Omit<React.ComponentProps<"form">, "onSubmit"> & {
  initialized: boolean
  onAuthenticated: (
    next: AuthState,
    opts?: { isInitialSetup?: boolean }
  ) => void
}) {
  const [mode, setMode] = React.useState<AuthMode>(
    initialized ? "login" : "setup"
  )
  const [email, setEmail] = React.useState("")
  const [password, setPassword] = React.useState("")
  const [displayName, setDisplayName] = React.useState("")
  const [workspaceName, setWorkspaceName] = React.useState("Personal")
  const [inviteToken, setInviteToken] = React.useState("")
  const [resetToken, setResetToken] = React.useState("")
  const [mfaToken, setMfaToken] = React.useState("")
  const [mfaCode, setMfaCode] = React.useState("")
  const [providers, setProviders] = React.useState<AuthProviders | null>(null)
  const [submitting, setSubmitting] = React.useState(false)
  const [error, setError] = React.useState<string | null>(null)
  const [notice, setNotice] = React.useState<string | null>(null)

  React.useEffect(() => {
    if (!initialized) return
    let active = true
    const params = new URLSearchParams(window.location.search)
    const inv = params.get("invite")
    const rst = params.get("reset")
    const authErr = params.get("auth_error")
    if (inv || rst || authErr) {
      queueMicrotask(() => {
        if (!active) return
        if (inv) {
          setInviteToken(inv)
          setMode("invite")
        } else if (rst) {
          setResetToken(rst)
          setMode("reset")
        }
        if (authErr) {
          setError(`SSO sign-in failed (${authErr}).`)
        }
      })
    }
    fetch("/api/upberth/auth/providers", { cache: "no-store" })
      .then((r) => (r.ok ? r.json() : null))
      .then((d: AuthProviders | null) => {
        if (active && d) setProviders(d)
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [initialized])

  const activeMode: AuthMode = initialized
    ? mode === "setup"
      ? "login"
      : mode
    : "setup"

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault()
    setSubmitting(true)
    setError(null)
    setNotice(null)
    try {
      if (activeMode === "forgot") {
        const res = await fetch("/api/upberth/auth/password/forgot", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ email: email.trim() }),
        })
        const data = (await res.json().catch(() => ({}))) as {
          message?: string
          error?: string
        }
        if (!res.ok) {
          setError(data.error ?? "Could not request password reset")
          return
        }
        setNotice(
          data.message ??
            "If an account exists for that email, a reset link has been sent."
        )
        return
      }

      if (activeMode === "reset") {
        const res = await fetch("/api/upberth/auth/password/reset", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            token: resetToken.trim(),
            new_password: password,
          }),
        })
        const data = (await res.json().catch(() => ({}))) as { error?: string }
        if (!res.ok) {
          setError(data.error ?? "Could not reset password")
          return
        }
        toast.add({ type: "success", title: "Password updated" })
        setPassword("")
        setMode("login")
        return
      }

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
      } else if (activeMode === "2fa") {
        endpoint = "/api/upberth/auth/login/2fa"
        payload = {
          mfa_token: mfaToken,
          code: mfaCode.trim(),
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

      if (data.requires_2fa && data.mfa_token) {
        setMfaToken(data.mfa_token as string)
        setMfaCode("")
        setMode("2fa")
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

  const title =
    activeMode === "setup"
      ? "Create admin account"
      : activeMode === "invite"
        ? "Join workspace"
        : activeMode === "2fa"
          ? "Two-factor verification"
          : activeMode === "forgot"
            ? "Reset your password"
            : activeMode === "reset"
              ? "Choose a new password"
              : "Sign in to Upberth"

  const subtitle =
    activeMode === "setup"
      ? "Set up your owner account and initial workspace."
      : activeMode === "invite"
        ? "Enter your invitation token to create an account."
        : activeMode === "2fa"
          ? "Enter a 6-digit authenticator code or a recovery code."
          : activeMode === "forgot"
            ? "We will email you a single-use password reset link."
            : activeMode === "reset"
              ? "Enter your reset token and a new password."
              : "Enter your email and password to continue."

  return (
    <form
      onSubmit={handleSubmit}
      className={cn("flex flex-col gap-6", className)}
      {...props}
    >
      <FieldGroup>
        <div className="flex flex-col items-center gap-1.5 text-center">
          <div className="mb-2 flex size-10 items-center justify-center rounded-lg bg-primary text-primary-foreground">
            <UpberthLogo className="size-5" />
          </div>
          <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
          <p className="text-sm text-balance text-muted-foreground">
            {subtitle}
          </p>
        </div>

        {error && (
          <Alert variant="destructive">
            <AlertTitle>Authentication failed</AlertTitle>
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        )}

        {notice && (
          <Alert>
            <AlertTitle>Check your email</AlertTitle>
            <AlertDescription>{notice}</AlertDescription>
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

        {activeMode === "reset" && (
          <Field>
            <FieldLabel htmlFor="reset-token">Reset token</FieldLabel>
            <Input
              id="reset-token"
              required
              placeholder="ub_rst_..."
              className="font-mono"
              value={resetToken}
              onChange={(e) => setResetToken(e.target.value)}
            />
          </Field>
        )}

        {activeMode === "2fa" && (
          <Field>
            <FieldLabel htmlFor="mfa-code">
              Verification or recovery code
            </FieldLabel>
            <Input
              id="mfa-code"
              required
              autoFocus
              className="font-mono"
              placeholder="123456"
              value={mfaCode}
              onChange={(e) => setMfaCode(e.target.value)}
            />
          </Field>
        )}

        {(activeMode === "setup" ||
          activeMode === "login" ||
          activeMode === "forgot") && (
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

        {activeMode !== "2fa" && activeMode !== "forgot" && (
          <Field>
            <div className="flex items-center justify-between">
              <FieldLabel htmlFor="auth-password">
                {activeMode === "reset" ? "New password" : "Password"}
              </FieldLabel>
              {activeMode === "login" && (
                <Button
                  type="button"
                  variant="link"
                  size="sm"
                  className="h-auto p-0 text-xs text-muted-foreground hover:text-foreground"
                  onClick={() => {
                    setError(null)
                    setNotice(null)
                    setMode("forgot")
                  }}
                >
                  Forgot password?
                </Button>
              )}
            </div>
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
        )}

        <Field>
          <Button type="submit" disabled={submitting} className="w-full">
            {submitting && <Spinner data-icon="inline-start" />}
            {submitting
              ? "Please wait..."
              : activeMode === "setup"
                ? "Create Admin & Workspace"
                : activeMode === "invite"
                  ? "Accept Invite & Sign up"
                  : activeMode === "2fa"
                    ? "Verify & Sign in"
                    : activeMode === "forgot"
                      ? "Send reset link"
                      : activeMode === "reset"
                        ? "Reset password"
                        : "Sign in"}
          </Button>

          {activeMode === "login" &&
            (providers?.github_sso || providers?.oidc_sso?.enabled) && (
              <div className="mt-2 flex flex-col gap-2">
                {providers.github_sso && (
                  <Button
                    variant="outline"
                    className="w-full"
                    render={
                      // OAuth requires a document navigation to follow the provider's redirect.
                      // eslint-disable-next-line @next/next/no-html-link-for-pages
                      <a href="/api/upberth/auth/oauth/github/start" />
                    }
                  >
                    Continue with GitHub
                  </Button>
                )}
                {providers.oidc_sso?.enabled && (
                  <Button
                    variant="outline"
                    className="w-full"
                    render={
                      // eslint-disable-next-line @next/next/no-html-link-for-pages
                      <a href="/api/upberth/auth/oauth/oidc/start" />
                    }
                  >
                    Continue with {providers.oidc_sso.name}
                  </Button>
                )}
              </div>
            )}

          {initialized && (
            <FieldDescription className="text-center">
              {activeMode === "login" ? (
                <>
                  Have an invitation token?{" "}
                  <Button
                    type="button"
                    variant="link"
                    size="sm"
                    className="h-auto p-0"
                    onClick={() => {
                      setError(null)
                      setNotice(null)
                      setMode("invite")
                    }}
                  >
                    Sign up
                  </Button>
                </>
              ) : (
                <>
                  Already have an account?{" "}
                  <Button
                    type="button"
                    variant="link"
                    size="sm"
                    className="h-auto p-0"
                    onClick={() => {
                      setError(null)
                      setNotice(null)
                      setMode("login")
                    }}
                  >
                    Sign in
                  </Button>
                </>
              )}
            </FieldDescription>
          )}
        </Field>
      </FieldGroup>
    </form>
  )
}
