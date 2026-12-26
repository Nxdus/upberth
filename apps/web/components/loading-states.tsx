"use client"

import * as React from "react"

import { Card, CardContent, CardHeader } from "@/components/ui/card"
import { Skeleton } from "@/components/ui/skeleton"
import { Spinner } from "@/components/ui/spinner"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { cn } from "@/lib/utils"

export type SkeletonColumn =
  | "avatar"
  | "text"
  | "mono"
  | "badge"
  | "status"
  | "short"
  | "action"

function SkeletonCellContent({ kind }: { kind: SkeletonColumn }) {
  switch (kind) {
    case "avatar":
      return (
        <div className="flex items-center gap-2.5">
          <Skeleton className="size-8 shrink-0 rounded-full" />
          <div className="flex min-w-0 flex-1 flex-col gap-1.5">
            <Skeleton className="h-3.5 w-28" />
            <Skeleton className="h-3 w-40 max-w-full" />
          </div>
        </div>
      )
    case "badge":
      return <Skeleton className="h-5 w-16 rounded-full" />
    case "status":
      return <Skeleton className="h-5 w-20 rounded-full" />
    case "mono":
      return <Skeleton className="h-3.5 w-24" />
    case "short":
      return <Skeleton className="h-3.5 w-12" />
    case "action":
      return (
        <div className="flex justify-end">
          <Skeleton className="size-8 rounded-md" />
        </div>
      )
    case "text":
    default:
      return <Skeleton className="h-3.5 w-32" />
  }
}

export function TableRowsSkeleton({
  columns,
  rows = 3,
}: {
  columns: SkeletonColumn[]
  rows?: number
}) {
  return (
    <>
      {Array.from({ length: rows }).map((_, rowIndex) => (
        <TableRow key={rowIndex} aria-hidden="true">
          {columns.map((col, colIndex) => (
            <TableCell
              key={colIndex}
              className={col === "action" ? "text-right" : undefined}
            >
              <SkeletonCellContent kind={col} />
            </TableCell>
          ))}
        </TableRow>
      ))}
    </>
  )
}

export function TableCardSkeleton({
  headers,
  columns,
  rows = 3,
  label = "Loading…",
}: {
  headers: string[]
  columns: SkeletonColumn[]
  rows?: number
  label?: string
}) {
  return (
    <Card role="status" aria-label={label}>
      <CardContent>
        <Table>
          <TableHeader>
            <TableRow>
              {headers.map((header, i) => (
                <TableHead
                  key={i}
                  className={
                    columns[i] === "action" ? "w-16 text-right" : undefined
                  }
                >
                  {header}
                </TableHead>
              ))}
            </TableRow>
          </TableHeader>
          <TableBody>
            <TableRowsSkeleton columns={columns} rows={rows} />
          </TableBody>
        </Table>
      </CardContent>
    </Card>
  )
}

export function MetricsGridSkeleton({
  count = 6,
  label = "Loading metrics…",
}: {
  count?: number
  label?: string
}) {
  return (
    <div
      className="grid grid-cols-1 gap-4 lg:grid-cols-2"
      role="status"
      aria-label={label}
    >
      {Array.from({ length: count }).map((_, idx) => (
        <Card key={idx} className="min-w-0">
          <CardHeader>
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Skeleton className="size-4 shrink-0" />
                <Skeleton className="h-4 w-24" />
              </div>
              <Skeleton className="h-3.5 w-20" />
            </div>
          </CardHeader>
          <CardContent>
            <Skeleton className="h-48 w-full" />
          </CardContent>
        </Card>
      ))}
    </div>
  )
}

export function KpiStripSkeleton({
  count = 4,
  className,
}: {
  count?: number
  className?: string
}) {
  return (
    <section
      role="status"
      aria-label="Loading summary…"
      className={cn(
        "grid gap-4",
        count === 4
          ? "grid-cols-1 sm:grid-cols-2 lg:grid-cols-4"
          : "grid-cols-1 sm:grid-cols-3",
        className
      )}
    >
      {Array.from({ length: count }).map((_, idx) => (
        <Card key={idx}>
          <CardHeader className="flex flex-row items-center justify-between pb-2">
            <Skeleton className="h-3.5 w-20" />
            <Skeleton className="size-4" />
          </CardHeader>
          <CardContent className="flex flex-col gap-1.5">
            <Skeleton className="h-7 w-16" />
            <Skeleton className="h-3 w-28" />
          </CardContent>
        </Card>
      ))}
    </section>
  )
}

