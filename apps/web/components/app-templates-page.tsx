"use client"

import * as React from "react"
import Link from "next/link"
import { useSearchParams } from "next/navigation"
import { ArrowLeftIcon, ArrowRightIcon, SearchIcon, XIcon } from "lucide-react"

import { AppTemplateLogo } from "@/components/app-template-logo"
import { AppTemplateSetup } from "@/components/app-template-setup"
import { PageHeader } from "@/components/layout/page-header"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button, buttonVariants } from "@/components/ui/button"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyTitle,
} from "@/components/ui/empty"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/components/ui/input-group"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { APP_TEMPLATES_PATH } from "@/lib/app-template-paths"
import type {
  ApplicationRecord,
  AppTemplate,
  ProjectRecord,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { SERVICE_ENGINES } from "@/lib/managed-service-engines"

type CatalogResult = { templates: AppTemplate[] } | { error: true }
const MANAGED_SERVICES_CATEGORY = "Managed Services"

export function AppTemplatesPage({
  templateId,
  projects,
  nodes,
  workspaceLoading,
  onCreated,
}: {
  templateId?: string
  projects: ProjectRecord[]
  nodes: NodeSnapshot[]
  workspaceLoading: boolean
  onCreated: (application: ApplicationRecord, deploymentId?: string) => void
}) {
  const params = useSearchParams()
  const [result, setResult] = React.useState<CatalogResult | null>(null)
  const [attempt, setAttempt] = React.useState(0)

  React.useEffect(() => {
    const controller = new AbortController()
    async function load() {
      try {
        const response = await fetch("/api/upberth/templates", {
          cache: "no-store",
          signal: controller.signal,
        })
        if (!response.ok) throw new Error("Could not load templates")
        const data = (await response.json()) as { templates: AppTemplate[] }
        if (!Array.isArray(data.templates))
          throw new Error("Invalid template catalog")
        if (!controller.signal.aborted) setResult(data)
      } catch {
        if (!controller.signal.aborted) setResult({ error: true })
      }
    }
    void load()
    return () => controller.abort()
  }, [attempt])

  const query = params.toString()
  const backHref = query ? `${APP_TEMPLATES_PATH}?${query}` : APP_TEMPLATES_PATH
  const contextProject = projects.find(
    (project) => project.id === params.get("project")
  )

  if (result && "templates" in result) {
    if (!templateId) {
      return (
        <TemplateCatalog
          templates={result.templates}
          project={contextProject}
        />
      )
    }

    const template = result.templates.find((item) => item.id === templateId)
    if (template) {
      return (
        <AppTemplateSetup
          key={template.id}
          template={template}
          backHref={backHref}
          defaultProjectId={contextProject?.id}
          projects={projects}
          nodes={nodes}
          workspaceLoading={workspaceLoading}
          onCreated={onCreated}
        />
      )
    }

    return (
      <Empty className="border">
        <EmptyHeader>
          <EmptyTitle>Template not found</EmptyTitle>
          <EmptyDescription>
            This template is unavailable in the catalog.
          </EmptyDescription>
        </EmptyHeader>
        <EmptyContent>
          <Link
            href={backHref}
            className={buttonVariants({ variant: "outline" })}
          >
            <ArrowLeftIcon data-icon="inline-start" />
            Back to templates
          </Link>
        </EmptyContent>
      </Empty>
    )
  }

  return (
    <section className="flex flex-col gap-6">
      <PageHeader title="Application Templates" />
      {result ? (
        <Alert variant="destructive">
          <AlertTitle>Could not load templates</AlertTitle>
          <AlertDescription>
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                setResult(null)
                setAttempt((current) => current + 1)
              }}
            >
              Try again
            </Button>
          </AlertDescription>
        </Alert>
      ) : (
        <div
          role="status"
          aria-label="Loading application templates"
          className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3"
        >
          {Array.from({ length: 6 }, (_, index) => (
            <Skeleton key={index} className="h-32 rounded-xl" />
          ))}
        </div>
      )}
    </section>
  )
}

