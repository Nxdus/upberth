"use client"

import * as React from "react"
import { EyeIcon, EyeOffIcon, UploadIcon } from "lucide-react"

import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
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
import type { EnvVarPublic } from "@/lib/api-types"
import { parseDotEnv } from "@/lib/env-utils"
import { cn } from "@/lib/utils"

interface ImportPreviewRow {
  key: string
  value: string
  exists: boolean
  overwrite: boolean
  selected: boolean
  isSecret: boolean
  isBuildTime: boolean
  duplicateInPaste: boolean
}

interface ImportEnvDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  appId: string
  existingKeys: Set<string>
  onImported: (saved: EnvVarPublic[]) => Promise<void> | void
}

export function ImportEnvDialog({
  open,
  onOpenChange,
  appId,
  existingKeys,
  onImported,
}: ImportEnvDialogProps) {
  const [step, setStep] = React.useState<"paste" | "preview">("paste")
  const [rawText, setRawText] = React.useState("")
  const [rows, setRows] = React.useState<ImportPreviewRow[]>([])
  const [invalidLines, setInvalidLines] = React.useState<string[]>([])
  const [revealValues, setRevealValues] = React.useState(false)
  const [importing, setImporting] = React.useState(false)

  function reset() {
    setStep("paste")
    setRawText("")
    setRows([])
    setInvalidLines([])
    setRevealValues(false)
    setImporting(false)
  }

  function handleOpenChange(next: boolean) {
    if (importing) return
    if (!next) reset()
    onOpenChange(next)
  }

  function handlePreview() {
    const parsed = parseDotEnv(rawText)
    setInvalidLines(parsed.invalidLines)
    if (parsed.entries.length === 0) {
      toast.add({
        type: "error",
        title: "No valid environment variables found",
        description:
          parsed.invalidLines.length > 0
            ? `Skipped ${parsed.invalidLines.length} invalid line(s).`
            : "Paste lines in KEY=value format.",
      })
      return
    }
    setRows(
      parsed.entries.map((entry) => {
        const exists = existingKeys.has(entry.key)
        return {
          key: entry.key,
          value: entry.value,
          exists,
          // Default existing keys to Skip so secrets are never overwritten accidentally
          overwrite: false,
          selected: !exists,
          isSecret: entry.isSecret,
          isBuildTime: entry.isBuildTime,
          duplicateInPaste: entry.duplicateInPaste,
        }
      })
    )
    setStep("preview")
  }

  function updateRow(key: string, patch: Partial<ImportPreviewRow>) {
    setRows((current) =>
      current.map((row) => (row.key === key ? { ...row, ...patch } : row))
    )
  }

  const toImport = rows.filter((row) => row.selected && (!row.exists || row.overwrite))
  const newCount = toImport.filter((row) => !row.exists).length
  const overwriteCount = toImport.filter((row) => row.exists && row.overwrite).length
  const skippedCount = rows.length - toImport.length

  async function handleImport() {
    if (toImport.length === 0 || importing) return
    setImporting(true)
    try {
      const res = await fetch(`/api/upberth/applications/${appId}/env/bulk`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          items: toImport.map((row) => ({
            key: row.key,
            value: row.value,
            is_build_time: row.isBuildTime,
            is_secret: row.isSecret,
          })),
        }),
      })
      const data = await res.json()
      if (!res.ok) throw new Error(data.error || "Failed to import environment variables")
      const saved = (data.env_vars ?? []) as EnvVarPublic[]
      toast.add({
        type: "success",
        title: `Imported ${saved.length} variable${saved.length === 1 ? "" : "s"}`,
        description:
          overwriteCount > 0
            ? `${newCount} new, ${overwriteCount} updated.`
            : undefined,
      })
      await onImported(saved)
      reset()
      onOpenChange(false)
    } catch (error) {
      toast.add({
        type: "error",
        title: "Import failed",
        description: error instanceof Error ? error.message : undefined,
      })
    } finally {
      setImporting(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent className="sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>Import .env</DialogTitle>
          <DialogDescription>
            {step === "paste"
              ? "Paste a .env snippet to preview before saving. Existing variables not included here will be kept untouched."
              : "Review parsed variables. Existing keys default to Skip so you don't overwrite saved secrets by accident."}
          </DialogDescription>
        </DialogHeader>

        {step === "paste" ? (
          <div className="flex flex-col gap-3">
            <textarea
              aria-label="Paste .env content"
              value={rawText}
              onChange={(event) => setRawText(event.target.value)}
              placeholder={"NODE_ENV=production\nPORT=3000\nDATABASE_URL=\"postgres://...\"\n# Comments and export prefixes are handled automatically"}
              rows={11}
              spellCheck={false}
              className={cn(
                "w-full resize-y border border-input bg-transparent px-3 py-2 font-mono text-xs outline-none",
                "placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-1 focus-visible:ring-ring"
              )}
            />
          </div>
        ) : (
          <div className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
              <span>
                {newCount} new, {overwriteCount} overwrite, {skippedCount} skipped
                {invalidLines.length > 0 && `, ${invalidLines.length} invalid line(s) ignored`}
              </span>
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => setRevealValues((value) => !value)}
              >
                {revealValues ? (
                  <EyeOffIcon data-icon="inline-start" />
                ) : (
                  <EyeIcon data-icon="inline-start" />
                )}
                {revealValues ? "Hide values" : "Reveal values"}
              </Button>
            </div>

            <div className="max-h-80 overflow-auto border bg-card">
              <Table className="text-xs">
                <TableHeader className="bg-muted/40">
                  <TableRow>
                    <TableHead className="w-8 pl-3">
                      <span className="sr-only">Include</span>
                    </TableHead>
                    <TableHead>Key</TableHead>
                    <TableHead>Value</TableHead>
                    <TableHead className="w-36">Action</TableHead>
                    <TableHead className="w-20 text-center">Secret</TableHead>
                    <TableHead className="w-20 pr-3 text-center">Build</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {rows.map((row) => {
                    const willWrite = row.selected && (!row.exists || row.overwrite)
                    return (
                      <TableRow
                        key={row.key}
                        className={cn(!willWrite && "opacity-60")}
                      >
                        <TableCell className="pl-3">
                          <input
                            type="checkbox"
                            aria-label={`Include ${row.key}`}
                            checked={willWrite}
                            onChange={(event) => {
                              const checked = event.target.checked
                              updateRow(row.key, {
                                selected: checked,
                                overwrite: row.exists ? checked : false,
                              })
                            }}
                            className="size-3.5 accent-primary"
                          />
                        </TableCell>
                        <TableCell className="font-mono font-semibold wrap-anywhere">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span>{row.key}</span>
                            {row.duplicateInPaste && (
                              <Badge variant="outline" className="text-xs">
                                Duplicate
                              </Badge>
                            )}
                          </div>
                        </TableCell>
                        <TableCell className="max-w-[200px] truncate font-mono text-muted-foreground">
                          {row.isSecret && !revealValues
                            ? "••••••••"
                            : row.value || <span className="italic">(empty)</span>}
                        </TableCell>
                        <TableCell>
                          {row.exists ? (
                            <div className="flex items-center gap-1">
                              <Button
                                type="button"
                                size="sm"
                                variant={!row.overwrite ? "secondary" : "ghost"}
                                className="h-6 px-2 text-xs"
                                onClick={() =>
                                  updateRow(row.key, { overwrite: false, selected: false })
                                }
                              >
                                Skip
                              </Button>
                              <Button
                                type="button"
                                size="sm"
                                variant={row.overwrite ? "default" : "ghost"}
                                className="h-6 px-2 text-xs"
                                onClick={() =>
                                  updateRow(row.key, { overwrite: true, selected: true })
                                }
                              >
                                Overwrite
                              </Button>
                            </div>
                          ) : (
                            <Badge variant="outline" className="text-xs">
                              New
                            </Badge>
                          )}
                        </TableCell>
                        <TableCell className="text-center">
                          <Switch
                            size="sm"
                            aria-label={`Mark ${row.key} as secret`}
                            checked={row.isSecret}
                            onCheckedChange={(checked) =>
                              updateRow(row.key, { isSecret: checked })
                            }
                          />
                        </TableCell>
                        <TableCell className="pr-3 text-center">
                          <Switch
                            size="sm"
                            aria-label={`Mark ${row.key} as build-time`}
                            checked={row.isBuildTime}
                            onCheckedChange={(checked) =>
                              updateRow(row.key, { isBuildTime: checked })
                            }
                          />
                        </TableCell>
                      </TableRow>
                    )
                  })}
                </TableBody>
              </Table>
            </div>
          </div>
        )}

        <DialogFooter>
          {step === "paste" ? (
            <>
              <Button
                type="button"
                variant="outline"
                onClick={() => handleOpenChange(false)}
              >
                Cancel
              </Button>
              <Button
                type="button"
                disabled={!rawText.trim()}
                onClick={handlePreview}
              >
                Preview variables
              </Button>
            </>
          ) : (
            <>
              <Button
                type="button"
                variant="outline"
                disabled={importing}
                onClick={() => setStep("paste")}
              >
                Back
              </Button>
              <Button
                type="button"
                disabled={importing || toImport.length === 0}
                onClick={() => void handleImport()}
              >
                {importing ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <UploadIcon data-icon="inline-start" />
                )}
                Import {toImport.length} variable{toImport.length === 1 ? "" : "s"}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
