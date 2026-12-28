"use client"

import { useId, useState, type FormEvent } from "react"

import { Button } from "@/components/ui/button"
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { toast } from "@/components/ui/toast"

export function HealthcheckPathForm({
  applicationId,
  currentPath,
  canManage,
  onSaved,
}: {
  applicationId: string
  currentPath: string | null
  canManage: boolean
  onSaved?: () => void
}) {
  const fieldId = useId()
  const [savedPath, setSavedPath] = useState(currentPath ?? "")
  const [path, setPath] = useState(savedPath)
  const [saving, setSaving] = useState(false)
  const nextPath = path.trim()
  const invalid = nextPath !== "" && !nextPath.startsWith("/")
  const descriptionId = `${fieldId}-description`
  const errorId = `${fieldId}-error`

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canManage || saving || invalid || nextPath === savedPath) return

    setSaving(true)
    try {
      const response = await fetch(
        `/api/upberth/applications/${applicationId}`,
        {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ healthcheck_path: nextPath }),
        }
      )
      const data = await response.json().catch(() => null)
      if (!response.ok || typeof data?.healthcheck_path !== "string") {
        throw new Error(data?.error || "Could not save the healthcheck path.")
      }

      setSavedPath(data.healthcheck_path)
      setPath(data.healthcheck_path)
      onSaved?.()
      toast.add({
        type: "success",
        title: "Healthcheck path saved",
        description: "The next deployment will use this setting.",
      })
    } catch (error) {
      toast.add({
        type: "error",
        title: "Failed to save healthcheck path",
        description: error instanceof Error ? error.message : undefined,
      })
    } finally {
      setSaving(false)
    }
  }

  return (
    <form onSubmit={save} className="mt-4 border-t pt-4">
      <Field data-invalid={invalid}>
        <FieldLabel htmlFor={fieldId}>Healthcheck Path</FieldLabel>
        <div className="flex flex-wrap items-center gap-3">
          <Input
            id={fieldId}
            value={path}
            onChange={(event) => setPath(event.target.value)}
            placeholder="/health"
            readOnly={!canManage}
            disabled={saving}
            aria-invalid={invalid}
            aria-describedby={
              invalid ? `${descriptionId} ${errorId}` : descriptionId
            }
            className="w-full sm:max-w-xs"
          />
          {canManage && (
            <Button
              type="submit"
              size="sm"
              disabled={saving || invalid || nextPath === savedPath}
            >
              {saving ? "Saving…" : "Save Healthcheck Path"}
            </Button>
          )}
        </div>
        <FieldDescription id={descriptionId}>
          Used on the next deployment. Leave blank to skip the HTTP healthcheck.
        </FieldDescription>
        {invalid && (
          <FieldError id={errorId}>Enter a path starting with /.</FieldError>
        )}
      </Field>
    </form>
  )
}
