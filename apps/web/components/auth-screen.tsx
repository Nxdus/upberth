"use client"

import * as React from "react"
import { LockIcon, ShieldCheckIcon } from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import type { AuthState } from "@/lib/api-types"

export function AuthScreen({
  initialized,
  onAuthenticated,
}: {
  initialized: boolean
  onAuthenticated: (next: AuthState) => void
}) {
  const [email, setEmail] = React.useState("")
  const [password, setPassword] = React.useState("")
  const [displayName, setDisplayName] = React.useState("")
  const [workspaceName, setWorkspaceName] = React.useState("Personal")
  const [submitting, setSubmitting] = React.useState(false)
  const [error, setError] = React.useState<string | null>(null)

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault()
    setSubmitting(true)
    setError(null)
    try {
      const endpoint = initialized
        ? "/api/upberth/auth/login"
        : "/api/upberth/auth/setup"
      const payload = initialized
        ? { email, password }
        : {
            email,
            password,
            display_name: displayName || email.split("@")[0] || "Admin",
            workspace_name: workspaceName || "Personal",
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
      onAuthenticated(data as AuthState)
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Could not reach Control Plane"
      )
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <div className="mx-auto flex min-h-svh w-full max-w-md flex-col justify-center gap-6 px-6 py-12">
      <div className="flex flex-col gap-1">
        <div className="flex items-center gap-2">
          <h1 className="font-heading text-xl font-semibold tracking-tight">
            Upberth
          </h1>
          <Badge variant="outline">Phase 1</Badge>
        </div>
        <p className="text-xs text-muted-foreground">
          {initialized
            ? "Sign in to manage nodes, deployments, secrets, and Caddy routes."
            : "First-run setup: create your instance admin account and default workspace."}
        </p>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>
            {initialized ? "Sign in" : "Initialize Upberth Instance"}
          </CardTitle>
          <CardDescription>
            {initialized
              ? "Authenticate with your instance credentials."
              : "This creates the first owner account with Argon2id password hashing."}
          </CardDescription>
        </CardHeader>
        <CardContent>
          <form onSubmit={handleSubmit} className="flex flex-col gap-4">
            {error && (
              <Alert variant="destructive">
                <AlertTitle>Error</AlertTitle>
                <AlertDescription>{error}</AlertDescription>
              </Alert>
            )}

            <FieldGroup>
              {!initialized && (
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
                    <FieldLabel htmlFor="setup-workspace">
                      Default workspace
                    </FieldLabel>
                    <Input
                      id="setup-workspace"
                      placeholder="Personal"
                      value={workspaceName}
                      onChange={(e) => setWorkspaceName(e.target.value)}
                    />
                  </Field>
                </>
              )}

              <Field>
                <FieldLabel htmlFor="auth-email">Email</FieldLabel>
                <Input
                  id="auth-email"
                  type="email"
                  required
                  placeholder="admin@upberth.dev"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                />
              </Field>

              <Field>
                <FieldLabel htmlFor="auth-password">Password</FieldLabel>
                <Input
                  id="auth-password"
                  type="password"
                  required
                  minLength={8}
                  placeholder="At least 8 characters"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                />
                {!initialized && (
                  <FieldDescription>
                    Minimum 8 characters. Stored with Argon2id.
                  </FieldDescription>
                )}
              </Field>
            </FieldGroup>

            <Button type="submit" disabled={submitting} className="w-full">
              {initialized ? (
                <LockIcon data-icon="inline-start" />
              ) : (
                <ShieldCheckIcon data-icon="inline-start" />
              )}
              {submitting
                ? "Please wait..."
                : initialized
                  ? "Sign in"
                  : "Create Admin & Workspace"}
            </Button>
          </form>
        </CardContent>
      </Card>
    </div>
  )
}
