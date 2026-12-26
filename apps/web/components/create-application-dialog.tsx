"use client"

import * as React from "react"
import Link from "next/link"
import { AppTemplatesDialog } from "@/components/app-templates-dialog"
import { PageHeader } from "@/components/layout/page-header"
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  CheckIcon,
  ChevronRightIcon,
  ContainerIcon,
  ExternalLinkIcon,
  GitBranchIcon,
  GlobeIcon,
  KeyRoundIcon,
  LayoutTemplateIcon,
  LinkIcon,
  LockIcon,
  RefreshCwIcon,
  SearchIcon,
  SparklesIcon,
} from "lucide-react"

import {
  RepoPickerSkeleton,
  SelectLoadingLabel,
} from "@/components/loading-states"
import { StatusIndicator } from "@/components/status-indicator"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Separator } from "@/components/ui/separator"
import { Spinner } from "@/components/ui/spinner"
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { toast } from "@/components/ui/toast"
import { cn } from "@/lib/utils"
import type {
  ApplicationRecord,
  BuildStrategy,
  DeploymentRecord,
  EnvironmentRecord,
  CreateGitHubManifestResponse,
  GitHubConnectionPublic,
  GitHubRepoInspectResponse,
  GitHubRepoSummary,
  ProjectRecord,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"

type SourceTab = "github" | "git_url" | "image"

const STRATEGY_LABELS: Record<BuildStrategy, string> = {
  dockerfile: "Dockerfile",
  compose: "Docker Compose",
  prebuilt_image: "Prebuilt Image",
  nixpacks: "Nixpacks (Zero-Config)",
  railpack: "Railpack (Zero-Config)",
}

function formatRelativeTime(iso: string | null): string {
  if (!iso) return ""
  const diffMs = Date.now() - new Date(iso).getTime()
  if (Number.isNaN(diffMs) || diffMs < 0) return ""
  const mins = Math.floor(diffMs / 60_000)
  if (mins < 60) return `${Math.max(1, mins)}m ago`
  const hours = Math.floor(mins / 60)
  if (hours < 24) return `${hours}h ago`
  const days = Math.floor(hours / 24)
  if (days < 30) return `${days}d ago`
  return new Date(iso).toLocaleDateString([], {
    month: "short",
    day: "numeric",
  })
}

export function CreateApplicationDialog({
  open,
  onOpenChange,
  projects,
  nodes,
  defaultProjectId,
  onCreated,
  page = false,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  projects: ProjectRecord[]
  nodes: NodeSnapshot[]
  defaultProjectId: string
  page?: boolean
  onCreated: (app: ApplicationRecord, deploymentId?: string) => void
}) {
  const [step, setStep] = React.useState(1)
  const [showTemplates, setShowTemplates] = React.useState(false)
  const [buildOptionsOpen, setBuildOptionsOpen] = React.useState(false)
  const [createdApp, setCreatedApp] = React.useState<ApplicationRecord | null>(
    null
  )
  const [environmentChoice, setEnvironmentChoice] = React.useState<{
    project: string
    id: string
  } | null>(null)
  const [environmentData, setEnvironmentData] = React.useState<{
    project: string
    items: EnvironmentRecord[]
  } | null>(null)
  const submittingRequest = React.useRef(false)
  const [sourceTab, setSourceTab] = React.useState<SourceTab>("github")

  // GitHub connections & repo picker state
  const [connections, setConnections] = React.useState<
    GitHubConnectionPublic[]
  >([])
  const [loadingConns, setLoadingConns] = React.useState(false)
  const [connsLoaded, setConnsLoaded] = React.useState(false)
  const [selectedConnId, setSelectedConnId] = React.useState<string>("")

  const [repos, setRepos] = React.useState<GitHubRepoSummary[]>([])
  const [loadingRepos, setLoadingRepos] = React.useState(false)
  const [loadedReposForConnId, setLoadedReposForConnId] = React.useState<
    string | null
  >(null)
  const [reposError, setReposError] = React.useState<string | null>(null)
  const [repoSearch, setRepoSearch] = React.useState("")
  const [selectedRepo, setSelectedRepo] =
    React.useState<GitHubRepoSummary | null>(null)

  // Repo inspection (branches & detected Dockerfile/Compose)
  const [branches, setBranches] = React.useState<string[]>([])
  const [inspectingRepo, setInspectingRepo] = React.useState(false)
  const [detectedHint, setDetectedHint] = React.useState<string | null>(null)

  // Quick inline GitHub connect state
  const [startingManifest, setStartingManifest] = React.useState(false)
  const [showInlinePat, setShowInlinePat] = React.useState(false)
  const [inlinePat, setInlinePat] = React.useState("")
  const [connectingPat, setConnectingPat] = React.useState(false)
  const [patError, setPatError] = React.useState<string | null>(null)

  // Shared application form fields
  const [projectIdOverride, setProjectIdOverride] = React.useState<
    string | null
  >(null)
  const [nodeIdOverride, setNodeIdOverride] = React.useState<string | null>(
    null
  )
  const [appName, setAppName] = React.useState("")
  const [strategy, setStrategy] = React.useState<BuildStrategy>("dockerfile")
  const [gitUrl, setGitUrl] = React.useState("")
  const [gitBranch, setGitBranch] = React.useState("main")
  const [dockerfilePath, setDockerfilePath] = React.useState("Dockerfile")
  const [composePath, setComposePath] = React.useState("docker-compose.yml")
  const [image, setImage] = React.useState("")
  const [containerPort, setContainerPort] = React.useState("3000")
  const [submitting, setSubmitting] = React.useState(false)
  const [submitError, setSubmitError] = React.useState<string | null>(null)

  const readyConnections = React.useMemo(
    () => connections.filter((c) => c.status === "ready"),
    [connections]
  )
  const pendingConnections = React.useMemo(
    () => connections.filter((c) => c.status !== "ready"),
    [connections]
  )

  const selectedConnection =
    readyConnections.find((c) => c.id === selectedConnId) ??
    readyConnections[0] ??
    null
  const isConnsLoading = loadingConns || !connsLoaded
  const isReposLoading =
    loadingRepos ||
    (Boolean(selectedConnection?.id) &&
      loadedReposForConnId !== selectedConnection?.id)

  const projectId =
    projectIdOverride && projects.some((p) => p.id === projectIdOverride)
      ? projectIdOverride
      : defaultProjectId || projects[0]?.id || ""
  const nodeId =
    nodeIdOverride !== null &&
    (nodeIdOverride === "none" ||
      nodes.some((n) => n.node_id === nodeIdOverride))
      ? nodeIdOverride
      : (nodes.find((n) => n.status === "online")?.node_id ?? "none")

  const selectedProject = projects.find((p) => p.id === projectId) ?? null
  const selectedNode =
    nodeId !== "none" ? (nodes.find((n) => n.node_id === nodeId) ?? null) : null

  const fetchConnectionsData = React.useCallback(async () => {
    const res = await fetch("/api/upberth/github/connections", {
      cache: "no-store",
    })
    if (!res.ok) return null
    return (await res.json()) as {
      connections: GitHubConnectionPublic[]
    }
  }, [])

  const refreshConnections = React.useCallback(async () => {
    setLoadingConns(true)
    try {
      const data = await fetchConnectionsData()
      if (data) {
        setConnections(data.connections)
        const firstReady = data.connections.find((c) => c.status === "ready")
        if (firstReady) {
          setSelectedConnId((prev) =>
            data.connections.some((c) => c.id === prev && c.status === "ready")
              ? prev
              : firstReady.id
          )
        }
      }
    } finally {
      setConnsLoaded(true)
      setLoadingConns(false)
    }
  }, [fetchConnectionsData])

  React.useEffect(() => {
    if (!open) return
    let active = true
    ;(async () => {
      try {
        const data = await fetchConnectionsData()
        if (!active || !data) return
        setConnections(data.connections)
        const firstReady = data.connections.find((c) => c.status === "ready")
        if (firstReady) {
          setSelectedConnId((prev) =>
            data.connections.some((c) => c.id === prev && c.status === "ready")
              ? prev
              : firstReady.id
          )
        }
      } finally {
        if (active) {
          setConnsLoaded(true)
          setLoadingConns(false)
        }
      }
    })()
    return () => {
      active = false
    }
  }, [open, fetchConnectionsData])

  const loadRepos = React.useCallback(async (connId: string) => {
    if (!connId) return
    setLoadingRepos(true)
    setReposError(null)
    try {
      const res = await fetch(
        `/api/upberth/github/connections/${connId}/repos`,
        {
          cache: "no-store",
        }
      )
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        setReposError(
          (data as { error?: string }).error ?? "Failed to load repositories"
        )
        setRepos([])
        return
      }
      setRepos((data as { repositories: GitHubRepoSummary[] }).repositories)
    } finally {
      setLoadedReposForConnId(connId)
      setLoadingRepos(false)
    }
  }, [])

  React.useEffect(() => {
    const connId = selectedConnection?.id
    if (!open || sourceTab !== "github" || !connId) return
    if (loadedReposForConnId === connId) return
    let active = true
    ;(async () => {
      try {
        const res = await fetch(
          `/api/upberth/github/connections/${connId}/repos`,
          { cache: "no-store" }
        )
        const data = await res.json().catch(() => ({}))
        if (!active) return
        if (!res.ok) {
          setReposError(
            (data as { error?: string }).error ?? "Failed to load repositories"
          )
          setRepos([])
        } else {
          setReposError(null)
          setRepos((data as { repositories: GitHubRepoSummary[] }).repositories)
        }
      } catch {
        if (!active) return
        setReposError("Failed to load repositories")
        setRepos([])
      } finally {
        if (active) {
          setLoadedReposForConnId(connId)
          setLoadingRepos(false)
        }
      }
    })()
    return () => {
      active = false
    }
  }, [open, sourceTab, selectedConnection?.id, loadedReposForConnId])

  const filteredRepos = React.useMemo(() => {
    const q = repoSearch.trim().toLowerCase()
    if (!q) return repos
    return repos.filter(
      (r) =>
        r.full_name.toLowerCase().includes(q) ||
        (r.description?.toLowerCase().includes(q) ?? false) ||
        (r.language?.toLowerCase().includes(q) ?? false)
    )
  }, [repos, repoSearch])

  async function handleSelectRepo(repo: GitHubRepoSummary) {
    setSelectedRepo(repo)
    setAppName(repo.name)
    setGitUrl(repo.clone_url)
    setGitBranch(repo.default_branch || "main")
    setBranches([repo.default_branch || "main"])
    setDetectedHint(null)
    setSubmitError(null)

    if (!selectedConnection) return
    setInspectingRepo(true)
    try {
      const url = `/api/upberth/github/connections/${selectedConnection.id}/repos/${encodeURIComponent(repo.owner)}/${encodeURIComponent(repo.name)}/inspect?ref=${encodeURIComponent(repo.default_branch || "main")}`
      const res = await fetch(url, { cache: "no-store" })
      if (res.ok) {
        const info = (await res.json()) as GitHubRepoInspectResponse
        if (info.branches.length > 0) {
          setBranches(info.branches)
          if (!info.branches.includes(repo.default_branch)) {
            setGitBranch(info.branches[0]!)
          }
        }
        if (info.detected_strategy === "dockerfile" && info.dockerfile_path) {
          setStrategy("dockerfile")
          setDockerfilePath(info.dockerfile_path)
          setDetectedHint(`Detected ${info.dockerfile_path}`)
        } else if (info.detected_strategy === "compose" && info.compose_path) {
          setStrategy("compose")
          setComposePath(info.compose_path)
          setDetectedHint(`Detected ${info.compose_path}`)
        }
      }
    } finally {
      setInspectingRepo(false)
    }
  }

  async function handleQuickGitHubApp() {
    setStartingManifest(true)
    try {
      const res = await fetch("/api/upberth/github/app/manifest", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          frontend_origin: window.location.origin,
        }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        toast.add({
          type: "error",
          title: "Could not start GitHub App setup",
          description: (data as { error?: string }).error,
        })
        return
      }
      const payload = data as CreateGitHubManifestResponse
      window.sessionStorage.setItem("upberth_github_return", "create_app")
      const form = document.createElement("form")
      form.method = "POST"
      form.action = payload.action_url
      const input = document.createElement("input")
      input.type = "hidden"
      input.name = "manifest"
      input.value = JSON.stringify(payload.manifest)
      form.appendChild(input)
      document.body.appendChild(form)
      form.submit()
    } finally {
      setStartingManifest(false)
    }
  }

  async function handleQuickPatConnect(e: React.FormEvent) {
    e.preventDefault()
    setConnectingPat(true)
    setPatError(null)
    try {
      const res = await fetch("/api/upberth/github/connections/pat", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ token: inlinePat.trim() }),
      })
      const data = await res.json().catch(() => ({}))
      if (!res.ok) {
        setPatError(
          (data as { error?: string }).error ?? "Invalid GitHub token"
        )
        return
      }
      const created = data as GitHubConnectionPublic
      setInlinePat("")
      setShowInlinePat(false)
      toast.add({
        type: "success",
        title: "GitHub connected",
        description: `Connected as @${created.account_login}`,
      })
      await refreshConnections()
      setSelectedConnId(created.id)
    } finally {
      setConnectingPat(false)
    }
  }

  async function handleSyncPending(connId: string) {
    const res = await fetch(`/api/upberth/github/connections/${connId}/sync`, {
      method: "POST",
    })
    if (res.ok) {
      toast.add({ type: "success", title: "GitHub App synced" })
      await refreshConnections()
    } else {
      const err = (await res.json().catch(() => ({}))) as { error?: string }
      toast.add({
        type: "error",
        title: "Sync failed",
        description: err.error,
      })
    }
  }

  const environments =
    environmentData?.project === projectId ? environmentData.items : []
  const chosenProject = projects.find((project) => project.id === projectId)
  const environmentId =
    environmentChoice?.project === projectId &&
    environments.some((item) => item.id === environmentChoice.id)
      ? environmentChoice.id
      : chosenProject?.default_environment_id

  React.useEffect(() => {
    if (!open || !page || !projectId) return
    const controller = new AbortController()
    fetch(`/api/upberth/projects/${projectId}/environments`, {
      signal: controller.signal,
    })
      .then(async (response) => {
        if (!response.ok) return
        const data = (await response.json()) as {
          environments: EnvironmentRecord[]
        }
        if (!controller.signal.aborted)
          setEnvironmentData({ project: projectId, items: data.environments })
      })
      .catch(() => {})
    return () => controller.abort()
  }, [open, page, projectId])

  function handleSubmit(event: React.FormEvent) {
    event.preventDefault()
    if (!page) {
      void submitApplication(false)
      return
    }
    if (
      !projectId ||
      !appName.trim() ||
      (sourceTab === "image"
        ? !image.trim()
        : sourceTab === "git_url"
          ? !gitUrl.trim()
          : !selectedRepo)
    ) {
      setSubmitError("Complete the required configuration before continuing.")
      return
    }
    setSubmitError(null)
    setStep(3)
  }

  async function submitApplication(deploy: boolean) {
    if (submittingRequest.current || createdApp) return
    setSubmitError(null)

    const effectiveStrategy: BuildStrategy =
      sourceTab === "image"
        ? "prebuilt_image"
        : strategy === "prebuilt_image"
          ? "dockerfile"
          : strategy

    if (!projectId) {
      setSubmitError("Please select a project.")
      return
    }

    submittingRequest.current = true
    setSubmitting(true)
    try {
      const res = await fetch("/api/upberth/applications", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          project_id: projectId,
          environment_id: page ? environmentId : undefined,
          node_id: nodeId === "none" ? null : nodeId,
          name: appName.trim(),
          build_strategy: effectiveStrategy,
          git_repository:
            effectiveStrategy === "prebuilt_image"
              ? null
              : sourceTab === "github" && selectedRepo
                ? selectedRepo.clone_url
                : gitUrl.trim(),
          git_branch:
            effectiveStrategy === "prebuilt_image"
              ? null
              : gitBranch.trim() || "main",
          github_connection_id:
            sourceTab === "github" && selectedRepo && selectedConnection
              ? selectedConnection.id
              : null,
          github_repo_full_name:
            sourceTab === "github" && selectedRepo
              ? selectedRepo.full_name
              : null,
          image: effectiveStrategy === "prebuilt_image" ? image.trim() : null,
          dockerfile_path:
            effectiveStrategy === "dockerfile"
              ? dockerfilePath.trim() || "Dockerfile"
              : null,
          compose_path:
            effectiveStrategy === "compose"
              ? composePath.trim() || "docker-compose.yml"
              : null,
          container_port: Number(containerPort) || 3000,
        }),
      })
      if (!res.ok) {
        const err = (await res.json().catch(() => ({}))) as { error?: string }
        setSubmitError(err.error ?? "Failed to create application")
        return
      }
      const created = (await res.json()) as ApplicationRecord
      let deploymentId: string | undefined
      if (deploy) {
        setCreatedApp(created)
        try {
          const response = await fetch(
            `/api/upberth/applications/${created.id}/deploy`,
            {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: "{}",
            }
          )
          if (!response.ok) {
            const data = await response.json().catch(() => ({}))
            setSubmitError(data.error ?? "The deployment could not be queued.")
            return
          }
          deploymentId = ((await response.json()) as DeploymentRecord).id
        } catch {
          setSubmitError(
            "The deploy result is unknown. Check the application's deployments before retrying."
          )
          return
        }
      }
      setAppName("")
      setGitUrl("")
      setImage("")
      setSelectedRepo(null)
      setRepoSearch("")
      onOpenChange(false)
      onCreated(created, deploymentId)
      toast.add({
        type: "success",
        title: deploymentId
          ? "Application created and deployment queued"
          : "Application created",
        description: created.name,
      })
    } catch {
      setSubmitError(
        "The application request did not complete. Check the project before trying again."
      )
    } finally {
      submittingRequest.current = false
      setSubmitting(false)
    }
  }

  const placementSection = (
    <div className="flex flex-col gap-3">
      <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
        Placement
      </h3>
      <div
        className={cn(
          "grid grid-cols-1 gap-3",
          page && environments.length > 0 ? "sm:grid-cols-3" : "sm:grid-cols-2"
        )}
      >
        <Field>
          <FieldLabel>Project</FieldLabel>
          <Select
            value={projectId}
            onValueChange={(v) => setProjectIdOverride(v ?? "")}
          >
            <SelectTrigger className="w-full">
              <SelectValue>
                {selectedProject?.name ?? "Select project"}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                {projects.map((p) => (
                  <SelectItem key={p.id} value={p.id}>
                    {p.name}
                  </SelectItem>
                ))}
              </SelectGroup>
            </SelectContent>
          </Select>
        </Field>

        {page && environments.length > 0 && (
          <Field>
            <FieldLabel>Environment</FieldLabel>
            <Select
              value={environmentId ?? null}
              onValueChange={(id) => {
                if (id) setEnvironmentChoice({ project: projectId, id })
              }}
            >
              <SelectTrigger aria-label="Environment" className="w-full">
                <SelectValue>
                  {environments.find((env) => env.id === environmentId)?.name}
                </SelectValue>
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  {environments.map((env) => (
                    <SelectItem value={env.id} key={env.id}>
                      {env.name}
                    </SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
          </Field>
        )}

        <Field>
          <FieldLabel>Target Node</FieldLabel>
          <Select
            value={nodeId}
            onValueChange={(v) => setNodeIdOverride(v ?? "none")}
          >
            <SelectTrigger className="w-full">
              <SelectValue>
                {selectedNode ? (
                  <span className="inline-flex min-w-0 items-center gap-2">
                    <span
                      aria-hidden="true"
                      className={cn(
                        "size-1.5 shrink-0 rounded-full",
                        selectedNode.status === "online"
                          ? "bg-status-success"
                          : "bg-muted-foreground/60"
                      )}
                    />
                    <span className="truncate">{selectedNode.node_name}</span>
                  </span>
                ) : (
                  "Unassigned"
                )}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                <SelectItem value="none">Unassigned</SelectItem>
                {nodes.map((n) => (
                  <SelectItem key={n.node_id} value={n.node_id}>
                    <span className="inline-flex items-center gap-2">
                      <span
                        aria-hidden="true"
                        className={cn(
                          "size-1.5 shrink-0 rounded-full",
                          n.status === "online"
                            ? "bg-status-success"
                            : "bg-muted-foreground/60"
                        )}
                      />
                      <span>{n.node_name}</span>
                      {n.status !== "online" && (
                        <span className="text-xs text-muted-foreground">
                          offline
                        </span>
                      )}
                    </span>
                  </SelectItem>
                ))}
              </SelectGroup>
            </SelectContent>
          </Select>
        </Field>
      </div>
    </div>
  )

  const renderFormFooter = () =>
    page ? (
      <div className="flex flex-wrap items-center justify-between gap-2 border-t pt-4">
        <Button
          type="button"
          variant="outline"
          onClick={() => {
            setStep(1)
            setSubmitError(null)
          }}
        >
          <ArrowLeftIcon data-icon="inline-start" />
          Back to source
        </Button>
        <Button type="submit" disabled={submitting}>
          {submitting && <Spinner data-icon="inline-start" />}
          Review application
          <ArrowRightIcon data-icon="inline-end" />
        </Button>
      </div>
    ) : (
      <DialogFooter>
        {sourceTab === "github" && selectedRepo && (
          <Button
            type="button"
            variant="outline"
            onClick={() => setSelectedRepo(null)}
          >
            Back
          </Button>
        )}
        <Button type="submit" disabled={submitting}>
          {submitting && <Spinner data-icon="inline-start" />}
          {submitting ? "Creating" : "Create Application"}
        </Button>
      </DialogFooter>
    )

  const fields = (
    <Tabs
      value={sourceTab}
      onValueChange={(v) => {
        const next = (v as SourceTab) ?? "github"
        setSourceTab(next)
        setSubmitError(null)
      }}
      className="gap-4"
    >
      {!page && (
        <TabsList
          variant="line"
          className="h-auto w-full flex-wrap justify-start border-b"
        >
          <TabsTrigger value="github">
            <GitBranchIcon data-icon="inline-start" />
            GitHub
          </TabsTrigger>
          <TabsTrigger value="git_url">
            <LinkIcon data-icon="inline-start" />
            Git URL
          </TabsTrigger>
          <TabsTrigger value="image">
            <ContainerIcon data-icon="inline-start" />
            Docker Image
          </TabsTrigger>
        </TabsList>
      )}
      {page && step === 1 && (
        <TabsList className="grid h-auto w-full grid-cols-1 gap-3 bg-transparent p-0 group-data-horizontal/tabs:h-auto sm:grid-cols-2">
          <TabsTrigger
            value="github"
            className="h-full min-h-24 flex-col items-start justify-start gap-1.5 rounded-xl border border-border bg-card p-4 text-left whitespace-normal shadow-none transition-colors hover:border-foreground/30 hover:bg-muted/40 data-active:border-foreground/50 data-active:bg-muted/40 data-active:text-foreground dark:data-active:border-foreground/50 dark:data-active:bg-muted/40"
          >
            <div className="flex min-h-5 w-full items-center justify-between gap-2">
              <span className="inline-flex items-center gap-2 text-sm font-medium text-foreground">
                <GitBranchIcon className="size-4 text-muted-foreground" />
                GitHub
              </span>
              {sourceTab === "github" && (
                <Badge variant="secondary" className="font-normal">
                  Selected
                </Badge>
              )}
            </div>
            <span className="text-xs font-normal text-muted-foreground">
              Import a repository from a connected GitHub App or PAT.
            </span>
          </TabsTrigger>

          <TabsTrigger
            value="git_url"
            className="h-full min-h-24 flex-col items-start justify-start gap-1.5 rounded-xl border border-border bg-card p-4 text-left whitespace-normal shadow-none transition-colors hover:border-foreground/30 hover:bg-muted/40 data-active:border-foreground/50 data-active:bg-muted/40 data-active:text-foreground dark:data-active:border-foreground/50 dark:data-active:bg-muted/40"
          >
            <div className="flex min-h-5 w-full items-center justify-between gap-2">
              <span className="inline-flex items-center gap-2 text-sm font-medium text-foreground">
                <LinkIcon className="size-4 text-muted-foreground" />
                Git URL
              </span>
              {sourceTab === "git_url" && (
                <Badge variant="secondary" className="font-normal">
                  Selected
                </Badge>
              )}
            </div>
            <span className="text-xs font-normal text-muted-foreground">
              Clone any public or private Git repository by URL.
            </span>
          </TabsTrigger>

          <TabsTrigger
            value="image"
            className="h-full min-h-24 flex-col items-start justify-start gap-1.5 rounded-xl border border-border bg-card p-4 text-left whitespace-normal shadow-none transition-colors hover:border-foreground/30 hover:bg-muted/40 data-active:border-foreground/50 data-active:bg-muted/40 data-active:text-foreground dark:data-active:border-foreground/50 dark:data-active:bg-muted/40"
          >
            <div className="flex min-h-5 w-full items-center justify-between gap-2">
              <span className="inline-flex items-center gap-2 text-sm font-medium text-foreground">
                <ContainerIcon className="size-4 text-muted-foreground" />
                Docker Image
              </span>
              {sourceTab === "image" && (
                <Badge variant="secondary" className="font-normal">
                  Selected
                </Badge>
              )}
            </div>
            <span className="text-xs font-normal text-muted-foreground">
              Deploy a prebuilt container image from any registry.
            </span>
          </TabsTrigger>

          <button
            type="button"
            onClick={() => setShowTemplates(true)}
            className="flex h-full min-h-24 cursor-pointer flex-col items-start justify-start gap-1.5 rounded-xl border border-dashed bg-card p-4 text-left transition-colors outline-none hover:border-foreground/30 hover:bg-muted/40 focus-visible:ring-2 focus-visible:ring-ring"
          >
            <span className="inline-flex min-h-5 items-center gap-2 text-sm font-medium text-foreground">
              <LayoutTemplateIcon className="size-4 text-muted-foreground" />
              Template
            </span>
            <span className="text-xs font-normal text-muted-foreground">
              Start quickly from a ready-made application blueprint.
            </span>
          </button>
        </TabsList>
      )}
      {(!page || step === 2) && (
        <>
          {/* GITHUB IMPORT TAB */}
          <TabsContent value="github" className="pt-4">
            {isConnsLoading ? (
              <RepoPickerSkeleton
                rows={4}
                showSearch
                label="Loading GitHub connections…"
              />
            ) : readyConnections.length === 0 ? (
              <div className="flex flex-col gap-4 border bg-muted/20 p-4">
                {pendingConnections.length > 0 ? (
                  <div className="flex flex-col gap-3">
                    <div className="flex flex-col gap-1">
                      <span className="text-sm font-medium">
                        Finish installing {pendingConnections[0]!.name}
                      </span>
                      <p className="text-xs text-muted-foreground">
                        Your GitHub App is registered. Install it on your
                        account or organization to select repositories.
                      </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                      {pendingConnections[0]!.install_url && (
                        <Button
                          size="sm"
                          render={
                            <a
                              href={pendingConnections[0]!.install_url}
                              target="_self"
                              rel="noreferrer"
                            />
                          }
                        >
                          Install on GitHub
                          <ExternalLinkIcon data-icon="inline-end" />
                        </Button>
                      )}
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() =>
                          void handleSyncPending(pendingConnections[0]!.id)
                        }
                      >
                        <RefreshCwIcon data-icon="inline-start" />
                        Sync Installation
                      </Button>
                    </div>
                  </div>
                ) : (
                  <>
                    <div className="flex flex-col gap-1">
                      <span className="text-sm font-medium">
                        Import Git Repository
                      </span>
                      <p className="text-xs text-muted-foreground">
                        Connect GitHub to search your public &amp; private
                        repositories, pick branches, and auto-detect
                        Dockerfiles.
                      </p>
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                      <Button
                        size="sm"
                        disabled={startingManifest}
                        onClick={() => void handleQuickGitHubApp()}
                      >
                        {startingManifest ? (
                          <Spinner data-icon="inline-start" />
                        ) : (
                          <GitBranchIcon data-icon="inline-start" />
                        )}
                        {startingManifest
                          ? "Redirecting…"
                          : "Connect GitHub App"}
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => setShowInlinePat((v) => !v)}
                      >
                        <KeyRoundIcon data-icon="inline-start" />
                        Use Personal Access Token
                      </Button>
                    </div>

                    {showInlinePat && (
                      <form
                        onSubmit={handleQuickPatConnect}
                        className="flex flex-col gap-3 border-t pt-3"
                      >
                        {patError && (
                          <Alert variant="destructive">
                            <AlertTitle>Invalid token</AlertTitle>
                            <AlertDescription>{patError}</AlertDescription>
                          </Alert>
                        )}
                        <Field>
                          <FieldLabel htmlFor="quick-pat">
                            GitHub Token (PAT)
                          </FieldLabel>
                          <div className="flex items-center gap-2">
                            <Input
                              id="quick-pat"
                              type="password"
                              required
                              placeholder="ghp_... or github_pat_..."
                              className="font-mono"
                              value={inlinePat}
                              onChange={(e) => setInlinePat(e.target.value)}
                            />
                            <Button
                              type="submit"
                              size="sm"
                              disabled={connectingPat}
                            >
                              {connectingPat && (
                                <Spinner data-icon="inline-start" />
                              )}
                              {connectingPat ? "Verifying…" : "Connect"}
                            </Button>
                          </div>
                          <FieldDescription>
                            <a
                              href="https://github.com/settings/tokens/new?scopes=repo&description=Upberth"
                              target="_blank"
                              rel="noreferrer"
                              className="underline underline-offset-2 hover:text-foreground"
                            >
                              Generate a token on GitHub
                            </a>{" "}
                            with <code className="font-mono">repo</code> scope.
                          </FieldDescription>
                        </Field>
                      </form>
                    )}
                  </>
                )}
              </div>
            ) : !selectedRepo ? (
              /* STEP 1: SEARCH & PICK REPOSITORY */
              <div className="flex flex-col gap-3">
                <div className="flex flex-wrap items-center gap-2">
                  {readyConnections.length > 1 && (
                    <Select
                      value={selectedConnection?.id ?? ""}
                      onValueChange={(v) => {
                        if (v) setSelectedConnId(v)
                      }}
                    >
                      <SelectTrigger className="w-44">
                        <SelectValue>
                          {selectedConnection
                            ? `@${selectedConnection.account_login}`
                            : "Select account"}
                        </SelectValue>
                      </SelectTrigger>
                      <SelectContent>
                        <SelectGroup>
                          {readyConnections.map((c) => (
                            <SelectItem key={c.id} value={c.id}>
                              @{c.account_login}
                            </SelectItem>
                          ))}
                        </SelectGroup>
                      </SelectContent>
                    </Select>
                  )}

                  <div className="relative flex-1">
                    <SearchIcon className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <Input
                      placeholder="Search repositories…"
                      className="pl-8"
                      value={repoSearch}
                      onChange={(e) => setRepoSearch(e.target.value)}
                    />
                  </div>

                  <Button
                    type="button"
                    size="icon-sm"
                    variant="outline"
                    title="Refresh repositories"
                    disabled={isReposLoading}
                    onClick={() => {
                      if (selectedConnection) {
                        void loadRepos(selectedConnection.id)
                      }
                    }}
                  >
                    {isReposLoading ? (
                      <Spinner aria-hidden="true" />
                    ) : (
                      <RefreshCwIcon aria-hidden="true" />
                    )}
                    <span className="sr-only">Refresh</span>
                  </Button>
                </div>

                {reposError && !isReposLoading && (
                  <Alert variant="destructive">
                    <AlertTitle>Could not load repositories</AlertTitle>
                    <AlertDescription>{reposError}</AlertDescription>
                  </Alert>
                )}

                <ScrollArea className="h-64 overflow-hidden rounded-lg border bg-card">
                  {isReposLoading ? (
                    <RepoPickerSkeleton rows={4} showSearch={false} />
                  ) : filteredRepos.length === 0 ? (
                    <div className="flex h-60 flex-col items-center justify-center gap-2 p-6 text-center text-xs text-muted-foreground">
                      <span>No matching repositories found.</span>
                      {selectedConnection?.install_url && (
                        <Button
                          size="sm"
                          variant="outline"
                          render={
                            <a
                              href={selectedConnection.install_url}
                              target="_self"
                              rel="noreferrer"
                            />
                          }
                        >
                          Adjust GitHub App repository access
                          <ExternalLinkIcon data-icon="inline-end" />
                        </Button>
                      )}
                    </div>
                  ) : (
                    <div className="divide-y">
                      {filteredRepos.map((repo) => (
                        <div
                          key={repo.id}
                          className="flex items-center justify-between gap-3 px-3 py-2.5 transition-colors hover:bg-muted/40"
                        >
                          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                            <div className="flex items-center gap-1.5">
                              {repo.private ? (
                                <LockIcon className="size-3.5 shrink-0 text-muted-foreground" />
                              ) : (
                                <GlobeIcon className="size-3.5 shrink-0 text-muted-foreground" />
                              )}
                              <span className="truncate font-mono text-xs font-medium">
                                {repo.full_name}
                              </span>
                            </div>
                            <div className="flex items-center gap-2 text-xs text-muted-foreground">
                              <span className="font-mono">
                                {repo.default_branch}
                              </span>
                              {repo.updated_at && (
                                <span>
                                  {formatRelativeTime(repo.updated_at)}
                                </span>
                              )}
                            </div>
                          </div>
                          <Button
                            type="button"
                            size="sm"
                            onClick={() => void handleSelectRepo(repo)}
                          >
                            Import
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                </ScrollArea>

                <div className="flex items-center justify-between text-xs text-muted-foreground">
                  <span>
                    Connected as{" "}
                    <span className="font-mono text-foreground">
                      @{selectedConnection?.account_login}
                    </span>
                  </span>
                  <Link
                    href="/settings/git"
                    onClick={() => onOpenChange(false)}
                    className="underline underline-offset-2 hover:text-foreground"
                  >
                    Manage Git Sources
                  </Link>
                </div>
              </div>
            ) : (
              /* STEP 2: CONFIGURE IMPORTED REPO */
              <form onSubmit={handleSubmit} className="flex flex-col gap-4">
                <div className="flex items-center justify-between gap-2 rounded-lg border bg-muted/40 px-3 py-2">
                  <div className="flex min-w-0 flex-col">
                    <div className="flex items-center gap-1.5">
                      {selectedRepo.private ? (
                        <LockIcon className="size-3.5 shrink-0 text-muted-foreground" />
                      ) : (
                        <GlobeIcon className="size-3.5 shrink-0 text-muted-foreground" />
                      )}
                      <span className="truncate font-mono text-xs font-medium">
                        {selectedRepo.full_name}
                      </span>
                    </div>
                    {detectedHint && (
                      <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
                        <SparklesIcon className="size-3.5" />
                        {detectedHint}
                      </span>
                    )}
                  </div>
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    onClick={() => setSelectedRepo(null)}
                  >
                    Change
                  </Button>
                </div>

                {!page && submitError && (
                  <Alert variant="destructive">
                    <AlertTitle>Error</AlertTitle>
                    <AlertDescription>{submitError}</AlertDescription>
                  </Alert>
                )}

                <FieldGroup className="gap-5">
                  <div className="flex flex-col gap-3">
                    <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                      Application
                    </h3>
                    <Field>
                      <FieldLabel htmlFor="gh-app-name-input">Name</FieldLabel>
                      <Input
                        id="gh-app-name-input"
                        required
                        placeholder="my-app"
                        value={appName}
                        onChange={(e) => setAppName(e.target.value)}
                      />
                    </Field>
                  </div>

                  <Separator />

                  {placementSection}

                  <Separator />

                  <div className="flex flex-col gap-3">
                    <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                      Build &amp; Port
                    </h3>
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="gh-app-port">
                          Container Port
                        </FieldLabel>
                        <Input
                          id="gh-app-port"
                          type="number"
                          min={1}
                          max={65535}
                          className="font-mono tabular-nums"
                          value={containerPort}
                          onChange={(e) => setContainerPort(e.target.value)}
                        />
                      </Field>
                      <Field>
                        <FieldLabel>Build Strategy</FieldLabel>
                        <Select
                          value={
                            strategy === "prebuilt_image"
                              ? "dockerfile"
                              : strategy
                          }
                          onValueChange={(v) =>
                            setStrategy((v as BuildStrategy) ?? "dockerfile")
                          }
                        >
                          <SelectTrigger className="w-full">
                            <SelectValue>
                              {
                                STRATEGY_LABELS[
                                  strategy === "prebuilt_image"
                                    ? "dockerfile"
                                    : strategy
                                ]
                              }
                            </SelectValue>
                          </SelectTrigger>
                          <SelectContent>
                            <SelectGroup>
                              <SelectItem value="dockerfile">
                                Dockerfile
                              </SelectItem>
                              <SelectItem value="compose">
                                Docker Compose
                              </SelectItem>
                              <SelectItem value="nixpacks">
                                Nixpacks (Zero-Config)
                              </SelectItem>
                              <SelectItem value="railpack">
                                Railpack (Zero-Config)
                              </SelectItem>
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                      </Field>
                    </div>

                    <Collapsible
                      open={buildOptionsOpen}
                      onOpenChange={setBuildOptionsOpen}
                      className="flex flex-col gap-3"
                    >
                      <CollapsibleTrigger className="flex w-fit items-center gap-2 rounded-sm text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">
                        <ChevronRightIcon
                          aria-hidden="true"
                          className={cn(
                            "size-4 shrink-0 text-muted-foreground transition-transform",
                            buildOptionsOpen && "rotate-90"
                          )}
                        />
                        <span>Build options</span>
                        <span className="font-mono text-xs font-normal text-muted-foreground">
                          {gitBranch || "main"} ·{" "}
                          {strategy === "compose"
                            ? composePath
                            : dockerfilePath}
                        </span>
                      </CollapsibleTrigger>
                      <CollapsibleContent className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                        <Field>
                          <FieldLabel>Branch</FieldLabel>
                          <Select
                            value={gitBranch}
                            onValueChange={(v) => setGitBranch(v ?? "main")}
                            disabled={inspectingRepo}
                          >
                            <SelectTrigger className="w-full font-mono">
                              <SelectValue>
                                {inspectingRepo ? (
                                  <SelectLoadingLabel />
                                ) : (
                                  gitBranch
                                )}
                              </SelectValue>
                            </SelectTrigger>
                            <SelectContent>
                              <SelectGroup>
                                {(branches.length > 0
                                  ? branches
                                  : [gitBranch || "main"]
                                ).map((b) => (
                                  <SelectItem
                                    key={b}
                                    value={b}
                                    className="font-mono"
                                  >
                                    {b}
                                  </SelectItem>
                                ))}
                              </SelectGroup>
                            </SelectContent>
                          </Select>
                        </Field>
                        <Field>
                          <FieldLabel htmlFor="gh-build-path">
                            {strategy === "compose"
                              ? "Compose File"
                              : "Dockerfile Path"}
                          </FieldLabel>
                          <Input
                            id="gh-build-path"
                            className="font-mono"
                            value={
                              strategy === "compose"
                                ? composePath
                                : dockerfilePath
                            }
                            onChange={(e) =>
                              strategy === "compose"
                                ? setComposePath(e.target.value)
                                : setDockerfilePath(e.target.value)
                            }
                          />
                        </Field>
                      </CollapsibleContent>
                    </Collapsible>
                  </div>
                </FieldGroup>

                {renderFormFooter()}
              </form>
            )}
          </TabsContent>

          {/* MANUAL GIT URL TAB */}
          <TabsContent value="git_url" className="pt-1">
            <form onSubmit={handleSubmit} className="flex flex-col gap-5">
              {!page && submitError && (
                <Alert variant="destructive">
                  <AlertTitle>Error</AlertTitle>
                  <AlertDescription>{submitError}</AlertDescription>
                </Alert>
              )}
              <FieldGroup className="gap-5">
                <div className="flex flex-col gap-3">
                  <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    Source details
                  </h3>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="url-app-name">Name</FieldLabel>
                      <Input
                        id="url-app-name"
                        required
                        placeholder="api-server"
                        value={appName}
                        onChange={(e) => setAppName(e.target.value)}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="url-git-repo">
                        Git Repository URL
                      </FieldLabel>
                      <Input
                        id="url-git-repo"
                        required
                        placeholder="https://github.com/org/repo.git"
                        className="font-mono"
                        value={gitUrl}
                        onChange={(e) => setGitUrl(e.target.value)}
                      />
                    </Field>
                  </div>
                </div>

                <Separator />

                {placementSection}

                <Separator />

                <div className="flex flex-col gap-3">
                  <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    Build &amp; Port
                  </h3>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="url-app-port">
                        Container Port
                      </FieldLabel>
                      <Input
                        id="url-app-port"
                        type="number"
                        min={1}
                        max={65535}
                        className="font-mono tabular-nums"
                        value={containerPort}
                        onChange={(e) => setContainerPort(e.target.value)}
                      />
                    </Field>
                    <Field>
                      <FieldLabel>Build Strategy</FieldLabel>
                      <Select
                        value={
                          strategy === "prebuilt_image"
                            ? "dockerfile"
                            : strategy
                        }
                        onValueChange={(v) =>
                          setStrategy((v as BuildStrategy) ?? "dockerfile")
                        }
                      >
                        <SelectTrigger className="w-full">
                          <SelectValue>
                            {
                              STRATEGY_LABELS[
                                strategy === "prebuilt_image"
                                  ? "dockerfile"
                                  : strategy
                              ]
                            }
                          </SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                          <SelectGroup>
                            <SelectItem value="dockerfile">
                              Dockerfile
                            </SelectItem>
                            <SelectItem value="compose">
                              Docker Compose
                            </SelectItem>
                            <SelectItem value="nixpacks">
                              Nixpacks (Zero-Config)
                            </SelectItem>
                            <SelectItem value="railpack">
                              Railpack (Zero-Config)
                            </SelectItem>
                          </SelectGroup>
                        </SelectContent>
                      </Select>
                    </Field>
                  </div>

                  <Collapsible
                    open={buildOptionsOpen}
                    onOpenChange={setBuildOptionsOpen}
                    className="flex flex-col gap-3"
                  >
                    <CollapsibleTrigger className="flex w-fit items-center gap-2 rounded-sm text-sm font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">
                      <ChevronRightIcon
                        aria-hidden="true"
                        className={cn(
                          "size-4 shrink-0 text-muted-foreground transition-transform",
                          buildOptionsOpen && "rotate-90"
                        )}
                      />
                      <span>Build options</span>
                      <span className="font-mono text-xs font-normal text-muted-foreground">
                        {gitBranch || "main"}
                      </span>
                    </CollapsibleTrigger>
                    <CollapsibleContent>
                      <Field className="sm:max-w-xs">
                        <FieldLabel htmlFor="url-git-branch">Branch</FieldLabel>
                        <Input
                          id="url-git-branch"
                          placeholder="main"
                          className="font-mono"
                          value={gitBranch}
                          onChange={(e) => setGitBranch(e.target.value)}
                        />
                      </Field>
                    </CollapsibleContent>
                  </Collapsible>
                </div>
              </FieldGroup>

              {renderFormFooter()}
            </form>
          </TabsContent>

          {/* PREBUILT DOCKER IMAGE TAB */}
          <TabsContent value="image" className="pt-1">
            <form onSubmit={handleSubmit} className="flex flex-col gap-5">
              {!page && submitError && (
                <Alert variant="destructive">
                  <AlertTitle>Error</AlertTitle>
                  <AlertDescription>{submitError}</AlertDescription>
                </Alert>
              )}
              <FieldGroup className="gap-5">
                <div className="flex flex-col gap-3">
                  <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    Source details
                  </h3>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="img-app-name">Name</FieldLabel>
                      <Input
                        id="img-app-name"
                        required
                        placeholder="nginx-edge"
                        value={appName}
                        onChange={(e) => setAppName(e.target.value)}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="img-ref">Docker Image</FieldLabel>
                      <Input
                        id="img-ref"
                        required
                        placeholder="nginx:alpine"
                        className="font-mono"
                        value={image}
                        onChange={(e) => setImage(e.target.value)}
                      />
                    </Field>
                  </div>
                </div>

                <Separator />

                {placementSection}

                <Separator />

                <div className="flex flex-col gap-3">
                  <h3 className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
                    Port
                  </h3>
                  <Field className="sm:max-w-xs">
                    <FieldLabel htmlFor="img-app-port">
                      Container Port
                    </FieldLabel>
                    <Input
                      id="img-app-port"
                      type="number"
                      min={1}
                      max={65535}
                      className="font-mono tabular-nums"
                      value={containerPort}
                      onChange={(e) => setContainerPort(e.target.value)}
                    />
                  </Field>
                </div>
              </FieldGroup>

              {renderFormFooter()}
            </form>
          </TabsContent>
        </>
      )}
    </Tabs>
  )

  if (page)
    return (
      <div className="mx-auto flex w-full max-w-3xl flex-col gap-6">
        <PageHeader
          title="Create Application"
          description="Connect a repository or container image and deploy to a node."
          actions={
            <Button
              variant="outline"
              render={
                <Link
                  href={
                    defaultProjectId
                      ? `/applications/${defaultProjectId}`
                      : "/applications"
                  }
                />
              }
            >
              Back to Projects
            </Button>
          }
        />
        <nav
          aria-label="Creation progress"
          className="flex items-center gap-3"
        >
          {["Select source", "Configure", "Review & deploy"].map(
            (name, index) => {
              const num = index + 1
              const isDone = step > num
              const isCurrent = step === num
              return (
                <React.Fragment key={name}>
                  {index > 0 && (
                    <span
                      aria-hidden="true"
                      className={cn(
                        "h-px flex-1 transition-colors",
                        step > index ? "bg-foreground/50" : "bg-border"
                      )}
                    />
                  )}
                  <div
                    aria-current={isCurrent ? "step" : undefined}
                    className="flex shrink-0 items-center gap-2"
                  >
                    <span
                      className={cn(
                        "flex size-6 items-center justify-center rounded-full border text-xs font-medium tabular-nums transition-colors",
                        isDone &&
                          "border-primary bg-primary text-primary-foreground",
                        isCurrent &&
                          "border-foreground bg-foreground text-background",
                        !isDone && !isCurrent && "text-muted-foreground"
                      )}
                    >
                      {isDone ? (
                        <CheckIcon aria-hidden="true" className="size-3.5" />
                      ) : (
                        num
                      )}
                    </span>
                    <span
                      className={cn(
                        "hidden text-sm sm:inline",
                        isCurrent
                          ? "font-medium text-foreground"
                          : "text-muted-foreground"
                      )}
                    >
                      {name}
                    </span>
                  </div>
                </React.Fragment>
              )
            }
          )}
        </nav>

        {submitError && (
          <Alert variant="destructive">
            <AlertTitle>
              {createdApp
                ? "Application created"
                : "Check application configuration"}
            </AlertTitle>
            <AlertDescription>{submitError}</AlertDescription>
          </Alert>
        )}

        {step === 1 && (
          <Card>
            <CardHeader>
              <CardTitle>Choose a source</CardTitle>
              <CardDescription>
                Pick where your application code or container image lives.
              </CardDescription>
            </CardHeader>
            <CardContent>{fields}</CardContent>
            <CardFooter className="justify-end border-t">
              <Button type="button" onClick={() => setStep(2)}>
                Continue
                <ArrowRightIcon data-icon="inline-end" />
              </Button>
            </CardFooter>
          </Card>
        )}

        {step === 2 && (
          <Card>
            <CardHeader>
              <CardTitle>Configure application</CardTitle>
              <CardDescription>
                Set your source details, target placement, and container port.
              </CardDescription>
            </CardHeader>
            <CardContent>{fields}</CardContent>
            {sourceTab === "github" && !selectedRepo && (
              <CardFooter className="border-t">
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => {
                    setStep(1)
                    setSubmitError(null)
                  }}
                >
                  <ArrowLeftIcon data-icon="inline-start" />
                  Back to source
                </Button>
              </CardFooter>
            )}
          </Card>
        )}

        {step === 3 && (
          <Card>
            <CardHeader>
              <CardTitle>Review &amp; deploy</CardTitle>
              <CardDescription>
                Confirm your settings before creating the application.
              </CardDescription>
            </CardHeader>
            <CardContent className="gap-4">
              <dl className="grid grid-cols-1 gap-x-6 gap-y-4 text-sm sm:grid-cols-2">
                <div className="flex min-w-0 flex-col gap-1">
                  <dt className="text-xs text-muted-foreground">Application</dt>
                  <dd className="truncate font-medium">{appName}</dd>
                </div>
                <div className="flex min-w-0 flex-col gap-1">
                  <dt className="text-xs text-muted-foreground">Source</dt>
                  <dd className="flex min-w-0 items-center gap-1.5 font-mono text-xs">
                    {sourceTab === "image" ? (
                      <ContainerIcon className="size-3.5 shrink-0 text-muted-foreground" />
                    ) : sourceTab === "git_url" ? (
                      <LinkIcon className="size-3.5 shrink-0 text-muted-foreground" />
                    ) : (
                      <GitBranchIcon className="size-3.5 shrink-0 text-muted-foreground" />
                    )}
                    <span className="truncate">
                      {sourceTab === "image"
                        ? image
                        : sourceTab === "git_url"
                          ? gitUrl
                          : selectedRepo?.full_name}
                    </span>
                  </dd>
                </div>
                <div className="flex min-w-0 flex-col gap-1">
                  <dt className="text-xs text-muted-foreground">Project</dt>
                  <dd className="truncate">{chosenProject?.name}</dd>
                </div>
                <div className="flex min-w-0 flex-col gap-1">
                  <dt className="text-xs text-muted-foreground">Environment</dt>
                  <dd className="truncate">
                    {environments.find((env) => env.id === environmentId)
                      ?.name ?? "Project default"}
                  </dd>
                </div>
                <div className="flex min-w-0 flex-col gap-1">
                  <dt className="text-xs text-muted-foreground">Target node</dt>
                  <dd className="flex flex-wrap items-center gap-2">
                    <span>{selectedNode?.node_name ?? "Unassigned"}</span>
                    {selectedNode && (
                      <StatusIndicator status={selectedNode.status} />
                    )}
                  </dd>
                </div>
                <div className="flex min-w-0 flex-col gap-1">
                  <dt className="text-xs text-muted-foreground">
                    Build &amp; Port
                  </dt>
                  <dd className="font-mono text-xs tabular-nums">
                    {sourceTab === "image"
                      ? `prebuilt_image · :${containerPort}`
                      : `${strategy} · ${gitBranch || "main"} · :${containerPort}`}
                  </dd>
                </div>
              </dl>
              {!createdApp && selectedNode?.status !== "online" && (
                <p className="text-xs text-muted-foreground">
                  Select an online node to deploy immediately.
                </p>
              )}
            </CardContent>
            <CardFooter className="flex-wrap justify-between gap-2 border-t">
              {createdApp ? (
                <Button
                  className="ml-auto"
                  onClick={() => onCreated(createdApp)}
                >
                  Open application
                </Button>
              ) : (
                <>
                  <Button
                    variant="outline"
                    disabled={submitting}
                    onClick={() => setStep(2)}
                  >
                    <ArrowLeftIcon data-icon="inline-start" />
                    Back to configuration
                  </Button>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      variant="outline"
                      disabled={submitting}
                      onClick={() => void submitApplication(false)}
                    >
                      Create only
                    </Button>
                    <Button
                      disabled={submitting || selectedNode?.status !== "online"}
                      onClick={() => void submitApplication(true)}
                    >
                      {submitting && <Spinner data-icon="inline-start" />}
                      Create and deploy
                    </Button>
                  </div>
                </>
              )}
            </CardFooter>
          </Card>
        )}
        <AppTemplatesDialog
          open={showTemplates}
          onOpenChange={setShowTemplates}
          projects={projects}
          nodes={nodes}
          defaultProjectId={defaultProjectId}
          onDeployed={({ application, deployment }) =>
            onCreated(application, deployment?.id)
          }
        />
      </div>
    )

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        onOpenChange(next)
        if (!next) {
          setSelectedRepo(null)
          setSubmitError(null)
          setPatError(null)
          setReposError(null)
          setLoadedReposForConnId(null)
          setProjectIdOverride(null)
          setNodeIdOverride(null)
        }
      }}
    >
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Create Application</DialogTitle>
          <DialogDescription>
            Import a repository from GitHub, paste a Git URL, or deploy a
            prebuilt container image.
          </DialogDescription>
        </DialogHeader>

        {fields}
      </DialogContent>
    </Dialog>
  )
}
