"use client"

import * as React from "react"
import {
  CheckIcon,
  ChevronRightIcon,
  CopyIcon,
  DownloadIcon,
  ExternalLinkIcon,
  GlobeIcon,
  RefreshCwIcon,
} from "lucide-react"

import { DomainSetupSkeleton } from "@/components/loading-states"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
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
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
  InputGroupText,
} from "@/components/ui/input-group"
import { Separator } from "@/components/ui/separator"
import { Spinner } from "@/components/ui/spinner"
import { Switch } from "@/components/ui/switch"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { Textarea } from "@/components/ui/textarea"
import { toast } from "@/components/ui/toast"
import { cn } from "@/lib/utils"
import type { DomainSettingsPublic } from "@/lib/api-types"

function cleanHost(raw: string): string {
  return raw
    .trim()
    .replace(/^https?:\/\//i, "")
    .replace(/^\*\./, "")
    .replace(/\/.*$/, "")
    .replace(/\.+$/, "")
    .toLowerCase()
}

function buildBindZoneFile(
  names: string[],
  recordType: "A" | "AAAA",
  ip: string
): string {
  const lines = [
    ";; Upberth DNS records (BIND zone format)",
    "$TTL 300",
    ...names.map((name) => `${name}.\t300\tIN\t${recordType}\t${ip}`),
    "",
  ]
  return lines.join("\n")
}

function CopyCell({ value, label }: { value: string; label: string }) {
  const [copied, setCopied] = React.useState(false)
  return (
    <Button
      type="button"
      variant="ghost"
      size="sm"
      title={`Copy ${label}`}
      onClick={() => {
        void navigator.clipboard.writeText(value)
        setCopied(true)
        window.setTimeout(() => setCopied(false), 1200)
      }}
      className="-ml-1.5 h-auto px-1.5 py-0.5 font-mono text-xs"
    >
      <span>{value}</span>
      {copied ? (
        <CheckIcon data-icon="inline-end" className="text-status-success" />
      ) : (
        <CopyIcon
          data-icon="inline-end"
          className="text-muted-foreground opacity-60 transition-opacity group-hover/button:opacity-100"
        />
      )}
    </Button>
  )
}

export function DomainSetup({
  nodeId,
  compact = false,
  primaryAction = true,
  collapsibleSummary = false,
  onChanged,
  onDirtyChange,
  onboarding,
}: {
  nodeId?: string | null
  compact?: boolean
  primaryAction?: boolean
  collapsibleSummary?: boolean
  onChanged?: (settings: DomainSettingsPublic) => void
  onDirtyChange?: (dirty: boolean) => void
  onboarding?: {
    formId: string
    onContinue: () => void
    onStatusChange: (status: "loading" | "checking" | "ready") => void
  }
}) {
  const onChangedRef = React.useRef(onChanged)
  React.useEffect(() => {
    onChangedRef.current = onChanged
  }, [onChanged])

  const [loading, setLoading] = React.useState(true)
  const [baseDomain, setBaseDomain] = React.useState("")
  const [panelDomain, setPanelDomain] = React.useState("")
  const [autoHttps, setAutoHttps] = React.useState(true)
  const [serverIp, setServerIp] = React.useState("")
  const [originCertConfigured, setOriginCertConfigured] = React.useState(false)
  const [originCertDomains, setOriginCertDomains] = React.useState("")
  const [originCertFingerprint, setOriginCertFingerprint] = React.useState<
    string | null
  >(null)
  const [originCertPem, setOriginCertPem] = React.useState("")
  const [originKeyPem, setOriginKeyPem] = React.useState("")
  const [removingOriginCert, setRemovingOriginCert] = React.useState(false)
  const [detectingIp, setDetectingIp] = React.useState(false)
  const [saving, setSaving] = React.useState(false)
  const [dirty, setDirty] = React.useState(false)
  const [error, setError] = React.useState<string | null>(null)
  const [connectEnabled, setConnectEnabled] = React.useState(false)
  const [connecting, setConnecting] = React.useState(false)
  const [expanded, setExpanded] = React.useState(false)
  const [originOpen, setOriginOpen] = React.useState(false)
  const onStatusChange = onboarding?.onStatusChange
  const alertRef = React.useRef<HTMLDivElement>(null)

  React.useEffect(() => {
    onDirtyChange?.(dirty)
    if (!dirty) return
    function warnBeforeLeaving(event: BeforeUnloadEvent) {
      event.preventDefault()
      event.returnValue = ""
    }
    window.addEventListener("beforeunload", warnBeforeLeaving)
    return () => window.removeEventListener("beforeunload", warnBeforeLeaving)
  }, [dirty, onDirtyChange])

  React.useEffect(() => {
    onStatusChange?.(
      saving ? "checking" : loading || detectingIp ? "loading" : "ready"
    )
  }, [detectingIp, loading, onStatusChange, saving])

  React.useEffect(() => {
    if (onStatusChange && error) alertRef.current?.focus()
  }, [error, onStatusChange])

  React.useEffect(() => {
    const controller = new AbortController()
    fetch("/api/upberth/domains/connect", { signal: controller.signal })
      .then((response) => (response.ok ? response.json() : null))
      .then((data) => {
        if (!controller.signal.aborted)
          setConnectEnabled(data?.enabled === true)
      })
      .catch(() => {})
    return () => controller.abort()
  }, [])

  const hydrate = React.useCallback((s: DomainSettingsPublic) => {
    setBaseDomain(s.wildcard_domain ?? "")
    setPanelDomain(s.panel_domain ?? "")
    setAutoHttps(s.panel_auto_https && s.wildcard_auto_https)
    setServerIp(s.server_public_ip ?? "")
    setOriginCertConfigured(Boolean(s.origin_cert_configured))
    setOriginCertDomains((s.origin_cert_domains ?? []).join(", "))
    setOriginCertFingerprint(s.origin_cert_fingerprint ?? null)
    setOriginCertPem("")
    setOriginKeyPem("")
    setDirty(false)
  }, [])

  const detectIp = React.useCallback(async (silent: boolean) => {
    setDetectingIp(true)
    try {
      const res = await fetch("/api/upberth/domains/detect-ip", {
        cache: "no-store",
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        if (!silent) {
          toast.add({
            type: "error",
            title: "Could not detect public IP",
            description: (data as { error?: string }).error,
          })
        }
        return
      }
      setServerIp((data as { ip: string }).ip)
      if (!silent) setDirty(true)
    } finally {
      setDetectingIp(false)
    }
  }, [])

  React.useEffect(() => {
    let active = true
    ;(async () => {
      try {
        const res = await fetch("/api/upberth/domains/settings", {
          cache: "no-store",
        })
        if (!res.ok || !active) return
        const data = (await res.json()) as DomainSettingsPublic
        hydrate(data)
        onChangedRef.current?.(data)
        if (!data.server_public_ip) void detectIp(true)
      } finally {
        if (active) setLoading(false)
      }
    })()
    return () => {
      active = false
    }
  }, [hydrate, detectIp])

  async function handleSave(e: React.FormEvent) {
    e.preventDefault()
    if (saving || (onboarding && detectingIp)) return
    setSaving(true)
    onStatusChange?.("checking")
    setError(null)
    try {
      const settings = {
        panel_domain: onboarding ? panel : panelDomain.trim(),
        panel_auto_https: autoHttps,
        wildcard_domain: onboarding ? base : baseDomain.trim(),
        wildcard_auto_https: autoHttps,
        server_public_ip: ip,
        reconcile_node_id: nodeId ?? null,
        ...(!onboarding
          ? {
              origin_cert_domains: originCertDomains.trim(),
              ...(originCertPem.trim() || originKeyPem.trim()
                ? {
                    origin_cert_pem: originCertPem.trim(),
                    origin_key_pem: originKeyPem.trim(),
                  }
                : {}),
            }
          : {}),
      }
      let proxied = false
      if (onboarding) {
        const check = await fetch("/api/upberth/domains/verify", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(settings),
        })
        const result = await check.json().catch(() => ({}))
        if (!check.ok) {
          setError(result.error ?? "Could not check DNS. Try again.")
          return
        }
        proxied = result.proxied === true
      }
      const res = await fetch("/api/upberth/domains/settings", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(settings),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        setError(
          (data as { error?: string }).error ?? "Failed to save domain settings"
        )
        return
      }
      const saved = data as {
        settings: DomainSettingsPublic
        reconciled_routes: number | null
        reconcile_error: string | null
      }
      hydrate(saved.settings)
      onChangedRef.current?.(saved.settings)
      if (saved.reconcile_error) {
        toast.add({
          type: "error",
          title: "Domains saved, proxy sync failed",
          description: saved.reconcile_error,
        })
      } else {
        toast.add({
          type: "success",
          title: onboarding ? "DNS checked and domains saved" : "Domains saved",
          description: proxied
            ? "Cloudflare proxy detected. Confirm the origin IP in Cloudflare."
            : saved.reconciled_routes != null
              ? `Synced ${saved.reconciled_routes} route(s) to Caddy.`
              : undefined,
        })
      }
      onboarding?.onContinue()
    } catch {
      setError("Could not finish domain setup. Try again.")
    } finally {
      setSaving(false)
      onStatusChange?.("ready")
    }
  }

  async function handleRemoveOriginCert() {
    if (saving || removingOriginCert) return
    setRemovingOriginCert(true)
    setError(null)
    try {
      const res = await fetch("/api/upberth/domains/settings", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          clear_origin_cert: true,
          reconcile_node_id: nodeId ?? null,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        setError(
          (data as { error?: string }).error ??
            "Failed to remove Origin CA certificate"
        )
        return
      }
      const saved = data as {
        settings: DomainSettingsPublic
        reconcile_error: string | null
      }
      hydrate(saved.settings)
      onChangedRef.current?.(saved.settings)
      if (saved.reconcile_error) {
        toast.add({
          type: "error",
          title: "Certificate removed, proxy sync failed",
          description: saved.reconcile_error,
        })
      } else {
        toast.add({
          type: "success",
          title: "Origin CA certificate removed",
        })
      }
    } finally {
      setRemovingOriginCert(false)
    }
  }

  const base = cleanHost(baseDomain)
  const panel = cleanHost(panelDomain)
  const scheme = autoHttps ? "https" : "http"
  const ip = serverIp.trim()
  const recordType: "A" | "AAAA" = ip.includes(":") ? "AAAA" : "A"

  // The wildcard record already covers a panel domain living under the base domain.
  const panelCoveredByWildcard = Boolean(
    base && panel && panel.endsWith(`.${base}`)
  )
  const dnsRows: string[] = []
  if (base) dnsRows.push(`*.${base}`)
  if (panel && !panelCoveredByWildcard) dnsRows.push(panel)

  async function connectDomain(service: "wildcard" | "panel") {
    const tab = window.open("about:blank", "_blank")
    if (tab) tab.opener = null
    setConnecting(true)
    try {
      const response = await fetch("/api/upberth/domains/connect", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          service,
          draft: onboarding
            ? { hostname: service === "wildcard" ? base : panel, ip }
            : undefined,
        }),
      })
      const data = await response.json()
      if (!response.ok)
        throw new Error(data.error ?? "Cloudflare approval is unavailable.")
      if (tab && !tab.closed) {
        tab.location.replace(data.url)
      } else {
        window.location.assign(data.url)
      }
    } catch (cause) {
      tab?.close()
      toast.add({
        type: "error",
        title: "Could not connect to Cloudflare",
        description: cause instanceof Error ? cause.message : undefined,
      })
    } finally {
      setConnecting(false)
    }
  }

  function downloadZoneFile() {
    if (!ip || dnsRows.length === 0) return
    const slug = (base || panel || "upberth").replace(/[^a-z0-9.-]/gi, "-")
    const filename = `${slug}-dns.txt`
    const content = buildBindZoneFile(dnsRows, recordType, ip)
    const blob = new Blob([content], { type: "text/plain;charset=utf-8" })
    const url = URL.createObjectURL(blob)
    const a = document.createElement("a")
    a.href = url
    a.download = filename
    document.body.appendChild(a)
    a.click()
    a.remove()
    window.setTimeout(() => URL.revokeObjectURL(url), 1000)

    toast.add({
      type: "success",
      title: `Downloaded ${filename}`,
      description:
        "Upload this BIND zone file in your DNS provider's Import dialog.",
    })
  }

  if (loading) {
    return <DomainSetupSkeleton compact={compact} showSubmit={!onboarding} />
  }

  const hasConfiguredDomain = Boolean(base || panel)
  const showCollapsed =
    collapsibleSummary &&
    !onboarding &&
    hasConfiguredDomain &&
    !expanded &&
    !dirty &&
    !error

  if (showCollapsed) {
    return (
      <Card size="sm">
        <CardHeader className="items-center">
          <div className="flex min-w-0 flex-col gap-1">
            <CardTitle className="flex flex-wrap items-center gap-2 text-sm">
              <GlobeIcon className="size-4 shrink-0 text-muted-foreground" />
              <span>Domains</span>
              <Badge variant="secondary" className="font-normal">
                {autoHttps ? "Auto-HTTPS" : "HTTP"}
              </Badge>
              {originCertConfigured && (
                <Badge variant="outline" className="font-normal">
                  Origin CA
                </Badge>
              )}
            </CardTitle>
            <CardDescription className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-xs">
              {base && <span>*.{base}</span>}
              {panel && (
                <span>
                  {scheme}://{panel}
                </span>
              )}
              {ip && <span>{ip}</span>}
            </CardDescription>
          </div>
          <CardAction className="row-span-1 self-center">
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => setExpanded(true)}
            >
              Configure
            </Button>
          </CardAction>
        </CardHeader>
      </Card>
    )
  }

  return (
    <form
      id={onboarding?.formId}
      onSubmit={handleSave}
      className="flex flex-col gap-4"
    >
      {error && (
        <Alert
          ref={alertRef}
          tabIndex={onboarding ? -1 : undefined}
          variant="destructive"
        >
          <AlertTitle>
            {onboarding ? "Domain setup incomplete" : "Invalid domain"}
          </AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}

      <Card>
        <CardHeader>
          <CardTitle>Domains</CardTitle>
          <CardDescription>
            Point one wildcard record at this server, then assign subdomains per
            application.
          </CardDescription>
          {!onboarding && (
            <CardAction className="flex items-center gap-2">
              {collapsibleSummary && hasConfiguredDomain && !dirty && (
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  onClick={() => setExpanded(false)}
                >
                  Done
                </Button>
              )}
              <Button
                type="submit"
                size="sm"
                variant={primaryAction && dirty ? "default" : "outline"}
                disabled={saving || !dirty}
              >
                {saving && <Spinner data-icon="inline-start" />}
                {saving ? "Saving…" : "Save"}
              </Button>
            </CardAction>
          )}
        </CardHeader>

        <CardContent className="gap-5">
          <fieldset disabled={saving} className="flex min-w-0 flex-col gap-5">
            <div className="flex flex-col gap-4">
              <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-[minmax(0,1fr)_minmax(13rem,1.3fr)_minmax(0,1fr)]">
                <Field>
                  <FieldLabel htmlFor="domain-base" className="min-h-5">
                    Apps domain
                  </FieldLabel>
                  <InputGroup>
                    <InputGroupAddon>
                      <InputGroupText className="font-mono text-xs">
                        *.
                      </InputGroupText>
                    </InputGroupAddon>
                    <InputGroupInput
                      id="domain-base"
                      placeholder="example.com"
                      className="font-mono"
                      value={baseDomain}
                      onChange={(e) => {
                        const next = e.target.value
                        const prevAuto = `upberth.${cleanHost(baseDomain)}`
                        const nextBase = cleanHost(next)
                        setBaseDomain(next)
                        // Suggest upberth.<base> unless the user wrote their own panel domain
                        if (
                          nextBase.includes(".") &&
                          (!panelDomain.trim() ||
                            panelDomain.trim() === prevAuto)
                        ) {
                          setPanelDomain(`upberth.${nextBase}`)
                        }
                        setDirty(true)
                      }}
                    />
                  </InputGroup>
                  <FieldDescription>
                    Apps use{" "}
                    <span className="font-mono">
                      &lt;name&gt;.{base || "example.com"}
                    </span>
                  </FieldDescription>
                </Field>

                <Field>
                  <FieldLabel
                    htmlFor="domain-panel"
                    className="min-h-5 flex-nowrap whitespace-nowrap"
                  >
                    Upberth panel{" "}
                    <Badge variant="outline" className="shrink-0 font-normal">
                      Recommended
                    </Badge>
                  </FieldLabel>
                  <Input
                    id="domain-panel"
                    placeholder={
                      base ? `upberth.${base}` : "upberth.example.com"
                    }
                    className="font-mono"
                    value={panelDomain}
                    onChange={(e) => {
                      setPanelDomain(e.target.value)
                      setDirty(true)
                    }}
                  />
                  <FieldDescription>
                    {panel ? (
                      `Dashboard at ${scheme}://${panel}`
                    ) : base ? (
                      <span className="text-status-warning">
                        Needed for HTTPS dashboard and GitHub webhooks.
                      </span>
                    ) : (
                      "Serve this dashboard on its own HTTPS address."
                    )}
                  </FieldDescription>
                </Field>

                <Field>
                  <FieldLabel htmlFor="domain-server-ip" className="min-h-5">
                    Server IP
                  </FieldLabel>
                  <InputGroup>
                    <InputGroupInput
                      id="domain-server-ip"
                      placeholder="203.0.113.10"
                      className="font-mono"
                      value={serverIp}
                      onChange={(e) => {
                        setServerIp(e.target.value)
                        setDirty(true)
                      }}
                    />
                    <InputGroupAddon align="inline-end">
                      <InputGroupButton
                        type="button"
                        size="icon-sm"
                        title="Detect public IP"
                        aria-label="Detect public IP"
                        disabled={detectingIp || saving}
                        onClick={() => void detectIp(false)}
                      >
                        {detectingIp ? <Spinner /> : <RefreshCwIcon />}
                      </InputGroupButton>
                    </InputGroupAddon>
                  </InputGroup>
                  <FieldDescription>
                    Public IPv4 or IPv6 for your {recordType} record.
                  </FieldDescription>
                </Field>
              </div>

              <Field orientation="horizontal" className="w-fit">
                <Switch
                  id="domain-auto-https"
                  checked={autoHttps}
                  onCheckedChange={(v) => {
                    setAutoHttps(Boolean(v))
                    setDirty(true)
                  }}
                />
                <FieldLabel
                  htmlFor="domain-auto-https"
                  className="cursor-pointer font-normal"
                >
                  Automatic HTTPS
                </FieldLabel>
              </Field>
            </div>

            {dnsRows.length > 0 && (
              <>
                <Separator />
                <div className="flex flex-col gap-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-col gap-0.5">
                      <h3 className="text-sm font-medium">DNS records</h3>
                      <p className="text-xs text-muted-foreground">
                        Add at your DNS provider, or connect with Cloudflare.
                      </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                      {dnsRows.map((name) => (
                        <Button
                          key={name}
                          type="button"
                          size="sm"
                          variant="outline"
                          disabled={
                            !connectEnabled ||
                            !ip ||
                            (!onboarding && dirty) ||
                            detectingIp ||
                            saving ||
                            connecting
                          }
                          onClick={() =>
                            void connectDomain(
                              name.startsWith("*.") ? "wildcard" : "panel"
                            )
                          }
                        >
                          {dnsRows.length < 2
                            ? "Connect with Cloudflare"
                            : name.startsWith("*.")
                              ? "Connect wildcard"
                              : "Connect panel"}
                          <ExternalLinkIcon data-icon="inline-end" />
                        </Button>
                      ))}
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={!ip}
                        onClick={downloadZoneFile}
                      >
                        <DownloadIcon data-icon="inline-start" />
                        Zone file (.txt)
                      </Button>
                    </div>
                  </div>

                  <Table>
                    <TableHeader>
                      <TableRow>
                        <TableHead className="w-20">Type</TableHead>
                        <TableHead>Name</TableHead>
                        <TableHead>Value</TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {dnsRows.map((name) => (
                        <TableRow key={name}>
                          <TableCell>
                            <Badge
                              variant="outline"
                              className="font-mono text-xs"
                            >
                              {recordType}
                            </Badge>
                          </TableCell>
                          <TableCell>
                            <CopyCell value={name} label="name" />
                          </TableCell>
                          <TableCell>
                            {ip ? (
                              <CopyCell value={ip} label="server IP" />
                            ) : (
                              <span className="font-mono text-xs text-muted-foreground">
                                {detectingIp
                                  ? "Detecting…"
                                  : "Enter server IP above"}
                              </span>
                            )}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>

                  <p className="text-xs text-muted-foreground">
                    {!connectEnabled
                      ? "Domain Connect is unavailable. Use the DNS records above or download the zone file."
                      : !ip || (!onboarding && dirty)
                        ? onboarding
                          ? "Enter a server IP to connect with Cloudflare."
                          : "Save changes before connecting with Cloudflare."
                        : "Cloudflare: use DNS only (grey cloud) for Auto-HTTPS, or Proxied (orange cloud) with Origin CA below."}
                  </p>
                </div>
              </>
            )}

            {!onboarding && (
              <>
                <Separator />
                <Collapsible
                  open={originOpen}
                  onOpenChange={setOriginOpen}
                  className="flex flex-col gap-4"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <CollapsibleTrigger className="group flex items-center gap-2 text-left text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring rounded-sm">
                      <ChevronRightIcon
                        aria-hidden="true"
                        className={cn(
                          "size-4 shrink-0 text-muted-foreground transition-transform",
                          originOpen && "rotate-90"
                        )}
                      />
                      <span>Cloudflare Origin CA (Full strict)</span>
                      <Badge
                        variant={originCertConfigured ? "default" : "outline"}
                        className="font-normal"
                      >
                        {originCertConfigured ? "Configured" : "Not configured"}
                      </Badge>
                    </CollapsibleTrigger>
                    {originCertConfigured && (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={removingOriginCert || saving}
                        onClick={() => void handleRemoveOriginCert()}
                      >
                        {removingOriginCert && (
                          <Spinner data-icon="inline-start" />
                        )}
                        {removingOriginCert ? "Removing…" : "Remove certificate"}
                      </Button>
                    )}
                  </div>

                  <CollapsibleContent className="flex flex-col gap-4">
                    <p className="text-xs text-muted-foreground">
                      Create a 15-year cert in Cloudflare → SSL/TLS → Origin
                      Server, set encryption mode to Full (strict), and keep DNS
                      records Proxied (orange cloud). The private key is
                      encrypted at rest and never shown again.
                    </p>

                    {originCertConfigured && originCertFingerprint && (
                      <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                        <span>SHA-256:</span>
                        <span className="font-mono text-foreground">
                          {originCertFingerprint.slice(0, 16)}…
                        </span>
                      </div>
                    )}

                    <Field>
                      <FieldLabel htmlFor="origin-cert-domains">
                        Covered domains (optional)
                      </FieldLabel>
                      <Input
                        id="origin-cert-domains"
                        placeholder={
                          base
                            ? `${base}, *.${base}`
                            : panel || "example.com, *.example.com"
                        }
                        className="font-mono text-xs"
                        value={originCertDomains}
                        onChange={(e) => {
                          setOriginCertDomains(e.target.value)
                          setDirty(true)
                        }}
                      />
                      <FieldDescription>
                        Comma-separated hostnames or wildcards. Leave blank to
                        cover your configured apps and panel domains.
                      </FieldDescription>
                    </Field>

                    <div className="grid gap-4 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="origin-cert-pem">
                          Origin Certificate (PEM)
                        </FieldLabel>
                        <Textarea
                          id="origin-cert-pem"
                          rows={5}
                          spellCheck={false}
                          placeholder={
                            originCertConfigured
                              ? "Paste new certificate PEM to replace…"
                              : "-----BEGIN CERTIFICATE-----"
                          }
                          className="font-mono text-xs"
                          value={originCertPem}
                          onChange={(e) => {
                            setOriginCertPem(e.target.value)
                            setDirty(true)
                          }}
                        />
                      </Field>

                      <Field>
                        <FieldLabel htmlFor="origin-key-pem">
                          Private Key (PEM)
                        </FieldLabel>
                        <Textarea
                          id="origin-key-pem"
                          rows={5}
                          spellCheck={false}
                          placeholder={
                            originCertConfigured
                              ? "Paste new private key PEM to replace…"
                              : "-----BEGIN PRIVATE KEY-----"
                          }
                          className="font-mono text-xs"
                          value={originKeyPem}
                          onChange={(e) => {
                            setOriginKeyPem(e.target.value)
                            setDirty(true)
                          }}
                        />
                      </Field>
                    </div>
                  </CollapsibleContent>
                </Collapsible>
              </>
            )}
          </fieldset>
        </CardContent>
      </Card>
    </form>
  )
}