function TemplateCatalog({
  templates,
  project,
}: {
  templates: AppTemplate[]
  project?: ProjectRecord
}) {
  const params = useSearchParams()
  const [queryString, setQueryString] = React.useState(() => params.toString())
  const filters = new URLSearchParams(queryString)
  const search = filters.get("q") ?? ""
  const rawType = filters.get("type")
  const typeFilter =
    rawType === "single" || rawType === "stack" ? rawType : "all"
  const serviceParams = new URLSearchParams()
  const projectId = filters.get("project")
  if (projectId) serviceParams.set("project", projectId)

  const entries = [
    ...templates.map(({ id, name, category, description, kind, tags }) => ({
      logoId: id,
      name,
      category,
      description,
      tags: tags ?? [],
      isStack: kind === "inline_compose",
      href: `${APP_TEMPLATES_PATH}/${encodeURIComponent(id)}${queryString ? `?${queryString}` : ""}`,
    })),
    ...SERVICE_ENGINES.map(({ kind, label, tagline }) => {
      const query = new URLSearchParams(serviceParams)
      query.set("engine", kind)
      return {
        logoId: kind,
        name: label,
        category: MANAGED_SERVICES_CATEGORY,
        description: tagline,
        tags: ["database", "managed", "service", kind],
        isStack: false,
        href: `/services?${query}`,
      }
    }),
  ]
  const categories = [...new Set(entries.map((entry) => entry.category))].sort()
  const category =
    categories.find((name) => name === filters.get("category")) ?? ""
  const query = search.trim().toLowerCase()
  const matches = entries.filter(
    ({ name, category, description, tags, isStack }) => {
      if (typeFilter === "single" && isStack) return false
      if (typeFilter === "stack" && !isStack) return false
      return [name, category, description, ...tags].some((value) =>
        value.toLowerCase().includes(query)
      )
    }
  )
  const visible = matches
    .filter((template) => !category || template.category === category)
    .sort((left, right) =>
      left.name.localeCompare(right.name, "en", { sensitivity: "base" })
    )
  const sections = categories
    .map((name) => ({
      category: name,
      headingId: `template-category-${name
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-|-$/g, "")}`,
      items: visible.filter((template) => template.category === name),
    }))
    .filter((section) => section.items.length > 0)
  const categoryFilters = ["", ...categories].map((name) => ({
    name,
    count: name
      ? matches.filter((template) => template.category === name).length
      : matches.length,
  }))

  function updateFilters(
    nextSearch: string,
    nextCategory: string,
    nextType: "all" | "single" | "stack" = typeFilter
  ) {
    const next = new URLSearchParams(window.location.search)
    if (nextSearch) next.set("q", nextSearch)
    else next.delete("q")
    if (nextCategory) next.set("category", nextCategory)
    else next.delete("category")
    if (nextType !== "all") next.set("type", nextType)
    else next.delete("type")
    const queryString = next.toString()
    setQueryString(queryString)
    window.history.replaceState(
      null,
      "",
      queryString ? `${APP_TEMPLATES_PATH}?${queryString}` : APP_TEMPLATES_PATH
    )
  }

  return (
    <section className="flex min-w-0 flex-col gap-6">
      <PageHeader
        title="Application Templates"
        description={
          project
            ? `Choose an app or managed service to set up in ${project.name}.`
            : "Choose an app or managed service to set up in your workspace."
        }
      />

      <div className="flex min-w-0 flex-col gap-3">
        <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
          <InputGroup className="h-10 w-full sm:max-w-sm">
            <InputGroupAddon>
              <SearchIcon />
            </InputGroupAddon>
            <InputGroupInput
              type="text"
              aria-label="Search templates"
              placeholder="Search templates…"
              value={search}
              onChange={(event) => updateFilters(event.target.value, category)}
            />
            {search && (
              <InputGroupAddon align="inline-end">
                <InputGroupButton
                  size="icon-xs"
                  aria-label="Clear search"
                  onClick={() => updateFilters("", category)}
                >
                  <XIcon />
                </InputGroupButton>
              </InputGroupAddon>
            )}
          </InputGroup>

          <div
            role="group"
            aria-label="Template type"
            className="flex items-center gap-1 self-start rounded-lg border bg-muted/40 p-1"
          >
            {(
              [
                ["all", "All"],
                ["single", "Single app"],
                ["stack", "Stack"],
              ] as const
            ).map(([value, label]) => (
              <Button
                key={value}
                size="sm"
                variant={typeFilter === value ? "secondary" : "ghost"}
                aria-pressed={typeFilter === value}
                onClick={() => updateFilters(search, category, value)}
                className="h-7 rounded-md px-2.5 text-xs"
              >
                {label}
              </Button>
            ))}
          </div>
        </div>

        <div className="sm:hidden">
          <Select
            value={category}
            onValueChange={(value) => updateFilters(search, value ?? "")}
          >
            <SelectTrigger aria-label="Template category" className="w-full">
              <SelectValue>{category || "All categories"}</SelectValue>
            </SelectTrigger>
            <SelectContent alignItemWithTrigger={false}>
              {categoryFilters.map(({ name, count }) => (
                <SelectItem key={name} value={name}>
                  {name || "All categories"} ({count})
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        <div
          role="group"
          aria-label="Template categories"
          className="hidden flex-wrap items-center gap-1 sm:flex"
        >
          {categoryFilters.map(({ name, count }, index) => {
            const active = category === name
            return (
              <React.Fragment key={name || "all"}>
                <button
                  type="button"
                  aria-pressed={active}
                  onClick={() => updateFilters(search, name)}
                  className={
                    active
                      ? "inline-flex h-7 shrink-0 items-center gap-1.5 rounded-md bg-foreground px-2.5 text-xs font-medium text-background shadow-xs transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-background"
                      : "inline-flex h-7 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium text-muted-foreground transition-colors outline-none hover:bg-muted/80 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                  }
                >
                  <span>{name || "All"}</span>
                  <span
                    className={
                      active
                        ? "rounded-sm bg-background/15 px-1 py-px text-[10px] leading-none font-medium tabular-nums text-background/85"
                        : "text-[11px] leading-none tabular-nums text-muted-foreground/65"
                    }
                  >
                    {count}
                  </span>
                </button>
                {index === 0 && (
                  <span
                    aria-hidden="true"
                    className="mx-1 h-4 w-px shrink-0 bg-border"
                  />
                )}
              </React.Fragment>
            )
          })}
        </div>
      </div>

      <div className="flex flex-col gap-6">
        <p role="status" className="text-sm text-muted-foreground">
          {visible.length} {visible.length === 1 ? "template" : "templates"}
        </p>
        {sections.length ? (
          <div className="flex flex-col gap-8">
            {sections.map((section) => (
              <section
                key={section.category}
                aria-labelledby={section.headingId}
                className="flex flex-col gap-3"
              >
                <div className="flex items-baseline justify-between gap-2 border-b pb-2">
                  <h2
                    id={section.headingId}
                    className="text-sm font-semibold tracking-tight"
                  >
                    {section.category}
                  </h2>
                  <span className="text-xs text-muted-foreground tabular-nums">
                    {section.items.length}
                  </span>
                </div>
                <ul className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                  {section.items.map((template) => (
                    <li key={template.href} className="min-w-0">
                      <Link
                        href={template.href}
                        prefetch={false}
                        className="group flex h-full min-h-28 flex-col gap-3 rounded-xl border bg-card p-4 text-card-foreground shadow-xs transition-colors outline-none hover:border-ring/40 hover:bg-muted/35 focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        <div className="flex items-center gap-3">
                          <AppTemplateLogo templateId={template.logoId} />
                          <div className="flex min-w-0 flex-1 items-center gap-2">
                            <h3 className="min-w-0 text-sm font-semibold break-words">
                              {template.name}
                            </h3>
                            {template.isStack && (
                              <Badge
                                variant="outline"
                                className="shrink-0 rounded-md px-1.5 py-0 text-[10px] font-medium text-muted-foreground"
                              >
                                Stack
                              </Badge>
                            )}
                          </div>
                          <ArrowRightIcon
                            aria-hidden="true"
                            className="size-4 shrink-0 self-start text-muted-foreground transition-colors group-hover:text-foreground"
                          />
                        </div>
                        <p className="text-sm leading-snug text-muted-foreground">
                          {template.description}
                        </p>
                      </Link>
                    </li>
                  ))}
                </ul>
              </section>
            ))}
          </div>
        ) : (
          <Empty className="border">
            <EmptyHeader>
              <EmptyTitle>No templates found</EmptyTitle>
              <EmptyDescription>
                Try another search or category.
              </EmptyDescription>
            </EmptyHeader>
            {Boolean(search || category || typeFilter !== "all") && (
              <EmptyContent>
                <Button
                  variant="outline"
                  onClick={() => updateFilters("", "", "all")}
                >
                  Clear filters
                </Button>
              </EmptyContent>
            )}
          </Empty>
        )}
      </div>
    </section>
  )
}
