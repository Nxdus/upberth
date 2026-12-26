"use client"

import * as React from "react"
import {
  DatabaseIcon,
  HardDriveIcon,
  LayersIcon,
  PlusIcon,
  ServerIcon,
} from "lucide-react"

import { PageHeader } from "@/components/layout/page-header"
import { TableCardSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty"
import { Field, FieldGroup, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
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
import type {
  ManagedServiceKind,
  ManagedServiceRecord,
  ProjectRecord,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import { cn } from "@/lib/utils"

const SERVICE_ENGINES: Array<{
  kind: ManagedServiceKind
  label: string
  tagline: string
  defaultPort: string
  exampleName: string
  icon: React.ComponentType<{ className?: string }>
}> = [
  {
    kind: "postgres",
    label: "PostgreSQL 17",
    tagline: "Relational SQL",
    defaultPort: "15432",
    exampleName: "primary-db",
    icon: DatabaseIcon,
  },
  {
    kind: "redis",
    label: "Redis 7",
    tagline: "In-memory cache",
    defaultPort: "16379",
    exampleName: "app-cache",
    icon: LayersIcon,
  },
  {
    kind: "seaweedfs",
    label: "SeaweedFS S3",
    tagline: "Object storage",
    defaultPort: "18333",
    exampleName: "object-storage",
    icon: HardDriveIcon,
  },
  {
    kind: "mysql",
    label: "MySQL 8.4",
    tagline: "Relational SQL",
    defaultPort: "13306",
    exampleName: "mysql-db",
    icon: DatabaseIcon,
  },
  {
    kind: "mariadb",
    label: "MariaDB 11",
    tagline: "MySQL-compatible SQL",
    defaultPort: "13307",
    exampleName: "mariadb-db",
    icon: DatabaseIcon,
  },
  {
    kind: "mongodb",
    label: "MongoDB 8",
    tagline: "Document NoSQL",
    defaultPort: "27017",
    exampleName: "mongo-db",
    icon: DatabaseIcon,
  },
  {
    kind: "valkey",
    label: "Valkey 8",
    tagline: "Redis-compatible cache",
    defaultPort: "16380",
    exampleName: "valkey-cache",
    icon: LayersIcon,
  },
  {
    kind: "meilisearch",
    label: "Meilisearch",
    tagline: "Search engine",
    defaultPort: "17700",
    exampleName: "search",
    icon: HardDriveIcon,
  },
]

const ENGINE_BY_KIND = Object.fromEntries(
  SERVICE_ENGINES.map((e) => [e.kind, e])
) as Record<ManagedServiceKind, (typeof SERVICE_ENGINES)[number]>

export function formatServiceEngineLabel(
  kind: ManagedServiceKind,
  image?: string | null
): string {
  const baseName =
    ENGINE_BY_KIND[kind]?.label.replace(/\s+\d+(\.\d+)?$/, "") ?? kind
  if (!image) return ENGINE_BY_KIND[kind].label
  const tag = image.split(":")[1]
  const major = tag?.match(/^(\d+)/)?.[1]
  if (major && kind !== "seaweedfs" && kind !== "meilisearch") {
    return `${baseName} ${major}`
  }
  return baseName
}

export function ServicesPanel({
  projects,
  canManage,
  nodes,
  services,
  servicesStatus,
  refreshing,
  onRetry,
  onSelectService,
  onServicesChanged,
}: {
  projects: ProjectRecord[]
  canManage: boolean
  nodes: NodeSnapshot[]
  services: ManagedServiceRecord[]
  servicesStatus: "loading" | "ready" | "error"
  refreshing: boolean
  onRetry: () => void
  onSelectService?: (serviceId: string) => void
  onServicesChanged?: () => void
}) {
  const [provisionOpen, setProvisionOpen] = React.useState(false)
  const [query, setQuery] = React.useState("")
  const [projectId, setProjectId] = React.useState("none")
  const [name, setName] = React.useState("")
  const [kind, setKind] = React.useState<ManagedServiceKind>("postgres")
  const [nodeId, setNodeId] = React.useState("none")
  const [port, setPort] = React.useState("15432")
  const [submitting, setSubmitting] = React.useState(false)

  const nodeNameById = React.useMemo(
    () => new Map(nodes.map((n) => [n.node_id, n.node_name])),
    [nodes]
  )
  const projectNameById = React.useMemo(
    () => new Map(projects.map((project) => [project.id, project.name])),
    [projects]
  )
  const term = query.trim().toLowerCase()
  const visibleServices = services.filter((service) =>
    [
      service.name,
      service.kind,
      projectNameById.get(service.project_id ?? "") ?? "Workspace",
    ].some((value) => value.toLowerCase().includes(term))
  )

  const defaultOnlineNodeId = React.useMemo(
    () => nodes.find((n) => n.status === "online")?.node_id ?? "none",
    [nodes]
  )

  function openProvisionModal(presetKind: ManagedServiceKind = "postgres") {
    if (!canManage) return
    const engine = ENGINE_BY_KIND[presetKind]
    setKind(presetKind)
    setPort(engine.defaultPort)
    setNodeId(defaultOnlineNodeId)
    setName("")
    setProjectId("none")
    setProvisionOpen(true)
  }

  function selectEngine(nextKind: ManagedServiceKind) {
    setKind(nextKind)
    setPort(ENGINE_BY_KIND[nextKind].defaultPort)
  }

  async function handleCreateService(e: React.FormEvent) {
    e.preventDefault()
    if (!canManage || submitting) return
    setSubmitting(true)
    try {
      const res = await fetch("/api/upberth/services", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: name.trim(),
          kind,
          project_id: projectId === "none" ? null : projectId,
          node_id: nodeId === "none" ? null : nodeId,
          host_port: Number(port) || undefined,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Failed to provision service",
          description: (data as { error?: string }).error,
        })
        return
      }
      const createdName = name.trim()
      setProvisionOpen(false)
      setName("")
      toast.add({
        type: "success",
        title: "Managed service provisioned",
        description: createdName,
      })
      onServicesChanged?.()
    } finally {
      setSubmitting(false)
    }
  }

  const selectedNodeLabel =
    nodeId === "none"
      ? "Unassigned"
      : (nodeNameById.get(nodeId) ?? "Unassigned")

  return (
    <div className="flex flex-1 flex-col gap-6">
      <PageHeader
        title="Managed Services"
        description="Provision and manage databases, caches, and object storage."
        actions={
          canManage && (
            <Button onClick={() => openProvisionModal("postgres")}>
              <PlusIcon data-icon="inline-start" />
              New Service
            </Button>
          )
        }
      />

      {services.length > 0 && (
        <Input
          aria-label="Search services"
          placeholder="Search by service, engine or project"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          className="w-full sm:max-w-sm"
        />
      )}

      {servicesStatus === "loading" ? (
        <TableCardSkeleton
          headers={["Service", "Engine", "Node", "Status", "Port"]}
          columns={["text", "badge", "mono", "status", "short"]}
          rows={3}
          label="Loading managed services…"
        />
      ) : servicesStatus === "error" ? (
        <Empty className="min-h-80 border md:max-h-[600px]">
          <EmptyHeader>
            <EmptyTitle>Unable to load services</EmptyTitle>
            <EmptyDescription>
              Could not load managed services from the control plane.
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button variant="outline" disabled={refreshing} onClick={onRetry}>
              {refreshing && <Spinner data-icon="inline-start" />}
              Retry
            </Button>
          </EmptyContent>
        </Empty>
      ) : services.length === 0 ? (
        <Empty className="min-h-80 border md:max-h-[600px]">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <DatabaseIcon />
            </EmptyMedia>
            <EmptyTitle>No managed services yet</EmptyTitle>
            <EmptyDescription>
              Choose an engine below to provision a database, cache, or S3
              storage container.
            </EmptyDescription>
          </EmptyHeader>
          {canManage && (
            <EmptyContent className="max-w-2xl">
              <div className="grid w-full grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
                {SERVICE_ENGINES.map((engine) => {
                  const Icon = engine.icon
                  return (
                    <Button
                      key={engine.kind}
                      type="button"
                      variant="outline"
                      onClick={() => openProvisionModal(engine.kind)}
                      className="h-auto flex-col items-start gap-2 rounded-lg border bg-card p-3.5 text-left font-normal whitespace-normal hover:border-foreground/25 hover:bg-muted/40"
                    >
                      <Icon className="text-muted-foreground" />
                      <div className="flex flex-col gap-0.5">
                        <span className="font-medium text-foreground">
                          {engine.label}
                        </span>
                        <span className="text-xs text-muted-foreground">
                          {engine.tagline}
                        </span>
                      </div>
                    </Button>
                  )
                })}
              </div>
            </EmptyContent>
          )}
        </Empty>
      ) : visibleServices.length === 0 ? (
        <Empty className="min-h-80 border md:max-h-[600px]">
          <EmptyHeader>
            <EmptyTitle>No matching services</EmptyTitle>
            <EmptyDescription>
              Try a different name, engine, or project filter.
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button variant="outline" onClick={() => setQuery("")}>
              Clear search
            </Button>
          </EmptyContent>
        </Empty>
      ) : (
        <Card>
          <CardContent>
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Service</TableHead>
                  <TableHead className="hidden sm:table-cell">Engine</TableHead>
                  <TableHead className="hidden sm:table-cell">Node</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead className="hidden md:table-cell">Port</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {visibleServices.map((svc) => {
                  const engine = ENGINE_BY_KIND[svc.kind]
                  const Icon = engine.icon
                  return (
                    <TableRow
                      key={svc.id}
                      className={cn(onSelectService && "cursor-pointer")}
                      onClick={() => onSelectService?.(svc.id)}
                    >
                      <TableCell>
                        <div className="flex items-center gap-2.5">
                          <Icon className="size-4 shrink-0 text-muted-foreground" />
                          <div className="flex min-w-0 flex-col">
                            {onSelectService ? (
                              <Button
                                type="button"
                                variant="link"
                                size="sm"
                                onClick={(e) => {
                                  e.stopPropagation()
                                  onSelectService(svc.id)
                                }}
                                className="h-auto justify-start truncate p-0 font-medium text-foreground"
                              >
                                {svc.name}
                              </Button>
                            ) : (
                              <span className="truncate font-medium">
                                {svc.name}
                              </span>
                            )}
                            <span className="truncate font-mono text-xs text-muted-foreground">
                              {svc.container_name}
                              <span className="md:hidden">
                                {" "}
                                (:{svc.host_port})
                              </span>
                            </span>
                            <span className="text-xs text-muted-foreground sm:hidden">
                              {formatServiceEngineLabel(svc.kind, svc.image)}
                            </span>
                            <span className="text-xs text-muted-foreground">
                              {svc.project_id
                                ? (projectNameById.get(svc.project_id) ??
                                  "Assigned project")
                                : "Workspace service"}
                            </span>
                          </div>
                        </div>
                      </TableCell>
                      <TableCell className="hidden sm:table-cell">
                        <Badge variant="outline">
                          {formatServiceEngineLabel(svc.kind, svc.image)}
                        </Badge>
                      </TableCell>
                      <TableCell className="hidden text-muted-foreground sm:table-cell">
                        <span className="inline-flex items-center gap-1.5 font-mono text-xs">
                          <ServerIcon className="size-3.5 shrink-0" />
                          {svc.node_id
                            ? (nodeNameById.get(svc.node_id) ?? "Assigned")
                            : "Unassigned"}
                        </span>
                      </TableCell>
                      <TableCell>
                        <StatusIndicator status={svc.status} />
                      </TableCell>
                      <TableCell className="hidden font-mono text-xs text-muted-foreground tabular-nums md:table-cell">
                        :{svc.host_port}
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      )}

      {/* Provision Service Modal */}
      <Dialog open={provisionOpen} onOpenChange={setProvisionOpen}>
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>New Managed Service</DialogTitle>
            <DialogDescription>
              Provision a database, cache, or S3 storage container with
              encrypted credentials.
            </DialogDescription>
          </DialogHeader>

          <form onSubmit={handleCreateService} className="flex flex-col gap-4">
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
              {SERVICE_ENGINES.map((engine) => {
                const Icon = engine.icon
                const active = kind === engine.kind
                return (
                  <Button
                    key={engine.kind}
                    type="button"
                    variant="outline"
                    aria-pressed={active}
                    onClick={() => selectEngine(engine.kind)}
                    className={cn(
                      "h-auto flex-col items-start gap-1.5 rounded-lg border bg-card p-3 text-left text-xs font-normal whitespace-normal hover:border-foreground/25 hover:bg-muted/40",
                      active &&
                        "border-primary bg-accent text-accent-foreground hover:border-primary"
                    )}
                  >
                    <Icon className="text-muted-foreground" />
                    <span className="font-medium text-foreground">
                      {engine.label}
                    </span>
                    <span className="font-mono text-muted-foreground tabular-nums">
                      :{engine.defaultPort}
                    </span>
                  </Button>
                )
              })}
            </div>

            <FieldGroup>
              <Field>
                <FieldLabel>Project</FieldLabel>
                <Select
                  value={projectId}
                  onValueChange={(value) => setProjectId(value ?? "none")}
                >
                  <SelectTrigger aria-label="Project">
                    <SelectValue>
                      {projectNameById.get(projectId) ?? "Workspace service"}
                    </SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectGroup>
                      <SelectItem value="none">Workspace service</SelectItem>
                      {projects.map((project) => (
                        <SelectItem key={project.id} value={project.id}>
                          {project.name}
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel htmlFor="svc-name">Service Name</FieldLabel>
                <Input
                  id="svc-name"
                  required
                  placeholder={ENGINE_BY_KIND[kind].exampleName}
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <Field>
                  <FieldLabel>Target Node</FieldLabel>
                  <Select
                    value={nodeId}
                    onValueChange={(v) => setNodeId(v ?? "none")}
                  >
                    <SelectTrigger className="w-full">
                      <SelectValue>{selectedNodeLabel}</SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        <SelectItem value="none">Unassigned</SelectItem>
                        {nodes.map((n) => (
                          <SelectItem key={n.node_id} value={n.node_id}>
                            {n.node_name}
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </Field>

                <Field>
                  <FieldLabel htmlFor="svc-port">Host Port</FieldLabel>
                  <Input
                    id="svc-port"
                    type="number"
                    min={1}
                    max={65535}
                    className="font-mono tabular-nums"
                    value={port}
                    onChange={(e) => setPort(e.target.value)}
                  />
                </Field>
              </div>
            </FieldGroup>

            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={() => setProvisionOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" disabled={submitting}>
                {submitting ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <PlusIcon data-icon="inline-start" />
                )}
                {submitting ? "Provisioning…" : "Provision Service"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  )
}
