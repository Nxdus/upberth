"use client"

import * as React from "react"
import {
  CheckIcon,
  CopyIcon,
  DownloadIcon,
  ExternalLinkIcon,
  RefreshCwIcon,
} from "lucide-react"

import { DomainSetupSkeleton } from "@/components/loading-states"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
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
import { toast } from "@/components/ui/toast"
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
    <button
      type="button"
      title={`Copy ${label}`}
      onClick={() => {
        void navigator.clipboard.writeText(value)
        setCopied(true)
        window.setTimeout(() => setCopied(false), 1200)
      }}
      className="group inline-flex items-center gap-1.5 text-left font-mono text-xs hover:text-foreground"
    >
      <span>{value}</span>
      {copied ? (
        <CheckIcon className="size-3 text-[var(--status-success)]" />
      ) : (
        <CopyIcon className="size-3 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100" />
      )}
    </button>
  )
}

function IpCell({
  value,
  detecting,
  onChange,
  onDetect,
}: {
  value: string
  detecting: boolean
  onChange: (next: string) => void
  onDetect: () => void
}) {
  const [editing, setEditing] = React.useState(false)
  const [draft, setDraft] = React.useState(value)
  const [copied, setCopied] = React.useState(false)

  function startEdit() {
    setDraft(value)
    setEditing(true)
  }

  function commit() {
    const next = draft.trim()
    if (next && next !== value) onChange(next)
    setEditing(false)
  }

  if (editing) {
    return (
      <div className="flex items-center gap-1.5">
        <Input
          autoFocus
          value={draft}
          placeholder="203.0.113.10"
          className="h-7 w-44 font-mono text-xs"
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault()
              commit()
            } else if (e.key === "Escape") {
              e.preventDefault()
              setEditing(false)
            }
          }}
        />
        <Button
          type="button"
          size="icon-xs"
          variant="ghost"
          title="Detect public IP"
          // mousedown fires before the input blur, so detect wins over commit
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            onDetect()
            setEditing(false)
          }}
        >
          <RefreshCwIcon />
        </Button>
      </div>
    )
  }

  if (!value) {
    return (
      <button
        type="button"
        onClick={startEdit}
        className="font-mono text-xs text-muted-foreground hover:text-foreground"
      >
        {detecting ? "Detecting…" : "Enter server IP"}
      </button>
    )
  }

  return (
    <div className="flex items-center gap-1.5">
      <button
        type="button"
        title="Click to copy server IP"
        onClick={() => {
          void navigator.clipboard.writeText(value)
          setCopied(true)
          window.setTimeout(() => setCopied(false), 1200)
        }}
        className="group inline-flex items-center gap-1.5 font-mono text-xs hover:text-foreground"
      >
        <span className={detecting ? "animate-pulse" : undefined}>{value}</span>
        {copied ? (
          <CheckIcon className="size-3 text-[var(--status-success)]" />
        ) : (
          <CopyIcon className="size-3 text-muted-foreground opacity-60 transition-opacity group-hover:opacity-100" />
        )}
      </button>
      <button
        type="button"
        onClick={startEdit}
        className="text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline focus-visible:ring-1 focus-visible:ring-ring focus-visible:outline-none"
      >
        Edit
      </button>
    </div>
  )
}

