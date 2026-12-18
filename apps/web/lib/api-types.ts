export interface UserSummary {
  id: string
  email: string
  display_name: string
  is_instance_admin: boolean
}

export interface WorkspaceSummary {
  id: string
  slug: string
  name: string
  role: string
}

export interface AuthState {
  initialized: boolean
  user: UserSummary | null
  workspace: WorkspaceSummary | null
}

export interface ProjectRecord {
  id: string
  workspace_id: string
  slug: string
  name: string
  description: string
  default_environment_id: string
  created_at: string
}

export type BuildStrategy = "dockerfile" | "compose" | "prebuilt_image"

export interface ApplicationRecord {
  id: string
  workspace_id: string
  project_id: string
  environment_id: string
  node_id: string | null
  slug: string
  name: string
  build_strategy: BuildStrategy
  git_repository: string | null
  git_branch: string | null
  image: string | null
  dockerfile_path: string | null
  compose_path: string | null
  healthcheck_path: string | null
  container_port: number
  has_webhook_secret: boolean
  pr_previews_enabled: boolean
  preview_base_domain: string | null
  active_deployment_id: string | null
  created_at: string
}

export interface FieldDiff {
  field: string
  previous: string | null
  current: string | null
}

export interface PreDeployDiffResponse {
  active_deployment_id: string | null
  has_changes: boolean
  changed_fields: FieldDiff[]
  added_env_keys: string[]
  removed_env_keys: string[]
  current_env_count: number
}

export interface PreviewDeploymentRecord {
  id: string
  workspace_id: string
  application_id: string
  pr_number: number
  branch: string
  domain: string
  deployment_id: string | null
  container_name: string | null
  status: string
  created_at: string
  updated_at: string
}

export interface ContainerActionResponse {
  request_id: string
  success: boolean
  output: string
  error: string | null
}

export interface TerminalTicketResponse {
  ticket: string
  ws_url: string
  container_name: string
  expires_in_secs: number
}

export interface EnvVarPublic {
  id: string
  key: string
  value: string | null
  is_build_time: boolean
  is_secret: boolean
  updated_at: string
}

export interface RouteRecord {
  id: string
  workspace_id: string
  application_id: string
  host: string
  path_prefix: string
  target_port: number
  auto_https: boolean
  created_at: string
}

export type DeploymentPhase =
  | "queued"
  | "building"
  | "healthchecking"
  | "switching"
  | "running"
  | "failed"
  | "rolled_back"

export interface DeploymentRecord {
  id: string
  workspace_id: string
  application_id: string
  node_id: string | null
  status: DeploymentPhase
  commit_sha: string | null
  commit_message: string | null
  image_tag: string | null
  container_name: string | null
  rollback_from_id: string | null
  preview_pr_number: number | null
  preview_domain: string | null
  started_at: string | null
  finished_at: string | null
  created_at: string
}

export interface DeploymentLogRecord {
  deployment_id: string
  sequence: number
  stream: "stdout" | "stderr" | "system"
  line: string
  timestamp: string
}

export interface EnrollTokenResponse {
  token: string
  expires_at: string
  command: string
}

export interface RotateWebhookResponse {
  webhook_url: string
  secret: string
}

export type ManagedServiceKind = "postgres" | "redis" | "seaweedfs"

export interface ManagedServiceRecord {
  id: string
  workspace_id: string
  project_id: string | null
  node_id: string | null
  kind: ManagedServiceKind
  slug: string
  name: string
  image: string
  container_name: string
  host_port: number
  status: string
  username: string
  database_name: string
  created_at: string
}

export interface BackupPolicyRecord {
  id: string
  workspace_id: string
  service_id: string
  name: string
  schedule_cron: string
  retention_count: number
  s3_endpoint: string | null
  s3_bucket: string
  s3_prefix: string
  enabled: boolean
  created_at: string
}

export interface BackupRunRecord {
  id: string
  workspace_id: string
  policy_id: string
  service_id: string
  status: string
  object_key: string
  local_path: string | null
  size_bytes: number
  sha256: string | null
  error_message: string | null
  started_at: string
  finished_at: string | null
}

export interface MetricSampleRecord {
  node_id: string
  cpu_usage_percent: number
  memory_used_bytes: number
  memory_total_bytes: number
  uptime_secs: number
  running_containers: number
  recorded_at: string
}

export interface AlertRuleRecord {
  id: string
  workspace_id: string
  name: string
  metric: string
  threshold: number
  enabled: boolean
  created_at: string
}

export interface AlertEventRecord {
  id: string
  workspace_id: string
  rule_id: string | null
  node_id: string
  node_name: string
  metric: string
  value: number
  threshold: number
  message: string
  created_at: string
}

export interface NotificationChannelPublic {
  id: string
  workspace_id: string
  name: string
  kind: string
  enabled: boolean
  has_signing_secret: boolean
  created_at: string
}

export interface WorkspaceMemberRecord {
  workspace_id: string
  user_id: string
  email: string
  display_name: string
  role: string
  joined_at: string
}

export interface InvitationRecord {
  id: string
  workspace_id: string
  email: string
  role: string
  expires_at: string
  accepted_at: string | null
  created_at: string
}

export interface ApiKeyPublic {
  id: string
  workspace_id: string
  user_id: string
  name: string
  key_prefix: string
  role: string
  last_used_at: string | null
  revoked_at: string | null
  created_at: string
}

export interface AuditLogRecord {
  id: string
  workspace_id: string
  actor_user_id: string | null
  action: string
  target_type: string
  target_id: string
  metadata: Record<string, unknown>
  created_at: string
}

export interface SystemVersionInfo {
  server_version: string
  protocol_version: number
  license: string
  agents: Array<{
    node_id: string
    node_name: string
    agent_version: string
    status: string
  }>
}