export function DomainSetupSkeleton({
  compact = false,
  showSubmit = true,
}: {
  compact?: boolean
  showSubmit?: boolean
}) {
  return (
    <div
      className="flex flex-col gap-6"
      role="status"
      aria-label="Loading domain settings…"
    >
      {!compact && (
        <div className="flex flex-col gap-1.5">
          <Skeleton className="h-5 w-28" />
          <Skeleton className="h-4 w-96 max-w-full" />
        </div>
      )}

      <Card>
        <CardHeader>
          <Skeleton className="h-4 w-28" />
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <div className="grid gap-4 sm:grid-cols-2">
            <div className="flex flex-col gap-2">
              <Skeleton className="h-4 w-20" />
              <Skeleton className="h-9 w-full" />
              <Skeleton className="h-3 w-48 max-w-full" />
            </div>
            <div className="flex flex-col gap-2">
              <Skeleton className="h-4 w-32" />
              <Skeleton className="h-9 w-full" />
              <Skeleton className="h-3 w-52 max-w-full" />
            </div>
          </div>
          <div className="flex items-center gap-2">
            <Skeleton className="h-5 w-9 rounded-full" />
            <Skeleton className="h-4 w-28" />
          </div>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <Skeleton className="h-4 w-32" />
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead className="w-20">Type</TableHead>
                <TableHead>Name</TableHead>
                <TableHead>Value</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              <TableRowsSkeleton columns={["badge", "mono", "mono"]} rows={1} />
            </TableBody>
          </Table>
          <div className="flex flex-wrap gap-2">
            <Skeleton className="h-9 w-44" />
            <Skeleton className="h-9 w-32" />
          </div>
        </CardContent>
      </Card>

      {showSubmit && (
        <div className="flex justify-end">
          <Skeleton className="h-9 w-20" />
        </div>
      )}
    </div>
  )
}

export function StatusSkeleton({
  label = "Loading status…",
}: {
  label?: string
}) {
  return (
    <span
      role="status"
      aria-label={label}
      className="inline-flex items-center gap-2"
    >
      <Skeleton className="h-5 w-16 rounded-full" />
    </span>
  )
}

export function SelectLoadingLabel({ label = "Loading…" }: { label?: string }) {
  return (
    <span className="inline-flex items-center gap-1.5 text-muted-foreground">
      <Spinner className="size-3.5" />
      <span>{label}</span>
    </span>
  )
}

export function RepoPickerSkeleton({
  rows = 4,
  showSearch = true,
  label = "Loading repositories…",
}: {
  rows?: number
  showSearch?: boolean
  label?: string
}) {
  return (
    <div className="flex flex-col gap-3" role="status" aria-label={label}>
      {showSearch && (
        <div className="flex items-center gap-2">
          <Skeleton className="h-9 flex-1" />
          <Skeleton className="size-9 shrink-0" />
        </div>
      )}
      <Card>
        <CardContent className="divide-y p-0">
          {Array.from({ length: rows }).map((_, idx) => (
            <div
              key={idx}
              className="flex items-center justify-between gap-3 px-4 py-3"
            >
              <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                <Skeleton className="h-4 w-44 max-w-full" />
                <div className="flex items-center gap-2">
                  <Skeleton className="h-3 w-12" />
                  <Skeleton className="h-3 w-16" />
                </div>
              </div>
              <Skeleton className="h-8 w-16 shrink-0" />
            </div>
          ))}
        </CardContent>
      </Card>
    </div>
  )
}

export function LogLinesSkeleton({ rows = 6 }: { rows?: number }) {
  const widths = ["w-3/4", "w-5/6", "w-2/3", "w-4/5", "w-1/2", "w-11/12"]
  return (
    <div
      className="flex flex-col gap-2"
      role="status"
      aria-label="Loading container logs…"
    >
      {Array.from({ length: rows }).map((_, idx) => (
        <div
          key={idx}
          className="grid grid-cols-[2.25rem_8ch_minmax(0,1fr)] items-center gap-2"
        >
          <Skeleton className="ml-auto h-3 w-5" />
          <Skeleton className="h-3 w-14" />
          <Skeleton className={cn("h-3", widths[idx % widths.length])} />
        </div>
      ))}
    </div>
  )
}
