"use client"

import * as React from "react"
import { useSearchParams } from "next/navigation"
import { DatabaseIcon, PlusIcon, ServerIcon } from "lucide-react"

import { AppTemplateLogo } from "@/components/app-template-logo"
import { PageHeader } from "@/components/layout/page-header"
import { TableCardSkeleton } from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { PortConflictAlert } from "@/components/port-conflict-alert"
import {
  checkNodePorts,
  type NodePortCheckResponse,
  type PortConflictErrorPayload,
} from "@/lib/ports"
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
import {
  ENGINE_BY_KIND,
  formatServiceEngineLabel,
  SERVICE_ENGINES,
} from "@/lib/managed-service-engines"
import { cn } from "@/lib/utils"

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
  const params = useSearchParams()
  const [selectedEngine, setSelectedEngine] =
    React.useState<ManagedServiceKind | null>(null)
  const [query, setQuery] = React.useState("")
  const linkedKind = SERVICE_ENGINES.find(
    (engine) => engine.kind === params.get("engine")
  )?.kind
  const provisionKind = canManage ? (linkedKind ?? selectedEngine) : null
  const provisionProjectId = linkedKind ? params.get("project") : null

  function closeProvision() {
    setSelectedEngine(null)
    if (linkedKind) {
      const url = new URL(window.location.href)
      url.searchParams.delete("engine")
      url.searchParams.delete("project")
      window.history.replaceState(null, "", url)
    }
  }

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

  return (
    <div className="flex flex-1 flex-col gap-6">
      <PageHeader
        title="Managed Services"
        description="Provision and manage databases, caches, and object storage."
        actions={
          canManage && (
            <Button onClick={() => setSelectedEngine("postgres")}>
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
                {SERVICE_ENGINES.map((engine) => (
                  <Button
                    key={engine.kind}
                    type="button"
                    variant="outline"
                    onClick={() => setSelectedEngine(engine.kind)}
                    className="h-auto flex-col items-start gap-2 rounded-lg border bg-card p-3.5 text-left font-normal whitespace-normal hover:border-foreground/25 hover:bg-muted/40"
                  >
                    <AppTemplateLogo templateId={engine.kind} />
                    <div className="flex flex-col gap-0.5">
                      <span className="font-medium text-foreground">
                        {engine.label}
                      </span>
                      <span className="text-xs text-muted-foreground">
                        {engine.tagline}
                      </span>
                    </div>
                  </Button>
                ))}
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
                {visibleServices.map((svc) => (
                  <TableRow
                    key={svc.id}
                    className={cn(onSelectService && "cursor-pointer")}
                    onClick={() => onSelectService?.(svc.id)}
                  >
                    <TableCell>
                      <div className="flex items-center gap-2.5">
                        <AppTemplateLogo templateId={svc.kind} size="compact" />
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
                ))}
              </TableBody>
            </Table>
          </CardContent>
        </Card>
      )}

      {provisionKind && (
        <ProvisionServiceDialog
          key={`${provisionKind}:${provisionProjectId ?? ""}`}
          initialKind={provisionKind}
          initialProjectId={provisionProjectId}
          projects={projects}
          nodes={nodes}
          onClose={closeProvision}
          onServicesChanged={onServicesChanged}
        />
      )}
    </div>
  )
}

function ProvisionServiceDialog({
  initialKind,
  initialProjectId,
  projects,
  nodes,
  onClose,
  onServicesChanged,
}: {
  initialKind: ManagedServiceKind
  initialProjectId: string | null
  projects: ProjectRecord[]
  nodes: NodeSnapshot[]
  onClose: () => void
  onServicesChanged?: () => void
}) {
  const [projectOverride, setProjectId] = React.useState<string | null>(null)
  const [name, setName] = React.useState("")
  const [kind, setKind] = React.useState(initialKind)
  const [nodeOverride, setNodeId] = React.useState<string | null>(null)
  const [port, setPort] = React.useState(
    ENGINE_BY_KIND[initialKind].defaultPort
  )
  const [portCheck, setPortCheck] =
    React.useState<NodePortCheckResponse | null>(null)
  const [forceOverride, setForceOverride] = React.useState(false)
  const [overrideReason, setOverrideReason] = React.useState("")
  const [submitting, setSubmitting] = React.useState(false)
  const selectedProject = projects.find(
    (project) => project.id === (projectOverride ?? initialProjectId)
  )
  const projectId = selectedProject?.id ?? "none"
  const nodeId =
    nodeOverride ??
    nodes.find((node) => node.status === "online")?.node_id ??
    "none"
  const selectedNodeLabel =
    nodes.find((node) => node.node_id === nodeId)?.node_name ?? "Unassigned"

  function selectEngine(nextKind: ManagedServiceKind) {
    setKind(nextKind)
    setPort(ENGINE_BY_KIND[nextKind].defaultPort)
    setForceOverride(false)
  }

  const parsedServicePort = Number(port)
  const canCheckServicePort =
    nodeId !== "none" &&
    Number.isInteger(parsedServicePort) &&
    parsedServicePort >= 1 &&
    parsedServicePort <= 65535
  React.useEffect(() => {
    if (!canCheckServicePort) return
    let active = true
    const timer = window.setTimeout(() => {
      void checkNodePorts(nodeId, [
        { port: parsedServicePort, protocol: "tcp", host_ip: "127.0.0.1" },
      ])
        .then((res) => {
          if (active) setPortCheck(res)
        })
        .catch(() => {})
    }, 250)
    return () => {
      active = false
      window.clearTimeout(timer)
    }
  }, [nodeId, parsedServicePort, canCheckServicePort])
  const visiblePortCheck =
    canCheckServicePort && portCheck?.node_id === nodeId ? portCheck : null

  async function handleCreateService(e: React.FormEvent) {
    e.preventDefault()
    if (submitting) return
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
          force_override: forceOverride,
          override_reason: forceOverride ? overrideReason.trim() : undefined,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        const errPayload = data as PortConflictErrorPayload
        if (res.status === 409 && errPayload.conflicts?.length) {
          setPortCheck({
            node_id: nodeId,
            online: true,
            scan_fresh: true,
            scan_warning: errPayload.scan_warning,
            can_override: Boolean(errPayload.can_override),
            ok: false,
            conflicts: errPayload.conflicts,
            suggestions: errPayload.suggestions ?? {},
          })
        }
        toast.add({
          type: "error",
          title: "Failed to provision service",
          description: errPayload.error,
        })
        return
      }
      const createdName = name.trim()
      onClose()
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

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
    >
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>New Managed Service</DialogTitle>
          <DialogDescription>
            Provision a database, cache, or S3 storage container with encrypted
            credentials.
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={handleCreateService} className="flex flex-col gap-4">
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
            {SERVICE_ENGINES.map((engine) => {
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
                  <AppTemplateLogo templateId={engine.kind} size="compact" />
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
                    {selectedProject?.name ?? "Workspace service"}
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
                  onChange={(e) => {
                    setPort(e.target.value)
                    setForceOverride(false)
                  }}
                />
              </Field>
            </div>
            {visiblePortCheck && (
              <PortConflictAlert
                conflicts={visiblePortCheck.conflicts}
                scanWarning={visiblePortCheck.scan_warning}
                canOverride={visiblePortCheck.can_override}
                forceOverride={forceOverride}
                overrideReason={overrideReason}
                onForceOverrideChange={setForceOverride}
                onOverrideReasonChange={setOverrideReason}
                onPickPort={(p) => {
                  setPort(String(p))
                  setForceOverride(false)
                }}
              />
            )}
          </FieldGroup>

          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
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
  )
}
