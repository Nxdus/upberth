"use client"

import * as React from "react"
import {
  DatabaseIcon,
  HardDriveIcon,
  LayersIcon,
  PlusIcon,
  ServerIcon,
} from "lucide-react"

import { TableCardSkeleton } from "@/components/loading-states"
import { PageHeader } from "@/components/layout/page-header"
import { StatusIndicator } from "@/components/status-indicator"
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
import {
  Empty,
  EmptyContent,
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
  // Provision modal state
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
  const projectNameById = new Map(
    projects.map((project) => [project.id, project.name])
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
    <div className="flex flex-col gap-5">
      <PageHeader
        title="Managed Services"
        actions={
          canManage && (
            <Button size="sm" onClick={() => openProvisionModal("postgres")}>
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
        <Empty className="border bg-card py-12">
          <EmptyHeader>
            <EmptyTitle>Unable to load services</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button
              size="sm"
              variant="outline"
              disabled={refreshing}
              onClick={onRetry}
            >
              {refreshing && <Spinner data-icon="inline-start" />}
              Retry
            </Button>
          </EmptyContent>
        </Empty>
      ) : services.length === 0 ? (
        <Empty className="border bg-card py-12">
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <DatabaseIcon />
            </EmptyMedia>
            <EmptyTitle>No managed services yet</EmptyTitle>
          </EmptyHeader>
          {canManage && (
            <EmptyContent className="max-w-xl">
              <div className="grid w-full grid-cols-1 gap-px border bg-border sm:grid-cols-3">
                {SERVICE_ENGINES.map((engine) => {
                  const Icon = engine.icon
                  return (
                    <button
                      key={engine.kind}
                      type="button"
                      onClick={() => openProvisionModal(engine.kind)}
                      className="flex flex-col items-start gap-2 bg-background p-3.5 text-left transition-colors hover:bg-muted/50"
                    >
                      <Icon className="size-4 text-muted-foreground" />
                      <div className="flex flex-col gap-0.5">
                        <span className="font-medium text-foreground">
                          {engine.label}
                        </span>
                        <span className="text-xs text-muted-foreground">
                          {engine.tagline}
                        </span>
                      </div>
                    </button>
                  )
                })}
              </div>
            </EmptyContent>
          )}
        </Empty>
      ) : visibleServices.length === 0 ? (
        <Empty className="border">
          <EmptyHeader>
            <EmptyTitle>No matching services</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button variant="outline" onClick={() => setQuery("")}>
              Clear search
            </Button>
          </EmptyContent>
        </Empty>
      ) : (
        <div className="border bg-card">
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
                            <button
                              type="button"
                              onClick={(e) => {
                                e.stopPropagation()
                                onSelectService(svc.id)
                              }}
                              className="truncate rounded-none text-left font-medium underline-offset-4 hover:underline focus-visible:underline focus-visible:ring-1 focus-visible:ring-ring focus-visible:outline-none"
                            >
                              {svc.name}
                            </button>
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
        </div>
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
            <div className="grid grid-cols-3 gap-px border bg-border">
              {SERVICE_ENGINES.map((engine) => {
                const Icon = engine.icon
                const active = kind === engine.kind
                return (
                  <button
                    key={engine.kind}
                    type="button"
                    onClick={() => selectEngine(engine.kind)}
                    className={cn(
                      "flex flex-col items-start gap-1.5 bg-card p-3 text-left text-xs transition-colors hover:bg-muted/50",
                      active &&
                        "bg-accent text-accent-foreground ring-1 ring-primary ring-inset"
                    )}
                  >
                    <Icon className="size-4 text-muted-foreground" />
                    <span className="font-medium">{engine.label}</span>
                    <span className="font-mono text-muted-foreground tabular-nums">
                      :{engine.defaultPort}
                    </span>
                  </button>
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
                size="sm"
                variant="outline"
                onClick={() => setProvisionOpen(false)}
              >
                Cancel
              </Button>
              <Button type="submit" size="sm" disabled={submitting}>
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