export function DomainSetup({
  nodeId,
  compact = false,
  primaryAction = true,
  onChanged,
  onDirtyChange,
  onboarding,
}: {
  nodeId?: string | null
  compact?: boolean
  primaryAction?: boolean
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

  return (
    <form
      id={onboarding?.formId}
      onSubmit={handleSave}
      className="flex flex-col gap-5"
    >
      {!compact && (
        <div className="flex flex-col gap-1">
          <h2 className="font-heading text-sm font-medium">Domains</h2>
          <p className="text-xs text-muted-foreground">
            Point one wildcard record at this server, then choose each
            application&apos;s subdomain from its own Domains tab.
          </p>
        </div>
      )}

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

      <fieldset disabled={saving} className="flex min-w-0 flex-col gap-5">
        <section className="flex flex-col gap-4 border p-4">
          <div className="text-xs font-medium">Your domain</div>

          <div className="grid gap-4 sm:grid-cols-2">
            <Field>
              <FieldLabel htmlFor="domain-base">Apps domain</FieldLabel>
              <div className="flex items-center">
                <span className="flex h-8 items-center border border-r-0 bg-muted px-2 font-mono text-xs text-muted-foreground">
                  *.
                </span>
                <Input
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
                      (!panelDomain.trim() || panelDomain.trim() === prevAuto)
                    ) {
                      setPanelDomain(`upberth.${nextBase}`)
                    }
                    setDirty(true)
                  }}
                />
              </div>
              <FieldDescription>
                Apps can then use{" "}
                <span className="font-mono">
                  &lt;name&gt;.{base || "example.com"}
                </span>
              </FieldDescription>
            </Field>

            <Field>
              <FieldLabel htmlFor="domain-panel">
                Upberth panel{" "}
                <Badge variant="outline" className="text-xs font-normal">
                  Recommended
                </Badge>
              </FieldLabel>
              <Input
                id="domain-panel"
                placeholder={base ? `upberth.${base}` : "upberth.example.com"}
                className="font-mono"
                value={panelDomain}
                onChange={(e) => {
                  setPanelDomain(e.target.value)
                  setDirty(true)
                }}
              />
              <FieldDescription>
                {panel ? (
                  `Dashboard & webhooks at ${scheme}://${panel}`
                ) : base ? (
                  <span className="text-[var(--status-warning)]">
                    Without it the dashboard stays on HTTP and GitHub webhooks
                    won&apos;t reach Upberth.
                  </span>
                ) : (
                  "Serve this dashboard on its own HTTPS address."
                )}
              </FieldDescription>
            </Field>
          </div>

          <label className="flex w-fit cursor-pointer items-center gap-2 text-xs">
            <Switch
              checked={autoHttps}
              onCheckedChange={(v) => {
                setAutoHttps(Boolean(v))
                setDirty(true)
              }}
            />
            Automatic HTTPS
          </label>
        </section>

        <section className="flex flex-col gap-4 border p-4">
          {dnsRows.length > 0 && (
            <>
              <div className="text-xs font-medium">Add this DNS record</div>

              <div className="border">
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
                          <IpCell
                            value={ip}
                            detecting={detectingIp}
                            onChange={(next) => {
                              setServerIp(next)
                              setDirty(true)
                            }}
                            onDetect={() => void detectIp(false)}
                          />
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </div>

              <p className="text-xs text-muted-foreground">
                Using Cloudflare? Use DNS only (grey cloud) for Auto-HTTPS, or
                Proxied (orange cloud) with Full (strict) and an Origin CA
                certificate below. Double-click the IP to change it.
              </p>
            </>
          )}

          <div className="flex flex-wrap items-center gap-2">
            {(dnsRows.length > 0 ? dnsRows : [""]).map((name) => (
              <Button
                key={name}
                type="button"
                size="sm"
                variant="outline"
                disabled={
                  !connectEnabled ||
                  !name ||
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
            {dnsRows.length > 0 && (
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
            )}
          </div>
          {!connectEnabled ? (
            <p className="text-xs text-muted-foreground">
              Upberth&apos;s Domain Connect service is unavailable. You can set
              up DNS using a zone file.
            </p>
          ) : dnsRows.length === 0 || !ip || (!onboarding && dirty) ? (
            <p className="text-xs text-muted-foreground">
              {onboarding
                ? "Enter a domain and server IP to connect to Cloudflare."
                : "Save a domain and server IP before connecting to Cloudflare."}
            </p>
          ) : null}
        </section>

        {!onboarding && (
          <section className="flex flex-col gap-4 border p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span className="text-xs font-medium">
                  Cloudflare Origin CA (Full strict)
                </span>
                <Badge
                  variant={originCertConfigured ? "default" : "outline"}
                  className="text-xs font-normal"
                >
                  {originCertConfigured ? "Configured" : "Not configured"}
                </Badge>
              </div>
              {originCertConfigured && (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={removingOriginCert || saving}
                  onClick={() => void handleRemoveOriginCert()}
                >
                  {removingOriginCert && <Spinner data-icon="inline-start" />}
                  {removingOriginCert ? "Removing…" : "Remove certificate"}
                </Button>
              )}
            </div>

            <p className="text-xs text-muted-foreground">
              Create a 15-year cert in Cloudflare → SSL/TLS → Origin Server, set
              encryption mode to Full (strict), and keep DNS records Proxied
              (orange cloud). The private key is encrypted at rest and never
              shown again.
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
                Comma-separated hostnames or wildcards. Leave blank to cover
                your configured apps and panel domains.
              </FieldDescription>
            </Field>

            <div className="grid gap-4 sm:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="origin-cert-pem">
                  Origin Certificate (PEM)
                </FieldLabel>
                <textarea
                  id="origin-cert-pem"
                  rows={5}
                  spellCheck={false}
                  placeholder={
                    originCertConfigured
                      ? "Paste new certificate PEM to replace…"
                      : "-----BEGIN CERTIFICATE-----"
                  }
                  className="w-full rounded-none border border-input bg-transparent px-2.5 py-2 font-mono text-xs outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-1 focus-visible:ring-ring"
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
                <textarea
                  id="origin-key-pem"
                  rows={5}
                  spellCheck={false}
                  placeholder={
                    originCertConfigured
                      ? "Paste new private key PEM to replace…"
                      : "-----BEGIN PRIVATE KEY-----"
                  }
                  className="w-full rounded-none border border-input bg-transparent px-2.5 py-2 font-mono text-xs outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-1 focus-visible:ring-ring"
                  value={originKeyPem}
                  onChange={(e) => {
                    setOriginKeyPem(e.target.value)
                    setDirty(true)
                  }}
                />
              </Field>
            </div>
          </section>
        )}
      </fieldset>

      {!onboarding && (
        <div className="flex justify-end">
          <Button
            type="submit"
            size="sm"
            variant={primaryAction && dirty ? "default" : "outline"}
            disabled={saving || !dirty}
          >
            {saving && <Spinner data-icon="inline-start" />}
            {saving ? "Saving…" : "Save"}
          </Button>
        </div>
      )}
    </form>
  )
}
