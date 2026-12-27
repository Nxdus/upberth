"use client"

import * as React from "react"
import Link from "next/link"
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  ChevronDownIcon,
  CopyIcon,
  ExternalLinkIcon,
  HardDriveIcon,
  KeyRoundIcon,
  RocketIcon,
} from "lucide-react"

import { AppTemplateLogo } from "@/components/app-template-logo"
import { ComposePortOverridesEditor } from "@/components/compose-port-overrides-editor"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button, buttonVariants } from "@/components/ui/button"
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible"
import { Field, FieldDescription, FieldLabel } from "@/components/ui/field"
import { Input } from "@/components/ui/input"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Spinner } from "@/components/ui/spinner"
import { toast } from "@/components/ui/toast"
import type {
  ApplicationRecord,
  AppTemplate,
  DeployTemplateResponse,
  ProjectRecord,
} from "@/lib/api-types"
import type { NodeSnapshot } from "@/lib/control-plane"
import {
  checkTemplatePorts,
  type ComposePortOverride,
  type ParseComposePortsResponse,
} from "@/lib/ports"

const DEPLOY_LATER = "deploy-later"

export function AppTemplateSetup({
  template,
  backHref,
  defaultProjectId,
  projects,
  nodes,
  workspaceLoading,
  onCreated,
}: {
  template: AppTemplate
  backHref: string
  defaultProjectId?: string
  projects: ProjectRecord[]
  nodes: NodeSnapshot[]
  workspaceLoading: boolean
  onCreated: (application: ApplicationRecord, deploymentId?: string) => void
}) {
  const [appName, setAppName] = React.useState(template.name)
  const [domain, setDomain] = React.useState("")
  const [chosenProjectId, setChosenProjectId] = React.useState<string | null>(
    null
  )
  const [chosenNodeId, setChosenNodeId] = React.useState(DEPLOY_LATER)
  const [environment, setEnvironment] = React.useState<Record<string, string>>(
    () =>
      Object.fromEntries(
        template.env_vars.map((spec) => [spec.key, spec.default_value ?? ""])
      )
  )
  const [submitting, setSubmitting] = React.useState(false)
  const [failure, setFailure] = React.useState<string | null>(null)
  const [created, setCreated] = React.useState<DeployTemplateResponse | null>(
    null
  )
  const [portOverrides, setPortOverrides] = React.useState<
    ComposePortOverride[]
  >([])
  const [portCheck, setPortCheck] =
    React.useState<ParseComposePortsResponse | null>(null)
  const [forceOverride, setForceOverride] = React.useState(false)
  const [overrideReason, setOverrideReason] = React.useState("")
  const successTitle = React.useRef<HTMLHeadingElement>(null)

  const project =
    projects.find(
      (project) => project.id === (chosenProjectId ?? defaultProjectId)
    ) ?? projects[0]
  const deployNode = nodes.find(
    (node) => node.node_id === chosenNodeId && node.status === "online"
  )
  const hasOnlineNode = nodes.some((node) => node.status === "online")
  const credentials = Object.entries(created?.generated_secrets ?? {})
  const isStack = template.kind === "inline_compose"
  const requiresDomain = Boolean(template.requires_domain)

  React.useEffect(() => {
    if (created) successTitle.current?.focus()
  }, [created])

  React.useEffect(() => {
    if (!isStack || !template.compose_yaml) return
    let active = true
    const timer = window.setTimeout(() => {
      void checkTemplatePorts(template.id, {
        node_id: deployNode?.node_id,
        env_overrides: environment,
        compose_port_overrides: portOverrides,
      })
        .then((res) => {
          if (active) setPortCheck(res)
        })
        .catch(() => {})
    }, 250)
    return () => {
      active = false
      window.clearTimeout(timer)
    }
  }, [isStack, template.id, template.compose_yaml, deployNode?.node_id, environment, portOverrides])

  function openApplication(result: DeployTemplateResponse) {
    onCreated(result.application, result.deployment?.id)
  }

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!project || submitting || created) return
    if (requiresDomain && !domain.trim()) {
      setFailure("A domain is required to deploy this stack template.")
      return
    }
    setSubmitting(true)
    setFailure(null)

    try {
      const response = await fetch(
        `/api/upberth/templates/${encodeURIComponent(template.id)}/deploy`,
        {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            project_id: project.id,
            node_id: deployNode?.node_id,
            name: appName.trim() || template.name,
            domain: domain.trim() || undefined,
            env_overrides: environment,
            compose_port_overrides: portOverrides,
            force_override: forceOverride,
            override_reason: forceOverride ? overrideReason.trim() : undefined,
          }),
        }
      )
      const result = (await response.json().catch(() => null)) as
        (DeployTemplateResponse & { error?: string }) | null
      if (!response.ok || !result?.application) {
        throw new Error(result?.error || "Could not create the application.")
      }

      setCreated(result)
      toast.add({
        type: "success",
        title: result.deployment
          ? `${result.application.name} is deploying`
          : `${result.application.name} created`,
      })
      if (!Object.keys(result.generated_secrets ?? {}).length)
        openApplication(result)
    } catch (error) {
      setFailure(
        error instanceof Error
          ? error.message
          : "Could not create the application."
      )
    } finally {
      setSubmitting(false)
    }
  }

  async function copyCredential(key: string, value: string) {
    try {
      await navigator.clipboard.writeText(value)
      toast.add({ type: "success", title: `Copied ${key}` })
    } catch {
      toast.add({
        type: "error",
        title: "Could not copy. Select the value to copy it manually.",
      })
    }
  }

  return (
    <section className="flex min-w-0 flex-col gap-6">
      {!created && (
        <Link
          href={backHref}
          className={buttonVariants({
            variant: "ghost",
            size: "sm",
            className: "-ml-2.5 self-start",
          })}
        >
          <ArrowLeftIcon data-icon="inline-start" />
          Back to templates
        </Link>
      )}

      <header className="flex items-start gap-4 border-b pb-6">
        <AppTemplateLogo templateId={template.id} size="large" />
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge variant="secondary">{template.category}</Badge>
            {isStack && <Badge variant="outline">Compose Stack</Badge>}
          </div>
          <h1 className="text-2xl font-semibold tracking-tight break-words">
            {template.name}
          </h1>
          <p className="text-sm text-muted-foreground">
            {template.description}
          </p>
        </div>
      </header>

      {created ? (
        <section
          aria-labelledby="template-created-title"
          className="flex max-w-2xl flex-col gap-4 rounded-xl border bg-card p-4 sm:p-6"
        >
          <div className="flex flex-col gap-1">
            <h2
              id="template-created-title"
              ref={successTitle}
              tabIndex={-1}
              className="flex items-center gap-2 font-semibold"
            >
              <KeyRoundIcon aria-hidden="true" className="size-4" />
              {credentials.length
                ? "Generated credentials"
                : "Application created"}
            </h2>
            {credentials.length > 0 && (
              <p className="text-sm text-muted-foreground">
                Copy these values before opening the application.
              </p>
            )}
          </div>
          {credentials.length > 0 && (
            <dl className="divide-y overflow-hidden rounded-lg border">
              {credentials.map(([key, value]) => (
                <div
                  key={key}
                  className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 gap-y-1 bg-background p-3"
                >
                  <dt className="font-mono text-xs font-medium break-all">
                    {key}
                  </dt>
                  <dd className="col-start-1 row-start-2 break-all">
                    <code className="font-mono text-xs text-muted-foreground">
                      {value}
                    </code>
                  </dd>
                  <Button
                    variant="outline"
                    size="icon-sm"
                    aria-label={`Copy ${key}`}
                    onClick={() => void copyCredential(key, value)}
                    className="col-start-2 row-span-2 row-start-1"
                  >
                    <CopyIcon />
                  </Button>
                </div>
              ))}
            </dl>
          )}
          <Button
            className="self-start"
            onClick={() => openApplication(created)}
          >
            Open application
            <ArrowRightIcon data-icon="inline-end" />
          </Button>
        </section>
      ) : (
        <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(15rem,0.55fr)]">
          <form
            onSubmit={(event) => void submit(event)}
            className="flex min-w-0 flex-col gap-5 rounded-xl border bg-card p-4 sm:p-6"
          >
            <h2 className="font-semibold">Application settings</h2>
            {!workspaceLoading && !projects.length && (
              <Alert>
                <AlertTitle>Create a project to continue</AlertTitle>
                <AlertDescription>
                  <Link
                    href="/applications"
                    className="underline underline-offset-4"
                  >
                    Open Applications
                  </Link>
                </AlertDescription>
              </Alert>
            )}

            <div className="grid gap-4 sm:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="template-app-name">
                  Application name
                </FieldLabel>
                <Input
                  id="template-app-name"
                  value={appName}
                  disabled={submitting}
                  onChange={(event) => setAppName(event.target.value)}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="template-domain">
                  {requiresDomain ? "Domain (required)" : "Domain (optional)"}
                </FieldLabel>
                <Input
                  id="template-domain"
                  value={domain}
                  placeholder="app.example.com"
                  required={requiresDomain}
                  disabled={submitting}
                  onChange={(event) => setDomain(event.target.value)}
                />
                {requiresDomain && (
                  <FieldDescription>
                    Used to generate public URLs inside this Compose stack.
                  </FieldDescription>
                )}
              </Field>
              <Field>
                <FieldLabel htmlFor="template-project">Project</FieldLabel>
                <Select
                  value={project?.id ?? null}
                  disabled={workspaceLoading || !projects.length || submitting}
                  onValueChange={setChosenProjectId}
                >
                  <SelectTrigger id="template-project" className="w-full">
                    <SelectValue>
                      {project?.name ??
                        (workspaceLoading
                          ? "Loading projects…"
                          : "Select project")}
                    </SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    {projects.map((project) => (
                      <SelectItem key={project.id} value={project.id}>
                        {project.name}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel htmlFor="template-node">Target node</FieldLabel>
                <Select
                  value={deployNode?.node_id ?? DEPLOY_LATER}
                  disabled={workspaceLoading || submitting}
                  onValueChange={(value) =>
                    setChosenNodeId(value ?? DEPLOY_LATER)
                  }
                >
                  <SelectTrigger id="template-node" className="w-full">
                    <SelectValue>
                      {deployNode?.node_name ?? "Deploy later"}
                    </SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value={DEPLOY_LATER}>Deploy later</SelectItem>
                    {nodes.map((node) => (
                      <SelectItem
                        key={node.node_id}
                        value={node.node_id}
                        disabled={node.status !== "online"}
                      >
                        {node.node_name}
                        {node.status === "online" ? "" : ` (${node.status})`}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                {!workspaceLoading && !hasOnlineNode && (
                  <FieldDescription>
                    You can deploy once a node is online.
                  </FieldDescription>
                )}
              </Field>
            </div>

            {isStack && portCheck && portCheck.ports.length > 0 && (
              <div className="flex flex-col gap-2 border-t pt-4">
                <div className="text-sm font-medium">Published Host Ports</div>
                <ComposePortOverridesEditor
                  ports={portCheck.ports}
                  overrides={portOverrides}
                  conflicts={portCheck.conflicts}
                  scanWarning={portCheck.scan_warning}
                  parseError={portCheck.parse_error}
                  canOverride={portCheck.can_override}
                  forceOverride={forceOverride}
                  overrideReason={overrideReason}
                  onForceOverrideChange={setForceOverride}
                  onOverrideReasonChange={setOverrideReason}
                  onOverridesChange={(next) => {
                    setPortOverrides(next)
                    setForceOverride(false)
                  }}
                  disabled={submitting}
                />
              </div>
            )}

            {isStack && template.compose_yaml && (
              <Collapsible className="border-t pt-4">
                <CollapsibleTrigger className="flex w-full items-center justify-between gap-2 text-left text-sm font-medium outline-none focus-visible:underline [&[data-panel-open]>svg]:rotate-180">
                  Preview Compose YAML
                  <ChevronDownIcon
                    aria-hidden="true"
                    className="size-4 shrink-0 text-muted-foreground transition-transform"
                  />
                </CollapsibleTrigger>
                <CollapsibleContent className="pt-3">
                  <pre className="max-h-72 overflow-auto rounded-lg border bg-muted/40 p-3 font-mono text-xs leading-relaxed">
                    <code>{template.compose_yaml}</code>
                  </pre>
                </CollapsibleContent>
              </Collapsible>
            )}

            {template.env_vars.length > 0 && (
              <Collapsible className="rounded-lg border">
                <CollapsibleTrigger className="group flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg px-3 py-2.5 text-left text-sm font-medium outline-none hover:bg-muted/45 focus-visible:ring-2 focus-visible:ring-ring">
                  Advanced environment variables
                  <ChevronDownIcon
                    aria-hidden="true"
                    className="size-4 shrink-0 text-muted-foreground transition-transform group-aria-expanded:rotate-180"
                  />
                </CollapsibleTrigger>
                <CollapsibleContent className="flex flex-col gap-4 border-t p-3">
                  {template.env_vars.map((spec) => (
                    <Field key={spec.key}>
                      <FieldLabel
                        htmlFor={`template-env-${spec.key}`}
                        className="flex-wrap"
                      >
                        <span className="font-mono break-all">{spec.key}</span>
                        {spec.auto_generate && (
                          <Badge variant="secondary">Auto-generated</Badge>
                        )}
                      </FieldLabel>
                      <Input
                        id={`template-env-${spec.key}`}
                        type={spec.is_secret ? "password" : "text"}
                        autoComplete={
                          spec.is_secret ? "new-password" : undefined
                        }
                        placeholder={
                          spec.auto_generate
                            ? "Leave blank to generate"
                            : undefined
                        }
                        value={environment[spec.key] ?? ""}
                        disabled={submitting}
                        onChange={({ target: { value } }) =>
                          setEnvironment((current) => ({
                            ...current,
                            [spec.key]: value,
                          }))
                        }
                      />
                      <FieldDescription>{spec.description}</FieldDescription>
                    </Field>
                  ))}
                </CollapsibleContent>
              </Collapsible>
            )}

            {failure && (
              <Alert variant="destructive">
                <AlertTitle>Application setup failed</AlertTitle>
                <AlertDescription>{failure}</AlertDescription>
              </Alert>
            )}

            <div className="flex justify-end border-t pt-4">
              <Button
                type="submit"
                disabled={workspaceLoading || !project || submitting}
                className="w-full sm:w-auto"
              >
                {submitting ? (
                  <Spinner />
                ) : deployNode ? (
                  <RocketIcon data-icon="inline-start" />
                ) : null}
                {submitting
                  ? deployNode
                    ? "Starting deployment…"
                    : "Creating application…"
                  : deployNode
                    ? "Deploy"
                    : "Create without deploying"}
              </Button>
            </div>
          </form>

          <aside
            aria-labelledby="template-defaults-title"
            className="flex min-w-0 flex-col gap-4 rounded-xl border bg-card p-4 sm:p-5"
          >
            <h2 id="template-defaults-title" className="font-semibold">
              Template defaults
            </h2>
            <dl className="flex flex-col gap-3 text-sm">
              {isStack ? (
                <div className="flex flex-col gap-1.5">
                  <dt className="text-muted-foreground">Included services</dt>
                  <dd className="flex flex-wrap gap-1.5">
                    {(template.services ?? []).map((service) => (
                      <Badge
                        key={service}
                        variant="secondary"
                        className="font-mono text-[11px]"
                      >
                        {service}
                      </Badge>
                    ))}
                  </dd>
                </div>
              ) : (
                <div className="flex flex-col gap-1">
                  <dt className="text-muted-foreground">Docker image</dt>
                  <dd className="font-mono text-xs leading-relaxed break-all">
                    {template.image}
                  </dd>
                </div>
              )}
              <div className="flex justify-between gap-2">
                <dt className="text-muted-foreground">Container port</dt>
                <dd className="font-mono text-xs">{template.container_port}</dd>
              </div>
              <div className="flex justify-between gap-2">
                <dt className="text-muted-foreground">Health check</dt>
                <dd className="font-mono text-xs break-all">
                  {template.healthcheck_path}
                </dd>
              </div>
              {template.volumes.length > 0 && (
                <div className="flex flex-col gap-2 border-t pt-3">
                  <dt className="text-muted-foreground">Storage mounts</dt>
                  {template.volumes.map((volume) => (
                    <dd
                      key={volume.mount_path}
                      className="flex items-start gap-2 font-mono text-xs break-all"
                    >
                      <HardDriveIcon
                        aria-hidden="true"
                        className="size-3.5 shrink-0 text-muted-foreground"
                      />
                      {volume.mount_path}
                      {volume.read_only && " (read-only)"}
                    </dd>
                  ))}
                </div>
              )}
            </dl>
            <div className="border-t pt-3">
              <a
                href={template.docs_url}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-1.5 text-sm font-medium underline-offset-4 hover:underline focus-visible:underline"
              >
                Documentation
                <ExternalLinkIcon aria-hidden="true" className="size-3.5" />
              </a>
            </div>
          </aside>
        </div>
      )}
    </section>
  )
}
