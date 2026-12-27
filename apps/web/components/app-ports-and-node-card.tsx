"use client"

import * as React from "react"
import { SaveIcon, ServerIcon } from "lucide-react"

import { ComposePortOverridesEditor } from "@/components/compose-port-overrides-editor"
import { PortConflictAlert } from "@/components/port-conflict-alert"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import { Field, FieldLabel } from "@/components/ui/field"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"
import type { ApplicationRecord } from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import {
  checkNodePorts,
  parseAppComposePorts,
  saveAppComposePorts,
  type ComposePortOverride,
  type NodePortCheckResponse,
  type ParseComposePortsResponse,
  type PortConflictErrorPayload,
} from "@/lib/ports"

export function AppPortsAndNodeCard({
  app,
  nodes,
  canManage,
  onAppUpdated,
}: {
  app: ApplicationRecord
  nodes: NodeSnapshot[]
  canManage: boolean
  onAppUpdated: (next: ApplicationRecord) => void
}) {
  const isCompose = app.build_strategy === "compose"
  const [nodeOverride, setNodeOverride] = React.useState<string | null>(null)
  const selectedNodeId = nodeOverride ?? app.node_id ?? "none"
  const [savingNode, setSavingNode] = React.useState(false)
  const [nodeCheck, setNodeCheck] =
    React.useState<NodePortCheckResponse | null>(null)
  const [nodeForceOverride, setNodeForceOverride] = React.useState(false)
  const [nodeOverrideReason, setNodeOverrideReason] = React.useState("")

  const [composeInfo, setComposeInfo] =
    React.useState<ParseComposePortsResponse | null>(null)
  const [overrides, setOverrides] = React.useState<ComposePortOverride[]>([])
  const [loadingPorts, setLoadingPorts] = React.useState(false)
  const [savingPorts, setSavingPorts] = React.useState(false)
  const [portForceOverride, setPortForceOverride] = React.useState(false)
  const [portOverrideReason, setPortOverrideReason] = React.useState("")

  const loadComposePorts = React.useCallback(
    async (customOverrides?: ComposePortOverride[]) => {
      if (!isCompose) return
      setLoadingPorts(true)
      try {
        const res = await parseAppComposePorts(app.id, customOverrides)
        setComposeInfo(res)
        if (!customOverrides) {
          setOverrides(res.overrides)
        }
      } catch {
        // Keep UI usable even if git repo file is unreachable
      } finally {
        setLoadingPorts(false)
      }
    },
    [app.id, isCompose]
  )

  React.useEffect(() => {
    if (!isCompose) return
    let active = true
    void parseAppComposePorts(app.id)
      .then((res) => {
        if (!active) return
        setComposeInfo(res)
        setOverrides(res.overrides)
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [isCompose, app.id])

  // Check target node for port collisions when switching Node
  const activeTargetNode =
    selectedNodeId === "none" || selectedNodeId === app.node_id
      ? null
      : selectedNodeId
  React.useEffect(() => {
    if (!activeTargetNode || !isCompose) return
    const candidates = (composeInfo?.ports ?? [])
      .filter((p) => p.effective_host_port != null)
      .map((p) => ({
        port: p.effective_host_port!,
        protocol: p.protocol,
        host_ip: p.host_ip ?? "0.0.0.0",
        label: p.service,
      }))
    if (candidates.length === 0) return
    let active = true
    const timer = window.setTimeout(() => {
      void checkNodePorts(activeTargetNode, candidates, {
        application_id: app.id,
      })
        .then((res) => {
          if (active) setNodeCheck(res)
        })
        .catch(() => {})
    }, 200)
    return () => {
      active = false
      window.clearTimeout(timer)
    }
  }, [activeTargetNode, app.id, isCompose, composeInfo?.ports])
  const visibleNodeCheck =
    activeTargetNode && nodeCheck?.node_id === activeTargetNode
      ? nodeCheck
      : null

  async function saveNodeAssignment() {
    setSavingNode(true)
    try {
      const res = await fetch(`/api/upberth/applications/${app.id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          node_id: selectedNodeId === "none" ? null : selectedNodeId,
          force_override: nodeForceOverride,
          override_reason: nodeForceOverride
            ? nodeOverrideReason.trim()
            : undefined,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        const errPayload = data as PortConflictErrorPayload
        if (res.status === 409 && errPayload.conflicts?.length) {
          setNodeCheck({
            node_id: selectedNodeId,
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
          title: "Failed to update target node",
          description: errPayload.error,
        })
        return
      }
      onAppUpdated(data as ApplicationRecord)
      setNodeOverride(null)
      setNodeForceOverride(false)
      setNodeOverrideReason("")
      toast.add({
        type: "success",
        title: "Target node updated",
        description: "Redeploy to apply changes on the new node.",
      })
    } finally {
      setSavingNode(false)
    }
  }

  async function saveComposeOverrides() {
    setSavingPorts(true)
    try {
      const { ok, status, data } = await saveAppComposePorts(app.id, {
        overrides,
        force_override: portForceOverride,
        override_reason: portForceOverride
          ? portOverrideReason.trim()
          : undefined,
      })
      if (!ok) {
        const errPayload = data as PortConflictErrorPayload
        if (status === 409 && errPayload.conflicts?.length) {
          setComposeInfo((prev) =>
            prev
              ? {
                  ...prev,
                  conflicts: errPayload.conflicts ?? [],
                  can_override: Boolean(errPayload.can_override),
                  scan_warning: errPayload.scan_warning,
                }
              : prev
          )
        }
        toast.add({
          type: "error",
          title: "Failed to save port overrides",
          description: errPayload.error,
        })
        return
      }
      onAppUpdated(data as ApplicationRecord)
      setPortForceOverride(false)
      setPortOverrideReason("")
      toast.add({
        type: "success",
        title: "Port overrides saved",
        description: "Redeploy this Compose stack to apply the new host ports.",
      })
      await loadComposePorts(overrides)
    } finally {
      setSavingPorts(false)
    }
  }

  const nodeLabel =
    selectedNodeId === "none"
      ? "Unassigned"
      : (nodes.find((n) => n.node_id === selectedNodeId)?.node_name ??
        "Unknown")
  const nodeDirty = (selectedNodeId === "none" ? null : selectedNodeId) !== app.node_id

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2 text-base">
            <ServerIcon className="size-4 text-muted-foreground" />
            Target Node
          </CardTitle>
          <CardDescription>
            Move this application to another node. Published Compose ports are
            checked automatically on the destination node.
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          <div className="flex flex-wrap items-end gap-3">
            <Field className="min-w-56 flex-1">
              <FieldLabel>Node</FieldLabel>
              <Select
                value={selectedNodeId}
                disabled={!canManage || savingNode}
                onValueChange={(v) => {
                  setNodeOverride(v ?? "none")
                  setNodeForceOverride(false)
                  setNodeCheck(null)
                }}
              >
                <SelectTrigger className="w-full">
                  <SelectValue>{nodeLabel}</SelectValue>
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="none">Unassigned</SelectItem>
                  {nodes.map((n) => (
                    <SelectItem key={n.node_id} value={n.node_id}>
                      {n.node_name}
                      {n.status !== "online" ? ` (${n.status})` : ""}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </Field>
            <Button
              type="button"
              size="sm"
              disabled={!canManage || !nodeDirty || savingNode}
              onClick={() => void saveNodeAssignment()}
            >
              {savingNode ? (
                <Spinner data-icon="inline-start" />
              ) : (
                <SaveIcon data-icon="inline-start" />
              )}
              {savingNode ? "Saving…" : "Update Node"}
            </Button>
          </div>
          {visibleNodeCheck && (
            <PortConflictAlert
              conflicts={visibleNodeCheck.conflicts}
              scanWarning={visibleNodeCheck.scan_warning}
              canOverride={visibleNodeCheck.can_override}
              forceOverride={nodeForceOverride}
              overrideReason={nodeOverrideReason}
              onForceOverrideChange={setNodeForceOverride}
              onOverrideReasonChange={setNodeOverrideReason}
              title="Target node port conflict"
            />
          )}
        </CardContent>
      </Card>

      {isCompose && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">
              Published Host Ports (Compose Overrides)
            </CardTitle>
            <CardDescription>
              Override published host ports without modifying the original
              Compose file or Git repository. Domain routes connect over the
              internal Docker network and are unaffected.
            </CardDescription>
          </CardHeader>
          <CardContent className="flex flex-col gap-3">
            {loadingPorts && !composeInfo ? (
              <div className="flex items-center gap-2 text-xs text-muted-foreground">
                <Spinner className="size-3.5" />
                Inspecting Compose port bindings…
              </div>
            ) : composeInfo ? (
              <ComposePortOverridesEditor
                ports={composeInfo.ports}
                overrides={overrides}
                conflicts={composeInfo.conflicts}
                scanWarning={composeInfo.scan_warning}
                parseError={composeInfo.parse_error}
                canOverride={composeInfo.can_override}
                forceOverride={portForceOverride}
                overrideReason={portOverrideReason}
                onForceOverrideChange={setPortForceOverride}
                onOverrideReasonChange={setPortOverrideReason}
                onOverridesChange={(next) => {
                  setOverrides(next)
                  setPortForceOverride(false)
                  void loadComposePorts(next)
                }}
                disabled={!canManage || savingPorts}
              />
            ) : null}
          </CardContent>
          {composeInfo && composeInfo.ports.length > 0 && (
            <CardFooter className="justify-end">
              <Button
                type="button"
                size="sm"
                disabled={!canManage || savingPorts}
                onClick={() => void saveComposeOverrides()}
              >
                {savingPorts ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <SaveIcon data-icon="inline-start" />
                )}
                {savingPorts ? "Saving…" : "Save Port Overrides"}
              </Button>
            </CardFooter>
          )}
        </Card>
      )}
    </div>
  )
}
