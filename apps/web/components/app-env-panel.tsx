"use client"

import * as React from "react"
import {
  EyeIcon,
  EyeOffIcon,
  KeyRoundIcon,
  LockKeyholeIcon,
  MoreHorizontalIcon,
  PencilIcon,
  PlusIcon,
  SaveIcon,
  SparklesIcon,
  Trash2Icon,
  UploadIcon,
  WandSparklesIcon,
  XIcon,
} from "lucide-react"

import { ImportEnvDialog } from "@/components/import-env-dialog"
import { TableCardSkeleton } from "@/components/loading-states"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { Checkbox } from "@/components/ui/checkbox"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/components/ui/input-group"
import { Spinner } from "@/components/ui/spinner"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { toast } from "@/components/ui/toast"
import type { EnvSuggestion, EnvVarPublic } from "@/lib/api-types"
import { generateEnvSecret, shouldAutoGenerateSecret } from "@/lib/env-utils"
import { cn } from "@/lib/utils"

interface EnvDraft {
  value: string
  filledSource?: string
  isSecret: boolean
  isBuildTime: boolean
  selected: boolean
}

export interface EnvSuggestionsState {
  suggestions: EnvSuggestion[]
  error?: string
}

interface AppEnvPanelProps {
  appId: string
  appDataLoaded: boolean
  canDetectEnv: boolean
  envVars: EnvVarPublic[]
  envSuggestions: EnvSuggestionsState | null
  onRetrySuggestions: () => void
  revealSecrets: boolean
  onToggleRevealSecrets: () => void
  savingEnv: boolean
  savingEnvKey: string | null
  onPersistEnv: (
    key: string,
    value: string,
    isBuildTime: boolean,
    isSecret: boolean
  ) => Promise<boolean>
  onBulkSaved: (saved: EnvVarPublic[]) => Promise<void>
  onOpenEnvEditor: (variable?: EnvVarPublic) => void
  onRequestDeleteEnv: (key: string) => void
}

function primarySuggestionSource(sources: string[]): string {
  for (const preferred of ["platform", "compose", ".env.example", ".env.sample", ".env.template", "dockerfile"]) {
    if (sources.includes(preferred)) return preferred
  }
  return sources[0] ?? "repo"
}

