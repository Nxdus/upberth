"use client"

import * as React from "react"
import {
  AlertTriangleIcon,
  CopyIcon,
  ExternalLinkIcon,
  RefreshCwIcon,
  ShieldIcon,
  Trash2Icon,
} from "lucide-react"

import { RouteQrButton } from "@/components/route-qr-button"
import { StatusIndicator } from "@/components/status-indicator"
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card } from "@/components/ui/card"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"
import type {
  ApplicationRecord,
  AppSidecarView,
  TailscaleProtocol,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

type SidecarComposeService = { name: string; ports: number[] }

const FUNNEL_PORTS = [443, 8443, 10000] as const

export function AppTailscaleSidecarCard({
  app,
  node,
  services,
}: {
  app: Pick<ApplicationRecord, "id" | "slug" | "container_port" | "node_id">
  node?: NodeSnapshot | null
  services?: SidecarComposeService[]
}) {
  const [open, setOpen] = React.useState(false)
  const [view, setView] = React.useState<AppSidecarView | null>(null)
  const [loading, setLoading] = React.useState(false)
  const [saving, setSaving] = React.useState(false)
  const [removing, setRemoving] = React.useState(false)
  const [confirmRemoveOpen, setConfirmRemoveOpen] = React.useState(false)

  const [hostname, setHostname] = React.useState(app.slug)
  const [targetPort, setTargetPort] = React.useState(String(app.container_port))
  const [listenPort, setListenPort] = React.useState("443")
  const [protocol, setProtocol] = React.useState<TailscaleProtocol>("https")
  const [funnel, setFunnel] = React.useState(false)
  const [composeService, setComposeService] = React.useState("")
  const [authKey, setAuthKey] = React.useState("")

  const applyView = React.useCallback((data: AppSidecarView) => {
    setView(data)
    if (data.config) {
      setHostname(data.config.hostname)
      setTargetPort(String(data.config.target_port))
      setListenPort(String(data.config.listen_port))
      setProtocol(data.config.protocol)
      setFunnel(data.config.funnel)
      setComposeService(data.config.compose_service ?? "")
    }
  }, [])

  const loadSidecar = React.useCallback(async () => {
    setLoading(true)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/tailscale-sidecar`,
        { cache: "no-store" }
      )
      if (!res.ok) return
      applyView((await res.json()) as AppSidecarView)
    } finally {
      setLoading(false)
    }
  }, [app.id, applyView])

  React.useEffect(() => {
    let active = true
    fetch(`/api/upberth/applications/${app.id}/tailscale-sidecar`, {
      cache: "no-store",
    })
      .then((res) => (res.ok ? (res.json() as Promise<AppSidecarView>) : null))
      .then((data) => {
        if (active && data) applyView(data)
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [app.id, applyView])

  const config = view?.config ?? null
  const status = view?.status ?? null
  const dnsName = status?.dns_name?.replace(/\.$/, "") ?? null
  const tailnetSuffix = node?.metrics?.tailscale?.dns_name
    ? node.metrics.tailscale.dns_name
        .replace(/\.$/, "")
        .split(".")
        .slice(1)
        .join(".")
    : null
  const previewPort = Number(listenPort) || 443
  const previewUrl =
    protocol === "tcp"
      ? dnsName
        ? `tcp://${dnsName}:${previewPort}`
        : tailnetSuffix
          ? `tcp://${hostname || app.slug}.${tailnetSuffix}:${previewPort}`
          : null
      : dnsName
        ? `https://${dnsName}${previewPort !== 443 ? `:${previewPort}` : ""}`
        : tailnetSuffix
          ? `https://${hostname || app.slug}.${tailnetSuffix}${previewPort !== 443 ? `:${previewPort}` : ""}`
          : null

  async function handleSave(e: React.FormEvent) {
    e.preventDefault()
    if (saving) return
    const parsedTarget = Number(targetPort)
    const parsedListen = Number(listenPort)
    if (!hostname.trim()) {
      toast.add({ type: "error", title: "Enter a hostname" })
      return
    }
    if (
      !Number.isInteger(parsedTarget) ||
      parsedTarget < 1 ||
      parsedTarget > 65535
    ) {
      toast.add({ type: "error", title: "Enter a valid target port" })
      return
    }
    if (
      !Number.isInteger(parsedListen) ||
      parsedListen < 1 ||
      parsedListen > 65535
    ) {
      toast.add({ type: "error", title: "Enter a valid listen port" })
      return
    }

    setSaving(true)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/tailscale-sidecar`,
        {
          method: "PUT",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            hostname: hostname.trim().toLowerCase(),
            target_port: parsedTarget,
            listen_port: parsedListen,
            compose_service: services ? composeService || undefined : undefined,
            funnel,
            protocol,
            auth_key: authKey.trim() || undefined,
          }),
        }
      )
      const data = (await res.json().catch(() => ({}))) as Partial<
        AppSidecarView & { error?: string }
      >
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to configure Tailscale sidecar",
          description: data.error ?? undefined,
        })
        return
      }
      setAuthKey("")
      setView(data as AppSidecarView)
      if (data.error) {
        toast.add({
          type: "error",
          title: "Sidecar saved, but needs attention",
          description: data.error,
        })
      } else if (data.status?.auth_url && !data.status.connected) {
        toast.add({
          type: "success",
          title: "Sidecar started — login required",
          description: "Open the login URL to join your tailnet.",
        })
      } else {
        toast.add({
          type: "success",
          title: "Tailscale sidecar active",
          description: data.status?.dns_name ?? hostname,
        })
        setOpen(false)
      }
    } finally {
      setSaving(false)
    }
  }

  async function handleRemove() {
    if (removing) return
    setRemoving(true)
    try {
      const res = await fetch(
        `/api/upberth/applications/${app.id}/tailscale-sidecar?purge_state=false`,
        { method: "DELETE" }
      )
      if (!res.ok) {
        toast.add({ type: "error", title: "Failed to remove sidecar" })
        return
      }
      setView({ config: null, status: null })
      setConfirmRemoveOpen(false)
      setOpen(false)
      toast.add({ type: "success", title: "Tailscale sidecar removed" })
    } finally {
      setRemoving(false)
    }
  }

  return (
    <>
      <Card className="px-4 py-3">
        <div className="flex items-center justify-between gap-3">
          <div className="flex min-w-0 flex-1 items-center gap-2.5">
            <ShieldIcon className="size-4 shrink-0 text-muted-foreground" />
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <span className="truncate text-xs font-medium">
                  Dedicated Tailscale
                </span>
                {status ? (
                  <StatusIndicator
                    status={
                      status.connected && status.serving !== false
                        ? "online"
                        : status.running
                          ? "degraded"
                          : "offline"
                    }
                    label={
                      status.connected
                        ? status.serving === false
                          ? "Not serving"
                          : "Connected"
                        : status.backend_state ||
                          (status.running ? "Needs login" : "Stopped")
                    }
                  />
                ) : config ? (
                  <Badge variant="outline">Configured</Badge>
                ) : (
                  <Badge variant="outline" className="text-muted-foreground">
                    Optional
                  </Badge>
                )}
              </div>
              <p className="truncate text-xs text-muted-foreground">
                {config && previewUrl ? (
                  <span className="font-mono">{previewUrl}</span>
                ) : (
                  "Give this app its own *.ts.net hostname via a sidecar container."
                )}
              </p>
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-1.5">
            {config && previewUrl && (
              <>
                <Button
                  type="button"
                  size="icon-xs"
                  variant="ghost"
                  aria-label="Copy sidecar URL"
                  onClick={async () => {
                    try {
                      await navigator.clipboard.writeText(previewUrl)
                      toast.add({ type: "success", title: "URL copied" })
                    } catch {
                      toast.add({
                        type: "error",
                        title: "Could not copy to clipboard",
                      })
                    }
                  }}
                >
                  <CopyIcon />
                </Button>
                {protocol === "https" && status?.connected && dnsName && (
                  <>
                    <RouteQrButton
                      url={previewUrl}
                      label={`${hostname} (Tailscale)`}
                    />
                    <a
                      href={previewUrl}
                      target="_blank"
                      rel="noopener noreferrer"
                      aria-label="Open sidecar URL"
                      className="inline-flex size-6 items-center justify-center text-muted-foreground hover:text-foreground"
                    >
                      <ExternalLinkIcon className="size-3.5" />
                    </a>
                  </>
                )}
                <Button
                  type="button"
                  size="icon-xs"
                  variant="ghost"
                  disabled={loading}
                  aria-label="Refresh sidecar status"
                  onClick={() => void loadSidecar()}
                >
                  <RefreshCwIcon
                    className={loading ? "animate-spin" : undefined}
                  />
                </Button>
              </>
            )}
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => setOpen(true)}
            >
              {config ? "Manage" : "Configure"}
            </Button>
          </div>
        </div>
      </Card>

      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>Dedicated Tailscale Hostname</DialogTitle>
            <DialogDescription>
              Runs a <code className="font-mono">tailscale/tailscale</code>{" "}
              sidecar container so this app gets its own{" "}
              <code className="font-mono">*.ts.net</code> hostname.
            </DialogDescription>
          </DialogHeader>

          <form onSubmit={handleSave} className="flex flex-col gap-4">
            {view?.error && (
              <Alert variant="destructive">
                <AlertTriangleIcon />
                <AlertTitle>Sidecar error</AlertTitle>
                <AlertDescription>{view.error}</AlertDescription>
              </Alert>
            )}

            {status?.connected && status.serving === false && (
              <Alert>
                <AlertTriangleIcon />
                <AlertTitle>Connected, not serving yet</AlertTitle>
                <AlertDescription>
                  Click <strong>Update Sidecar</strong> to apply the{" "}
                  <code className="font-mono">tailscale serve</code> rule inside
                  this container.
                </AlertDescription>
              </Alert>
            )}

            {status?.auth_url && !status.connected && (
              <Alert>
                <AlertTriangleIcon />
                <AlertTitle>Login required</AlertTitle>
                <AlertDescription className="flex flex-wrap items-center gap-2">
                  <span>Authorize this sidecar node in your tailnet:</span>
                  <a
                    href={status.auth_url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="inline-flex items-center gap-1 font-medium underline"
                  >
                    Open login URL
                    <ExternalLinkIcon className="size-3" />
                  </a>
                </AlertDescription>
              </Alert>
            )}

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-[minmax(0,1fr)_6.5rem_6.5rem]">
              <Field>
                <FieldLabel htmlFor="ts-sidecar-host">Hostname</FieldLabel>
                <Input
                  id="ts-sidecar-host"
                  placeholder={app.slug}
                  className="font-mono"
                  value={hostname}
                  disabled={saving}
                  onChange={(e) => setHostname(e.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="ts-sidecar-port">Listen</FieldLabel>
                {funnel ? (
                  <Select
                    value={String(previewPort)}
                    onValueChange={(v) => setListenPort(v ?? "443")}
                    disabled={saving}
                  >
                    <SelectTrigger
                      id="ts-sidecar-port"
                      className="w-full font-mono"
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        {FUNNEL_PORTS.map((p) => (
                          <SelectItem key={p} value={String(p)}>
                            :{p}
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                ) : (
                  <Input
                    id="ts-sidecar-port"
                    type="number"
                    min={1}
                    max={65535}
                    className="font-mono"
                    value={listenPort}
                    disabled={saving}
                    onChange={(e) => setListenPort(e.target.value)}
                  />
                )}
              </Field>
              <Field>
                <FieldLabel htmlFor="ts-sidecar-target">Target</FieldLabel>
                <Input
                  id="ts-sidecar-target"
                  type="number"
                  min={1}
                  max={65535}
                  className="font-mono"
                  value={targetPort}
                  disabled={saving}
                  onChange={(e) => setTargetPort(e.target.value)}
                />
              </Field>
            </div>

            {services && (
              <Field>
                <FieldLabel htmlFor="ts-sidecar-service">
                  Compose service
                </FieldLabel>
                <Select
                  value={composeService || null}
                  onValueChange={(v) => {
                    setComposeService(v ?? "")
                    const ports = services.find((s) => s.name === v)?.ports
                    if (ports?.length === 1) setTargetPort(String(ports[0]))
                  }}
                  disabled={saving}
                >
                  <SelectTrigger id="ts-sidecar-service" className="w-full">
                    <SelectValue placeholder="Select service" />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      {services.map((s) => (
                        <SelectItem key={s.name} value={s.name}>
                          {s.name}
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </Field>
            )}

            <div className="flex flex-wrap items-center gap-2">
              <div className="inline-flex border bg-muted/40 p-0.5">
                <button
                  type="button"
                  aria-pressed={protocol === "https"}
                  disabled={saving}
                  onClick={() => setProtocol("https")}
                  className={cn(
                    "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                    protocol === "https"
                      ? "bg-background text-foreground shadow-xs"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  HTTPS
                </button>
                <button
                  type="button"
                  aria-pressed={protocol === "tcp"}
                  disabled={saving}
                  onClick={() => setProtocol("tcp")}
                  className={cn(
                    "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                    protocol === "tcp"
                      ? "bg-background text-foreground shadow-xs"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  TCP
                </button>
              </div>
              <div className="inline-flex border bg-muted/40 p-0.5">
                <button
                  type="button"
                  aria-pressed={!funnel}
                  disabled={saving}
                  onClick={() => setFunnel(false)}
                  className={cn(
                    "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                    !funnel
                      ? "bg-background text-foreground shadow-xs"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  Tailnet Private
                </button>
                <button
                  type="button"
                  aria-pressed={funnel}
                  disabled={saving}
                  onClick={() => {
                    setFunnel(true)
                    if (
                      !(FUNNEL_PORTS as readonly number[]).includes(previewPort)
                    ) {
                      setListenPort("443")
                    }
                  }}
                  className={cn(
                    "px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50",
                    funnel
                      ? "bg-background text-foreground shadow-xs"
                      : "text-muted-foreground hover:text-foreground"
                  )}
                >
                  Public Funnel
                </button>
              </div>
            </div>

            <Field>
              <FieldLabel htmlFor="ts-sidecar-authkey">
                Auth key (optional, never stored)
              </FieldLabel>
              <Input
                id="ts-sidecar-authkey"
                type="password"
                placeholder="tskey-auth-..."
                className="font-mono"
                value={authKey}
                disabled={saving}
                onChange={(e) => setAuthKey(e.target.value)}
              />
            </Field>

            {previewUrl && (
              <div className="border bg-muted/30 px-3 py-2 font-mono text-xs text-muted-foreground">
                {previewUrl}
              </div>
            )}

            <DialogFooter className="sm:justify-between">
              {config ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={removing || saving}
                  onClick={() => setConfirmRemoveOpen(true)}
                >
                  {removing ? (
                    <Spinner data-icon="inline-start" />
                  ) : (
                    <Trash2Icon data-icon="inline-start" />
                  )}
                  Remove
                </Button>
              ) : (
                <span />
              )}
              <div className="flex items-center gap-2">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={() => setOpen(false)}
                >
                  Cancel
                </Button>
                <Button
                  type="submit"
                  size="sm"
                  disabled={
                    saving ||
                    !app.node_id ||
                    (Boolean(services) && !composeService)
                  }
                >
                  {saving && <Spinner data-icon="inline-start" />}
                  {config ? "Update Sidecar" : "Start Sidecar"}
                </Button>
              </div>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <AlertDialog
        open={confirmRemoveOpen}
        onOpenChange={(next) => {
          if (!next && !removing) setConfirmRemoveOpen(false)
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove Tailscale sidecar?</AlertDialogTitle>
            <AlertDialogDescription>
              The dedicated sidecar container for{" "}
              <code className="font-mono">{hostname}</code> will be stopped and
              removed. Its Tailscale login state is kept if you reconfigure it
              later.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel size="sm" disabled={removing}>
              Cancel
            </AlertDialogCancel>
            <Button
              size="sm"
              variant="destructive"
              disabled={removing}
              onClick={() => void handleRemove()}
            >
              {removing && <Spinner data-icon="inline-start" />}
              {removing ? "Removing…" : "Remove Sidecar"}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}
