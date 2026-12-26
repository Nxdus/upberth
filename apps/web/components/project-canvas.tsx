"use client"

import * as React from "react"
import Link from "next/link"
import { BoxIcon, DatabaseIcon } from "lucide-react"

import { StatusIndicator } from "@/components/status-indicator"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyTitle,
} from "@/components/ui/empty"
import { Skeleton } from "@/components/ui/skeleton"
import type {
  ApplicationRecord,
  ApplicationServiceLinkRecord,
  ManagedServiceRecord,
  ProjectRecord,
} from "@/lib/api-types"

type ApplicationLinks = {
  id: string
  links: ApplicationServiceLinkRecord[] | null
}

export function ProjectCanvas({
  apps,
  services,
  project,
}: {
  apps: ApplicationRecord[]
  services: ManagedServiceRecord[]
  project: ProjectRecord
}) {
  const appIds = apps.map((app) => app.id).join(",")
  const [attempt, retry] = React.useReducer((value: number) => value + 1, 0)
  const [result, setResult] = React.useState<{
    key: string
    apps: ApplicationLinks[]
  }>()
  const key = `${appIds}:${attempt}`
  React.useEffect(() => {
    if (!appIds) return
    const controller = new AbortController()
    const ids = appIds.split(",")

    async function load() {
      const records: ApplicationLinks[] = []
      for (let i = 0; i < ids.length && !controller.signal.aborted; i += 4) {
        const batch = await Promise.all(
          ids.slice(i, i + 4).map(async (id): Promise<ApplicationLinks> => {
            try {
              const res = await fetch(
                `/api/upberth/applications/${encodeURIComponent(id)}/service-links`,
                { signal: controller.signal }
              )
              if (!res.ok) return { id, links: null }
              const data = (await res.json()) as {
                links: ApplicationServiceLinkRecord[]
              }
              return {
                id,
                links: data.links.filter(
                  (link) =>
                    link.application_id === id &&
                    link.workspace_id === project.workspace_id
                ),
              }
            } catch {
              return { id, links: null }
            }
          })
        )
        records.push(...batch)
      }
      if (!controller.signal.aborted) setResult({ key, apps: records })
    }
    void load()
    return () => controller.abort()
  }, [appIds, key, project.workspace_id])

  const records = result?.key === key ? result.apps : undefined
  const loadedServices = new Set(
    (records ?? []).flatMap(
      (record) => record.links?.map((link) => link.service_id) ?? []
    )
  )
  const unlinked = services.filter((service) => !loadedServices.has(service.id))
  const partial = records?.some((record) => record.links === null)
  return (
    <section
      aria-label="Project canvas"
      className="flex flex-col gap-4 border bg-muted/40 p-4"
    >
      <div>
        <h3 className="font-heading text-sm font-semibold">
          Service relationships
        </h3>
        <p className="text-xs text-muted-foreground">
          Connections reflect saved application service links in the selected
          view.
        </p>
      </div>
      {appIds && !records && (
        <Skeleton aria-label="Loading service links" className="h-24" />
      )}
      {partial && (
        <Alert>
          <AlertTitle>Some service links could not be loaded</AlertTitle>
          <AlertDescription>
            <Button
              size="sm"
              variant="outline"
              onClick={retry}
              className="active:bg-muted disabled:opacity-50"
            >
              Retry
            </Button>
          </AlertDescription>
        </Alert>
      )}
      {records?.map((record) => {
        const app = apps.find((item) => item.id === record.id)
        if (!app) return null
        const links = [
          ...new Map(
            (record.links ?? []).map((link) => [link.service_id, link])
          ).values(),
        ]
        return (
          <div
            key={app.id}
            className="grid grid-cols-1 items-start gap-2 sm:grid-cols-[minmax(0,1fr)_3rem_minmax(0,1fr)] sm:gap-0"
          >
            <Link
              href={`/applications/${app.project_id}/${app.id}`}
              className="flex min-w-0 items-center gap-2 border bg-background p-3 text-sm font-medium hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring"
            >
              <BoxIcon className="size-4 shrink-0" aria-hidden="true" />
              <span className="min-w-0 break-words">{app.name}</span>
            </Link>
            {links.length > 0 && (
              <div
                aria-hidden="true"
                className="mt-6 hidden border-t sm:block"
              />
            )}
            <ul
              aria-label={`Services linked to ${app.name}`}
              className="flex min-w-0 flex-col gap-2 sm:col-start-3"
            >
              {links.map((link) => (
                <li key={link.service_id}>
                  <Link
                    href={`/services/${link.service_id}`}
                    className="flex min-w-0 flex-wrap items-center gap-2 border bg-background p-3 text-sm hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring"
                  >
                    <DatabaseIcon
                      className="size-4 shrink-0"
                      aria-hidden="true"
                    />
                    <span className="min-w-0 font-medium break-words">
                      {link.service_name}
                    </span>
                    <StatusIndicator status={link.service_status} />
                    {link.service_project_id !== project.id && (
                      <span className="text-xs text-muted-foreground">
                        Outside this project
                      </span>
                    )}
                  </Link>
                </li>
              ))}
              {links.length === 0 && (
                <li className="self-start px-3 py-3 text-sm text-muted-foreground">
                  {record.links
                    ? "No linked services"
                    : "Service links unavailable"}
                </li>
              )}
            </ul>
          </div>
        )
      })}
      {(!apps.length || records) && unlinked.length > 0 && (
        <div className="flex flex-col gap-2 border-t pt-3">
          <h4 className="text-sm font-medium">Other project services</h4>
          <ul className="flex flex-wrap gap-2">
            {unlinked.map((service) => (
              <li key={service.id}>
                <Link
                  href={`/services/${service.id}`}
                  className="inline-flex border bg-background px-3 py-2 text-sm hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring"
                >
                  {service.name}
                </Link>
              </li>
            ))}
          </ul>
        </div>
      )}
      {apps.length === 0 && services.length === 0 && (
        <Empty>
          <EmptyHeader>
            <EmptyTitle>No resources in this view</EmptyTitle>
            <EmptyDescription>
              Choose another environment or clear the search to see more
              resources.
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      )}
    </section>
  )
}
