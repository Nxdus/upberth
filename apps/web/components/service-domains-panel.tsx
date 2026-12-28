"use client"

import { useEffect, useId, useState, type FormEvent } from "react"

import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import type { ManagedServiceRecord } from "@/lib/api-types"

interface DomainSettings {
  domain: { host: string; bucket: string } | null
  agent_ready: boolean
  apply_error: string | null
}

export function ServiceDomainsPanel({
  service,
  canManage,
}: {
  service: ManagedServiceRecord
  canManage: boolean
}) {
  return (
    <Card>
      <CardHeader>
        <CardTitle>Domains</CardTitle>
        <CardDescription>
          {service.kind === "seaweedfs"
            ? "Serve files from a SeaweedFS bucket over HTTPS."
            : "Use the private service hostname from applications on the service network."}
        </CardDescription>
      </CardHeader>
      <CardContent>
        {service.kind === "seaweedfs" ? (
          <SeaweedDomainForm service={service} canManage={canManage} />
        ) : (
          <dl className="space-y-1 text-sm">
            <dt className="font-medium">Private hostname</dt>
            <dd className="font-mono break-all">{service.container_name}</dd>
          </dl>
        )}
      </CardContent>
    </Card>
  )
}

function SeaweedDomainForm({
  service,
  canManage,
}: {
  service: ManagedServiceRecord
  canManage: boolean
}) {
  const id = useId()
  const [settings, setSettings] = useState<DomainSettings | null>(null)
  const [host, setHost] = useState("")
  const [bucket, setBucket] = useState("")
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const endpoint = `/api/upberth/services/${service.id}/domain`

  useEffect(() => {
    const controller = new AbortController()
    fetch(endpoint, { signal: controller.signal })
      .then(async (response) => {
        if (!response.ok) throw new Error("Could not load service domain.")
        const result: DomainSettings = await response.json()
        setSettings(result)
        setHost(result.domain?.host ?? "")
        setBucket(result.domain?.bucket ?? "")
      })
      .catch(() => {
        if (!controller.signal.aborted)
          setError("Could not load service domain.")
      })
    return () => controller.abort()
  }, [endpoint])

  async function update(method: "PUT" | "DELETE") {
    if (!canManage || busy) return
    setBusy(true)
    setError("")
    try {
      const response = await fetch(endpoint, {
        method,
        ...(method === "PUT" && {
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ host, bucket }),
        }),
      })
      const result = await response.json()
      if (!response.ok)
        throw new Error(result.error || "Could not update service domain.")
      setSettings(result)
      setHost(result.domain?.host ?? "")
      setBucket(result.domain?.bucket ?? "")
    } catch (cause) {
      setError(
        cause instanceof Error
          ? cause.message
          : "Could not update service domain."
      )
    } finally {
      setBusy(false)
    }
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    void update("PUT")
  }

  if (!settings) {
    return <p role={error ? "alert" : "status"}>{error || "Loading domain…"}</p>
  }

  return (
    <form onSubmit={submit} className="flex max-w-lg flex-col gap-4">
      <p className="text-sm text-muted-foreground">
        Anyone with an object URL can read that file. The domain serves only
        files in the selected bucket. Point its DNS record at this node.
      </p>
      <Field>
        <FieldLabel htmlFor={`${id}-host`}>Domain name</FieldLabel>
        <Input
          id={`${id}-host`}
          placeholder="storage.example.com"
          required
          value={host}
          disabled={busy || !canManage}
          onChange={(event) => setHost(event.target.value)}
        />
      </Field>
      <Field>
        <FieldLabel htmlFor={`${id}-bucket`}>Bucket</FieldLabel>
        <Input
          id={`${id}-bucket`}
          placeholder="public-uploads"
          required
          value={bucket}
          disabled={busy || !canManage}
          onChange={(event) => setBucket(event.target.value)}
        />
      </Field>
      {settings.domain && (
        <div className="text-sm break-all">
          <span className="font-medium">Public URL base </span>
          <code>
            https://{settings.domain.host}/{settings.domain.bucket}
          </code>
        </div>
      )}
      {!settings.agent_ready && (
        <p className="text-sm text-muted-foreground">
          An online node agent with service domain support is required.
        </p>
      )}
      {(error || settings.apply_error) && (
        <p role="alert" className="text-sm text-destructive">
          {error ||
            `Saved in Upberth. Caddy update could not be confirmed: ${settings.apply_error}`}
        </p>
      )}
      {canManage && (
        <div className="flex flex-wrap gap-2">
          <Button type="submit" disabled={busy || !settings.agent_ready}>
            Save Domain
          </Button>
          {settings.domain && (
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={() => void update("DELETE")}
            >
              Remove Domain
            </Button>
          )}
        </div>
      )}
    </form>
  )
}
