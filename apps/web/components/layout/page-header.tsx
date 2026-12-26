import type { ReactNode } from "react"

export function PageHeader({
  title,
  status,
  actions,
}: {
  title: string
  status?: ReactNode
  actions?: ReactNode
}) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-3">
      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
        <h1 className="min-w-0 font-heading text-xl font-semibold tracking-tight break-words sm:text-2xl">
          {title}
        </h1>
        {status}
      </div>
      {actions && (
        <div className="flex flex-wrap items-center gap-2">{actions}</div>
      )}
    </div>
  )
}
