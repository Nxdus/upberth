"use client"

import * as React from "react"
import { CopyIcon, ShieldCheckIcon, ShieldOffIcon } from "lucide-react"
import { QRCodeSVG } from "qrcode.react"

import { Badge } from "@/components/ui/badge"
import { useLiveInvalidation } from "@/components/live-events"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { Skeleton } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"

interface TwoFactorStatus {
  enabled: boolean
  recovery_codes_remaining: number
}

export function SecuritySettingsSection() {
  const [status, setStatus] = React.useState<TwoFactorStatus | null>(null)
  const [loading, setLoading] = React.useState(true)

  // Setup state
  const [setupOpen, setSetupOpen] = React.useState(false)
  const [secret, setSecret] = React.useState("")
  const [otpauthUri, setOtpauthUri] = React.useState("")
  const [verifyCode, setVerifyCode] = React.useState("")
  const [recoveryCodes, setRecoveryCodes] = React.useState<string[]>([])
  const [busy, setBusy] = React.useState(false)

  // Disable state
  const [disableOpen, setDisableOpen] = React.useState(false)
  const [disablePassword, setDisablePassword] = React.useState("")
  const [disableCode, setDisableCode] = React.useState("")

  const loadStatus = React.useCallback(async () => {
    setLoading(true)
    try {
      const res = await fetch("/api/upberth/auth/2fa/status", {
        cache: "no-store",
      })
      if (res.ok) {
        setStatus((await res.json()) as TwoFactorStatus)
      }
    } finally {
      setLoading(false)
    }
  }, [])

  React.useEffect(() => {
    let active = true
    fetch("/api/upberth/auth/2fa/status", { cache: "no-store" })
      .then((res) => (res.ok ? (res.json() as Promise<TwoFactorStatus>) : null))
      .then((data) => {
        if (active && data) setStatus(data)
      })
      .catch(() => {})
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [])

  useLiveInvalidation(["settings"], () => {
    void fetch("/api/upberth/auth/2fa/status", { cache: "no-store" })
      .then((res) => (res.ok ? (res.json() as Promise<TwoFactorStatus>) : null))
      .then((data) => {
        if (data) setStatus(data)
      })
      .catch(() => {})
  })

  async function startSetup() {
    setBusy(true)
    try {
      const res = await fetch("/api/upberth/auth/2fa/setup", { method: "POST" })
      const data = (await res.json().catch(() => ({}))) as {
        secret?: string
        otpauth_uri?: string
        error?: string
      }
      if (!res.ok || !data.secret || !data.otpauth_uri) {
        toast.add({
          type: "error",
          title: "Failed to start 2FA setup",
          description: data.error,
        })
        return
      }
      setSecret(data.secret)
      setOtpauthUri(data.otpauth_uri)
      setVerifyCode("")
      setRecoveryCodes([])
      setSetupOpen(true)
    } finally {
      setBusy(false)
    }
  }

  async function enableTwoFactor(e: React.FormEvent) {
    e.preventDefault()
    setBusy(true)
    try {
      const res = await fetch("/api/upberth/auth/2fa/enable", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ code: verifyCode.trim() }),
      })
      const data = (await res.json().catch(() => ({}))) as {
        recovery_codes?: string[]
        error?: string
      }
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Verification failed",
          description: data.error,
        })
        return
      }
      setRecoveryCodes(data.recovery_codes ?? [])
      toast.add({ type: "success", title: "Two-factor authentication enabled" })
      await loadStatus()
    } finally {
      setBusy(false)
    }
  }

  async function disableTwoFactor(e: React.FormEvent) {
    e.preventDefault()
    setBusy(true)
    try {
      const res = await fetch("/api/upberth/auth/2fa/disable", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          password: disablePassword,
          code: disableCode.trim(),
        }),
      })
      if (!res.ok) {
        const data = (await res.json().catch(() => ({}))) as { error?: string }
        toast.add({
          type: "error",
          title: "Could not disable 2FA",
          description: data.error,
        })
        return
      }
      setDisableOpen(false)
      setDisablePassword("")
      setDisableCode("")
      toast.add({ type: "success", title: "Two-factor authentication disabled" })
      await loadStatus()
    } finally {
      setBusy(false)
    }
  }

  function copyCodes(text: string, label: string) {
    void navigator.clipboard.writeText(text)
    toast.add({ type: "success", title: `${label} copied` })
  }

  return (
    <div className="flex flex-col gap-5">
      <Card>
        {loading || !status ? (
          <CardHeader>
            <Skeleton className="h-5 w-48" />
            <Skeleton className="h-4 w-72" />
          </CardHeader>
        ) : (
          <CardHeader>
            <CardTitle className="flex items-center gap-2">
              <span>Authenticator App (TOTP)</span>
              <Badge variant={status.enabled ? "default" : "outline"}>
                {status.enabled ? "Enabled" : "Off"}
              </Badge>
            </CardTitle>
            <CardDescription>
              {status.enabled
                ? `${status.recovery_codes_remaining} one-time recovery codes remaining.`
                : "Protect your account with a 6-digit code from an authenticator app."}
            </CardDescription>
            <CardAction>
              {status.enabled ? (
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => setDisableOpen(true)}
                >
                  <ShieldOffIcon data-icon="inline-start" />
                  Disable 2FA
                </Button>
              ) : (
                <Button
                  size="sm"
                  disabled={busy}
                  onClick={() => void startSetup()}
                >
                  {busy ? (
                    <Spinner data-icon="inline-start" />
                  ) : (
                    <ShieldCheckIcon data-icon="inline-start" />
                  )}
                  Enable 2FA
                </Button>
              )}
            </CardAction>
          </CardHeader>
        )}
      </Card>

      <Dialog open={setupOpen} onOpenChange={setSetupOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>
              {recoveryCodes.length > 0
                ? "Save your recovery codes"
                : "Set up authenticator app"}
            </DialogTitle>
            <DialogDescription>
              {recoveryCodes.length > 0
                ? "Store these one-time codes somewhere safe. They will not be shown again."
                : "Scan this QR code with Google Authenticator, 1Password, or Bitwarden."}
            </DialogDescription>
          </DialogHeader>

          {recoveryCodes.length > 0 ? (
            <div className="flex flex-col gap-4">
              <Card size="sm" className="bg-muted/40">
                <CardContent className="grid grid-cols-2 gap-2 font-mono text-xs">
                  {recoveryCodes.map((c) => (
                    <span key={c}>{c}</span>
                  ))}
                </CardContent>
              </Card>
              <DialogFooter>
                <Button
                  type="button"
                  variant="outline"
                  onClick={() =>
                    copyCodes(recoveryCodes.join("\n"), "Recovery codes")
                  }
                >
                  <CopyIcon data-icon="inline-start" />
                  Copy all
                </Button>
                <Button type="button" onClick={() => setSetupOpen(false)}>
                  Done
                </Button>
              </DialogFooter>
            </div>
          ) : (
            <form onSubmit={enableTwoFactor} className="flex flex-col gap-4">
              <div className="flex justify-center">
                <div className="rounded-lg bg-white p-3 ring-1 ring-border">
                  <QRCodeSVG value={otpauthUri} size={160} />
                </div>
              </div>
              <Card size="sm" className="bg-muted/40">
                <CardContent className="flex-row items-center justify-between gap-2 text-xs">
                  <code className="truncate font-mono">{secret}</code>
                  <Button
                    type="button"
                    size="icon-sm"
                    variant="ghost"
                    aria-label="Copy secret key"
                    onClick={() => copyCodes(secret, "Secret key")}
                  >
                    <CopyIcon />
                  </Button>
                </CardContent>
              </Card>
              <FieldGroup>
                <Field>
                  <FieldLabel htmlFor="totp-verify">
                    6-digit verification code
                  </FieldLabel>
                  <Input
                    id="totp-verify"
                    required
                    inputMode="numeric"
                    placeholder="123456"
                    className="font-mono"
                    value={verifyCode}
                    onChange={(e) => setVerifyCode(e.target.value)}
                  />
                </Field>
              </FieldGroup>
              <DialogFooter>
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => setSetupOpen(false)}
                >
                  Cancel
                </Button>
                <Button type="submit" disabled={busy}>
                  {busy && <Spinner data-icon="inline-start" />}
                  Verify &amp; Enable
                </Button>
              </DialogFooter>
            </form>
          )}
        </DialogContent>
      </Dialog>

      <Dialog open={disableOpen} onOpenChange={setDisableOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Disable two-factor authentication</DialogTitle>
            <DialogDescription>
              Confirm your password and a current 2FA or recovery code.
            </DialogDescription>
          </DialogHeader>
          <form onSubmit={disableTwoFactor} className="flex flex-col gap-4">
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="dis-pw">Password</FieldLabel>
                <Input
                  id="dis-pw"
                  type="password"
                  required
                  value={disablePassword}
                  onChange={(e) => setDisablePassword(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="dis-code">
                  TOTP or recovery code
                </FieldLabel>
                <Input
                  id="dis-code"
                  required
                  className="font-mono"
                  placeholder="123456 or ABCDE-12345"
                  value={disableCode}
                  onChange={(e) => setDisableCode(e.target.value)}
                />
              </Field>
            </FieldGroup>
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => setDisableOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" variant="destructive" disabled={busy}>
                {busy && <Spinner data-icon="inline-start" />}
                Disable 2FA
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  )
}