export function AppEnvPanel({
  appId,
  appDataLoaded,
  canDetectEnv,
  envVars,
  envSuggestions,
  onRetrySuggestions,
  revealSecrets,
  onToggleRevealSecrets,
  savingEnv,
  savingEnvKey,
  onPersistEnv,
  onBulkSaved,
  onOpenEnvEditor,
  onRequestDeleteEnv,
}: AppEnvPanelProps) {
  const [drafts, setDrafts] = React.useState<Record<string, EnvDraft>>({})
  const [revealedDraftKeys, setRevealedDraftKeys] = React.useState<Record<string, boolean>>({})
  const [importOpen, setImportOpen] = React.useState(false)
  const [bulkSaving, setBulkSaving] = React.useState(false)

  const savedKeys = React.useMemo(
    () => new Set(envVars.map((variable) => variable.key)),
    [envVars]
  )

  const missingSuggestions = React.useMemo(
    () =>
      (envSuggestions?.suggestions ?? []).filter(
        (suggestion) => !savedKeys.has(suggestion.key)
      ),
    [envSuggestions, savedKeys]
  )

  const requiredSuggestions = React.useMemo(
    () => missingSuggestions.filter((suggestion) => !suggestion.has_default),
    [missingSuggestions]
  )

  const optionalSuggestions = React.useMemo(
    () => missingSuggestions.filter((suggestion) => suggestion.has_default),
    [missingSuggestions]
  )

  const busy = savingEnv || bulkSaving

  function getDraft(suggestion: EnvSuggestion): EnvDraft {
    return (
      drafts[suggestion.key] ?? {
        value: "",
        isSecret: suggestion.suggested_is_secret,
        isBuildTime: suggestion.suggested_is_build_time,
        selected: false,
      }
    )
  }

  function patchDraft(suggestion: EnvSuggestion, patch: Partial<EnvDraft>) {
    setDrafts((current) => {
      const base = current[suggestion.key] ?? {
        value: "",
        isSecret: suggestion.suggested_is_secret,
        isBuildTime: suggestion.suggested_is_build_time,
        selected: false,
      }
      return {
        ...current,
        [suggestion.key]: { ...base, ...patch },
      }
    })
  }

  function clearDraft(key: string) {
    setDrafts((current) => {
      if (!(key in current)) return current
      const next = { ...current }
      delete next[key]
      return next
    })
    setRevealedDraftKeys((current) => {
      if (!(key in current)) return current
      const next = { ...current }
      delete next[key]
      return next
    })
  }

  const autoFillableCount = React.useMemo(
    () =>
      missingSuggestions.filter((suggestion) => {
        const currentValue = drafts[suggestion.key]?.value ?? ""
        if (currentValue.length > 0) return false
        return (
          (suggestion.suggested_value !== null && suggestion.suggested_value.length > 0) ||
          shouldAutoGenerateSecret(suggestion.key)
        )
      }).length,
    [missingSuggestions, drafts]
  )

  function handleAutoFillDrafts() {
    let filledCount = 0
    let generatedCount = 0
    let optionalFilled = 0

    setDrafts((current) => {
      const next = { ...current }
      for (const suggestion of missingSuggestions) {
        const existing = next[suggestion.key]
        if (existing?.value) continue

        if (suggestion.suggested_value !== null && suggestion.suggested_value.length > 0) {
          next[suggestion.key] = {
            value: suggestion.suggested_value,
            filledSource: primarySuggestionSource(suggestion.sources),
            isSecret: existing?.isSecret ?? suggestion.suggested_is_secret,
            isBuildTime: existing?.isBuildTime ?? suggestion.suggested_is_build_time,
            // Leave optional (Compose/Dockerfile default) unchecked so repo defaults aren't overridden silently
            selected: suggestion.has_default ? Boolean(existing?.selected) : true,
          }
          filledCount += 1
          if (suggestion.has_default) optionalFilled += 1
        } else if (shouldAutoGenerateSecret(suggestion.key)) {
          next[suggestion.key] = {
            value: generateEnvSecret(suggestion.key),
            filledSource: "generated",
            isSecret: true,
            isBuildTime: existing?.isBuildTime ?? suggestion.suggested_is_build_time,
            selected: suggestion.has_default ? Boolean(existing?.selected) : true,
          }
          filledCount += 1
          generatedCount += 1
          if (suggestion.has_default) optionalFilled += 1
        }
      }
      return next
    })

    if (filledCount === 0) {
      toast.add({
        type: "info",
        title: "No empty drafts could be auto-filled",
      })
      return
    }

    const details: string[] = []
    if (generatedCount > 0) details.push(`${generatedCount} generated secret(s)`)
    if (optionalFilled > 0) details.push(`${optionalFilled} optional left unchecked`)
    toast.add({
      type: "success",
      title: `Filled ${filledCount} draft${filledCount === 1 ? "" : "s"}`,
      description:
        details.length > 0
          ? `${details.join(" · ")}. Review before saving.`
          : "Review values before saving.",
    })
  }

  const selectedItems = React.useMemo(
    () =>
      missingSuggestions
        .map((suggestion) => ({
          suggestion,
          draft: drafts[suggestion.key],
        }))
        .filter(
          (item): item is { suggestion: EnvSuggestion; draft: EnvDraft } =>
            Boolean(item.draft && item.draft.selected && item.draft.value.length > 0)
        ),
    [missingSuggestions, drafts]
  )

  async function handleSaveSingle(suggestion: EnvSuggestion) {
    const draft = getDraft(suggestion)
    if (!draft.value) return
    const ok = await onPersistEnv(
      suggestion.key,
      draft.value,
      draft.isBuildTime,
      draft.isSecret
    )
    if (ok) clearDraft(suggestion.key)
  }

  async function handleSaveSelected() {
    if (selectedItems.length === 0 || busy) return
    setBulkSaving(true)
    try {
      const res = await fetch(`/api/upberth/applications/${appId}/env/bulk`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          items: selectedItems.map(({ suggestion, draft }) => ({
            key: suggestion.key,
            value: draft.value,
            is_build_time: draft.isBuildTime,
            is_secret: draft.isSecret,
          })),
        }),
      })
      const data = await res.json()
      if (!res.ok) throw new Error(data.error || "Failed to save environment variables")
      const saved = (data.env_vars ?? []) as EnvVarPublic[]

      setDrafts((current) => {
        const next = { ...current }
        for (const row of saved) {
          delete next[row.key]
        }
        return next
      })
      setRevealedDraftKeys((current) => {
        const next = { ...current }
        for (const row of saved) {
          delete next[row.key]
        }
        return next
      })

      toast.add({
        type: "success",
        title: `Saved ${saved.length} environment variable${saved.length === 1 ? "" : "s"}`,
      })
      await onBulkSaved(saved)
    } catch (error) {
      toast.add({
        type: "error",
        title: "Failed to save selected variables",
        description: error instanceof Error ? error.message : undefined,
      })
    } finally {
      setBulkSaving(false)
    }
  }

  function renderSuggestionTable(
    items: EnvSuggestion[],
    sectionLabel: string,
    isOptional: boolean
  ) {
    return (
      <div className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <h4 className="text-xs font-medium text-foreground">{sectionLabel}</h4>
            <Badge
              variant="outline"
              className={cn(
                "text-xs",
                !isOptional && "border-status-warning/60 text-foreground"
              )}
            >
              {items.length}
            </Badge>
          </div>
          {isOptional && (
            <p className="text-xs text-muted-foreground">
              Defaults exist in Compose or Dockerfile. Select only keys you want to override.
            </p>
          )}
        </div>

        <Card>
          <CardContent>
            <Table
              className="sm:table-fixed max-sm:block"
              aria-label={sectionLabel}
            >
              <TableHeader className="max-sm:sr-only">
                <TableRow>
                  <TableHead scope="col" className="w-10">
                    <span className="sr-only">Select</span>
                  </TableHead>
                  <TableHead scope="col" className="w-[30%]">
                    Key
                  </TableHead>
                  <TableHead scope="col">Value</TableHead>
                  <TableHead scope="col" className="w-36">
                    Flags
                  </TableHead>
                  <TableHead scope="col" className="w-28 text-right">
                    <span className="sr-only">Actions</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody className="max-sm:block max-sm:[&_tr]:grid max-sm:[&_tr]:grid-cols-[auto_minmax(0,1fr)] max-sm:[&_tr]:items-center max-sm:[&_tr]:gap-2 max-sm:[&_tr]:py-3 max-sm:[&_tr>*]:p-0">
                {items.map((suggestion) => {
                  const draft = getDraft(suggestion)
                  const isSavingThis = savingEnvKey === suggestion.key
                  const showValue = !draft.isSecret || Boolean(revealedDraftKeys[suggestion.key])
                  const formId = `env-draft-${appId}-${suggestion.key}`
                  return (
                    <TableRow key={suggestion.key}>
                      <TableCell>
                        <Checkbox
                          aria-label={`Select ${suggestion.key} to save`}
                          checked={draft.selected}
                          disabled={!draft.value || busy}
                          onCheckedChange={(checked) =>
                            patchDraft(suggestion, { selected: Boolean(checked) })
                          }
                        />
                      </TableCell>
                      <th
                        scope="row"
                        className="px-2 text-left font-mono text-xs font-semibold wrap-anywhere max-sm:px-0"
                      >
                        <div className="flex flex-col gap-1">
                          <span>{suggestion.key}</span>
                          <div className="flex flex-wrap gap-1 font-sans font-normal">
                            {suggestion.sources.map((source) => (
                              <Badge key={source} variant="outline">
                                {source}
                              </Badge>
                            ))}
                            {draft.filledSource && (
                              <Badge variant="secondary">
                                {draft.filledSource === "generated"
                                  ? "generated"
                                  : "auto-filled"}
                              </Badge>
                            )}
                          </div>
                        </div>
                      </th>
                      <TableCell className="max-sm:col-span-2">
                        <InputGroup>
                          <InputGroupInput
                            aria-label={`Value for ${suggestion.key}`}
                            placeholder={suggestion.hint ?? "Enter value…"}
                            className="font-mono text-xs"
                            form={formId}
                            name="value"
                            type={showValue ? "text" : "password"}
                            autoComplete="new-password"
                            value={draft.value}
                            onChange={(event) => {
                              const value = event.target.value
                              patchDraft(suggestion, {
                                value,
                                filledSource: undefined,
                                selected:
                                  value.length === 0
                                    ? false
                                    : isOptional
                                      ? draft.selected
                                      : true,
                              })
                            }}
                          />
                          {draft.value && draft.isSecret && (
                            <InputGroupAddon align="inline-end">
                              <InputGroupButton
                                size="icon-xs"
                                aria-label={
                                  showValue
                                    ? `Hide draft value for ${suggestion.key}`
                                    : `Reveal draft value for ${suggestion.key}`
                                }
                                title={
                                  showValue ? "Hide value" : "Reveal value"
                                }
                                onClick={() =>
                                  setRevealedDraftKeys((current) => ({
                                    ...current,
                                    [suggestion.key]: !current[suggestion.key],
                                  }))
                                }
                              >
                                {showValue ? <EyeOffIcon /> : <EyeIcon />}
                              </InputGroupButton>
                            </InputGroupAddon>
                          )}
                        </InputGroup>
                      </TableCell>
                      <TableCell className="max-sm:col-span-2">
                        <div className="flex flex-wrap items-center gap-1">
                          <Button
                            type="button"
                            size="sm"
                            variant={draft.isSecret ? "secondary" : "outline"}
                            aria-pressed={draft.isSecret}
                            disabled={busy}
                            onClick={() =>
                              patchDraft(suggestion, { isSecret: !draft.isSecret })
                            }
                          >
                            Secret
                          </Button>
                          <Button
                            type="button"
                            size="sm"
                            variant={draft.isBuildTime ? "secondary" : "outline"}
                            aria-pressed={draft.isBuildTime}
                            disabled={busy}
                            onClick={() =>
                              patchDraft(suggestion, { isBuildTime: !draft.isBuildTime })
                            }
                          >
                            Build
                          </Button>
                        </div>
                      </TableCell>
                      <TableCell className="text-right max-sm:col-span-2 max-sm:text-left">
                        <form
                          id={formId}
                          className="inline-flex items-center gap-1"
                          onSubmit={(event) => {
                            event.preventDefault()
                            void handleSaveSingle(suggestion)
                          }}
                        >
                          <Button
                            type="button"
                            size="icon-sm"
                            variant="ghost"
                            disabled={busy}
                            aria-label={`Generate secret for ${suggestion.key}`}
                            title="Generate random secret"
                            onClick={() => {
                              patchDraft(suggestion, {
                                value: generateEnvSecret(suggestion.key),
                                filledSource: "generated",
                                isSecret: true,
                                selected: isOptional ? draft.selected : true,
                              })
                            }}
                          >
                            <WandSparklesIcon />
                          </Button>
                          {draft.value && (
                            <Button
                              type="button"
                              size="icon-sm"
                              variant="ghost"
                              disabled={busy}
                              aria-label={`Clear draft for ${suggestion.key}`}
                              title="Clear draft"
                              onClick={() => clearDraft(suggestion.key)}
                            >
                              <XIcon />
                            </Button>
                          )}
                          <Button
                            type="submit"
                            size="icon-sm"
                            variant="outline"
                            disabled={busy || !draft.value}
                            aria-label={`Save ${suggestion.key}`}
                            title="Save variable"
                          >
                            {isSavingThis ? <Spinner /> : <SaveIcon />}
                          </Button>
                        </form>
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="text-sm font-medium">Environment Variables</h3>
          {appDataLoaded && envVars.length > 0 && (
            <Badge variant="secondary" className="font-mono text-xs">
              {envVars.length}
            </Badge>
          )}
          {appDataLoaded && requiredSuggestions.length > 0 && (
            <Badge
              variant="outline"
              className="border-status-warning/60 text-xs text-foreground"
            >
              {requiredSuggestions.length} missing
            </Badge>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {appDataLoaded && autoFillableCount > 0 && (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={busy}
              onClick={handleAutoFillDrafts}
            >
              <SparklesIcon data-icon="inline-start" />
              Auto-fill drafts
            </Button>
          )}
          {appDataLoaded && selectedItems.length > 0 && (
            <Button
              type="button"
              size="sm"
              disabled={busy}
              onClick={() => void handleSaveSelected()}
            >
              {bulkSaving ? (
                <Spinner data-icon="inline-start" />
              ) : (
                <SaveIcon data-icon="inline-start" />
              )}
              Save selected ({selectedItems.length})
            </Button>
          )}
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={busy || !appDataLoaded}
            onClick={() => setImportOpen(true)}
          >
            <UploadIcon data-icon="inline-start" />
            Import .env
          </Button>
          {envVars.some((variable) => variable.is_secret) && (
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={onToggleRevealSecrets}
            >
              {revealSecrets ? (
                <EyeOffIcon data-icon="inline-start" />
              ) : (
                <EyeIcon data-icon="inline-start" />
              )}
              {revealSecrets ? "Hide values" : "Reveal values"}
            </Button>
          )}
          <Button
            type="button"
            size="sm"
            disabled={busy}
            onClick={() => onOpenEnvEditor()}
          >
            <PlusIcon data-icon="inline-start" />
            Add variable
          </Button>
        </div>
      </div>

      {appDataLoaded &&
        canDetectEnv &&
        (!envSuggestions || envSuggestions.error) && (
          <div className="flex flex-wrap items-center gap-2">
            {envSuggestions?.error ? (
              <p className="text-xs text-muted-foreground" role="status">
                {envSuggestions.error}
              </p>
            ) : (
              <p
                className="inline-flex items-center gap-1.5 text-xs text-muted-foreground"
                role="status"
              >
                <Spinner className="size-3" />
                Checking the repository for variables…
              </p>
            )}
            {envSuggestions?.error && (
              <Button size="sm" variant="outline" onClick={onRetrySuggestions}>
                Retry
              </Button>
            )}
          </div>
        )}

      {!appDataLoaded ? (
        <TableCardSkeleton
          headers={["Key", "Value", "Scope", ""]}
          columns={["mono", "mono", "badge", "action"]}
          rows={3}
          label="Loading environment variables…"
        />
      ) : (
        <>
          {requiredSuggestions.length > 0 &&
            renderSuggestionTable(
              requiredSuggestions,
              "Missing (required)",
              false
            )}

          {optionalSuggestions.length > 0 &&
            renderSuggestionTable(
              optionalSuggestions,
              "Optional (has default)",
              true
            )}

          {envVars.length > 0 ? (
            <div className="flex flex-col gap-2">
              {missingSuggestions.length > 0 && (
                <h4 className="text-xs font-medium text-foreground">Saved</h4>
              )}
              <Card>
                <CardContent>
                  <Table
                    className="sm:table-fixed max-sm:block"
                    aria-label="Saved environment variables"
                  >
                    <TableHeader className="max-sm:sr-only">
                      <TableRow>
                        <TableHead scope="col" className="w-[38%]">
                          Key
                        </TableHead>
                        <TableHead scope="col">Value</TableHead>
                        <TableHead scope="col" className="w-28">
                          Scope
                        </TableHead>
                        <TableHead scope="col" className="w-16 text-right">
                          <span className="sr-only">Actions</span>
                        </TableHead>
                      </TableRow>
                    </TableHeader>
                    <TableBody className="max-sm:block max-sm:[&_tr]:grid max-sm:[&_tr]:grid-cols-[minmax(0,1fr)_auto] max-sm:[&_tr]:items-center max-sm:[&_tr]:gap-2 max-sm:[&_tr]:py-3 max-sm:[&_tr>*]:p-0">
                      {envVars.map((v) => (
                        <TableRow key={v.id}>
                          <th
                            scope="row"
                            className="px-2 text-left font-mono text-xs font-semibold wrap-anywhere max-sm:col-span-2"
                          >
                            {v.key}
                          </th>
                          <TableCell className="whitespace-pre-wrap font-mono text-xs text-muted-foreground wrap-anywhere max-sm:col-span-2">
                            {v.value ?? (
                              <span className="inline-flex items-center gap-2">
                                <LockKeyholeIcon
                                  aria-hidden="true"
                                  className="size-3.5"
                                />
                                <span aria-hidden="true">••••••••</span>
                                <span className="sr-only">Hidden value</span>
                              </span>
                            )}
                          </TableCell>
                          <TableCell>
                            <div className="flex flex-wrap gap-1">
                              <Badge variant="outline">Runtime</Badge>
                              {v.is_build_time && (
                                <Badge variant="secondary">Build</Badge>
                              )}
                            </div>
                          </TableCell>
                          <TableCell className="text-right">
                            <DropdownMenu>
                              <DropdownMenuTrigger
                                disabled={busy}
                                render={
                                  <Button
                                    size="icon-sm"
                                    variant="ghost"
                                    aria-label={`Actions for ${v.key}`}
                                    title="Variable actions"
                                  />
                                }
                              >
                                <MoreHorizontalIcon />
                              </DropdownMenuTrigger>
                              <DropdownMenuContent align="end">
                                <DropdownMenuGroup>
                                  <DropdownMenuItem
                                    onClick={() => onOpenEnvEditor(v)}
                                  >
                                    <PencilIcon />
                                    Edit
                                  </DropdownMenuItem>
                                  <DropdownMenuItem
                                    variant="destructive"
                                    onClick={() => onRequestDeleteEnv(v.key)}
                                  >
                                    <Trash2Icon />
                                    Delete
                                  </DropdownMenuItem>
                                </DropdownMenuGroup>
                              </DropdownMenuContent>
                            </DropdownMenu>
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </CardContent>
              </Card>
            </div>
          ) : (
            missingSuggestions.length === 0 &&
            (!canDetectEnv || (envSuggestions && !envSuggestions.error)) && (
              <Empty className="min-h-80 border md:max-h-[600px]">
                <EmptyHeader>
                  <EmptyMedia variant="icon">
                    <KeyRoundIcon />
                  </EmptyMedia>
                  <EmptyTitle>No environment variables</EmptyTitle>
                  <EmptyDescription>
                    Add a variable or import a .env snippet to configure this
                    application.
                  </EmptyDescription>
                </EmptyHeader>
                <EmptyContent className="flex-row flex-wrap justify-center gap-2">
                  <Button
                    variant="outline"
                    onClick={() => setImportOpen(true)}
                  >
                    <UploadIcon data-icon="inline-start" />
                    Import .env
                  </Button>
                  <Button
                    variant="outline"
                    onClick={() => onOpenEnvEditor()}
                  >
                    <PlusIcon data-icon="inline-start" />
                    Add variable
                  </Button>
                </EmptyContent>
              </Empty>
            )
          )}
        </>
      )}

      <ImportEnvDialog
        open={importOpen}
        onOpenChange={setImportOpen}
        appId={appId}
        existingKeys={savedKeys}
        onImported={onBulkSaved}
      />
    </div>
  )
}
