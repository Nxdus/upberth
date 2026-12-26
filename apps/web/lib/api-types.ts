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
  onboarding_completed: boolean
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

export type BuildStrategy =
  | "dockerfile"
  | "compose"
  | "prebuilt_image"
  | "nixpacks"
  | "railpack"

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
  github_connection_id: string | null
  github_repo_full_name: string | null
  image: string | null
  dockerfile_path: string | null
  compose_path: string | null
  healthcheck_path: string | null
  container_port: number
  has_webhook_secret: boolean
  pr_previews_enabled: boolean
  preview_base_domain: string | null
  active_deployment_id: string | null
  memory_limit_mb?: number | null
  cpu_limit?: number | null
  pids_limit?: number | null
  base_dir?: string | null
  watch_paths?: string[]
  registry_id?: string | null
  git_provider?: string | null
  git_deploy_key_id?: string | null
  gpu_passthrough?: boolean
  gpu_device_path?: string | null
  created_at: string
}

export interface CronJobRecord {
  id: string
  workspace_id: string
  application_id: string
  name: string
  schedule_cron: string
  command: string
  enabled: boolean
  last_run_at: string | null
  last_status: string | null
  created_at: string
}

export interface CronJobRunRecord {
  id: string
  workspace_id: string
  job_id: string
  application_id: string
  status: string
  exit_code: number | null
  output: string
  error_message: string | null
  started_at: string
  finished_at: string | null
}

export interface UptimeCheckRecord {
  id: string
  workspace_id: string
  application_id: string | null
  name: string
  url: string
  interval_secs: number
  timeout_secs: number
  expected_status: number
  ssl_alert_days: number
  enabled: boolean
  last_status: string
  last_status_code: number | null
  last_latency_ms: number | null
  last_ssl_days_remaining: number | null
  last_error: string | null
  last_checked_at: string | null
  created_at: string
}

export interface VolumeBackupPolicyRecord {
  id: string
  workspace_id: string
  application_id: string
  volume_id: string
  name: string
  schedule_cron: string
  retention_count: number
  s3_endpoint: string | null
  s3_bucket: string
  s3_prefix: string
  enabled: boolean
  created_at: string
}

export interface VolumeBackupRunRecord {
  id: string
  workspace_id: string
  policy_id: string
  application_id: string
  volume_id: string
  status: string
  object_key: string
  local_path: string | null
  size_bytes: number
  sha256: string | null
  error_message: string | null
  started_at: string
  finished_at: string | null
}

export interface FanCurvePoint {
  temp_c: number
  duty_percent: number
}

export interface NodeFanCurveRecord {
  id: string
  workspace_id: string
  node_id: string
  fan_id: string
  enabled: boolean
  points: FanCurvePoint[]
  updated_at: string
}

export interface GitDeployKeyPublic {
  id: string
  workspace_id: string
  name: string
  provider: string
  public_key_hint: string
  created_at: string
}

export interface EnvironmentRecord {
  id: string
  project_id: string
  name: string
  created_at: string
}

export interface ContainerRegistryPublic {
  id: string
  workspace_id: string
  name: string
  server: string
  username: string
  created_at: string
  updated_at: string
}

export interface SharedEnvVarPublic {
  id: string
  project_id: string
  environment_id: string | null
  key: string
  value: string | null
  is_build_time: boolean
  is_secret: boolean
  updated_at: string
}

export interface TemplateVolumeSpec {
  kind: VolumeMountKind
  name: string
  host_path: string | null
  mount_path: string
  read_only: boolean
}

export interface TemplateEnvSpec {
  key: string
  default_value: string | null
  description: string
  is_secret: boolean
  auto_generate: boolean
}

export interface AppTemplate {
  id: string
  name: string
  category: string
  description: string
  kind?: "prebuilt_image" | "inline_compose"
  image: string
  container_port: number
  healthcheck_path: string
  docs_url: string
  volumes: TemplateVolumeSpec[]
  env_vars: TemplateEnvSpec[]
  tags?: string[]
  requires_domain?: boolean
  services?: string[]
  compose_yaml?: string | null
}

export interface DeployTemplateResponse {
  application: ApplicationRecord
  deployment: DeploymentRecord | null
  generated_secrets: Record<string, string>
}

export type VolumeMountKind = "volume" | "bind" | "file"

export interface ApplicationVolumeRecord {
  id: string
  workspace_id: string
  application_id: string
  kind: VolumeMountKind
  name: string
  host_path: string | null
  mount_path: string
  file_content: string | null
  read_only: boolean
  created_at: string
  updated_at: string
}

export interface ApplicationServiceLinkRecord {
  id: string
  workspace_id: string
  application_id: string
  service_id: string
  env_var_key: string
  service_name: string
  service_slug: string
  service_kind: ManagedServiceKind
  service_status: string
  service_project_id: string | null
  service_node_id: string | null
  container_name: string
  host_port: number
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

export interface EnvSuggestion {
  key: string
  sources: string[]
  suggested_value: string | null
  hint: string | null
  has_default: boolean
  suggested_is_secret: boolean
  suggested_is_build_time: boolean
}

export interface EnvSuggestionsResponse {
  suggestions: EnvSuggestion[]
}

export type RouteExposureMode =
  | "domain"
  | "local_port"
  | "local_domain"
  | "tailscale"

export type TailscaleProtocol = "https" | "tcp"

export interface AppSidecarRecord {
  application_id: string
  workspace_id: string
  hostname: string
  target_port: number
  listen_port: number
  compose_service?: string | null
  funnel: boolean
  protocol: TailscaleProtocol
  updated_at: string
}

export interface AppTailscaleSidecarStatus {
  application_id: string
  container_name: string
  running: boolean
  connected: boolean
  backend_state?: string | null
  dns_name?: string | null
  tailscale_ips?: string[]
  auth_url?: string | null
  https_enabled?: boolean | null
  funnel_capable?: boolean | null
  serving?: boolean
  error?: string | null
}

export interface AppSidecarView {
  config: AppSidecarRecord | null
  status: AppTailscaleSidecarStatus | null
  error?: string | null
}

export interface RouteRecord {
  id: string
  workspace_id: string
  application_id: string
  host: string
  path_prefix: string
  target_port: number
  compose_service?: string | null
  auto_https: boolean
  exposure_mode?: RouteExposureMode
  listen_port?: number | null
  tailscale_funnel?: boolean
  tailscale_protocol?: TailscaleProtocol
  reconcile_status?: "active" | "error" | "pending" | string | null
  reconcile_error?: string | null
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
  windows_command?: string
  docker_command?: string
}

export interface RotateWebhookResponse {
  webhook_url: string
  secret: string
}

export type ManagedServiceKind =
  | "postgres"
  | "redis"
  | "seaweedfs"
  | "mysql"
  | "mariadb"
  | "mongodb"
  | "valkey"
  | "meilisearch"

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

export interface ServiceConnectionResponse {
  service_id: string
  connection_uri: string
  internal_uri: string
  username: string
  password: string
  database_name: string
  host_port: number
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

export interface TemperatureSensor {
  label: string
  temperature_celsius: number
  max_celsius?: number | null
  critical_celsius?: number | null
}

export interface MetricSampleRecord {
  node_id: string
  cpu_usage_percent: number
  memory_used_bytes: number
  memory_total_bytes: number
  disk_used_bytes: number
  disk_total_bytes: number
  network_rx_bytes_per_sec: number
  network_tx_bytes_per_sec: number
  load_avg_1m: number
  load_avg_5m: number
  load_avg_15m: number
  uptime_secs: number
  running_containers: number
  max_temperature_celsius?: number | null
  temperatures?: TemperatureSensor[]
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
  latest_version?: string | null
  update_available?: boolean
  protocol_version: number
  license: string
  agents: Array<{
    node_id: string
    node_name: string
    agent_version: string
    os?: string
    arch?: string
    runtime_mode?: string
    status: string
  }>
}

export interface SystemUpdateSettings {
  auto_check_enabled: boolean
  auto_update_head: boolean
  auto_update_agents: boolean
  allow_major_updates: boolean
  check_interval_hours: number
  maintenance_window_start: string
  maintenance_window_end: string
  maintenance_timezone: string
  release_repo: string | null
  release_base_url: string | null
  image_registry_prefix: string | null
}

export interface UpdaterSidecarJob {
  job_id: string
  status: string
  step: string
  previous_version?: string | null
  target_version: string
  backup_path?: string | null
  message?: string | null
  error?: string | null
  started_at: string
  finished_at?: string | null
}

export interface UpdaterSidecarStatus {
  configured: boolean
  connected: boolean
  updater_version: string | null
  docker_available: boolean
  compose_file_exists: boolean
  busy: boolean
  last_job: UpdaterSidecarJob | null
  error: string | null
}

export interface SystemUpdateRun {
  id: string
  target_type: string
  node_id: string | null
  node_name: string | null
  previous_version: string | null
  target_version: string
  status: string
  triggered_by: string
  actor_user_id: string | null
  message: string | null
  error: string | null
  backup_path: string | null
  request_id: string | null
  started_at: string
  finished_at: string | null
}

export interface SystemUpdateAgent {
  node_id: string
  node_name: string
  agent_version: string
  os: string
  arch: string
  runtime_mode: string
  status: string
  update_available: boolean
}

export interface SystemUpdatesResponse {
  server_version: string
  protocol_version?: number
  latest_version: string | null
  latest_release_url?: string | null
  latest_release_notes?: string | null
  latest_published_at?: string | null
  last_checked_at?: string | null
  update_available: boolean
  outdated_agents: number
  can_manage: boolean
  effective_release_repo?: string
  effective_image_prefix?: string
  updater?: UpdaterSidecarStatus
  settings?: SystemUpdateSettings
  agents?: SystemUpdateAgent[]
  history?: SystemUpdateRun[]
}

export interface NodeRouteItem {
  id: string
  application_id: string
  application_name: string
  project_id: string
  host: string
  path_prefix: string
  target_port: number
  auto_https: boolean
  exposure_mode?: RouteExposureMode
  listen_port?: number | null
  tailscale_funnel?: boolean
  tailscale_protocol?: TailscaleProtocol
  reconcile_status?: string | null
  reconcile_error?: string | null
  created_at: string
}

export interface DockerPruneResponse {
  request_id: string
  success: boolean
  output: string
  error: string | null
}

export interface ReconcileNodeProxyResponse {
  reconciled_routes: number
  success: boolean
  error: string | null
}

export interface ProxyControlResponse {
  request_id: string
  success: boolean
  running: boolean
  admin_reachable: boolean
  output: string
  error: string | null
}

export type FanControlMode = "auto" | "manual"

export interface FanSensor {
  id: string
  label: string
  rpm?: number | null
  duty_percent?: number | null
  mode: FanControlMode
  controllable: boolean
}

export interface FanControlResponse {
  request_id: string
  success: boolean
  supported: boolean
  fans: FanSensor[]
  error?: string | null
}

export interface DockerCleanupPolicyRecord {
  node_id: string
  workspace_id: string
  enabled: boolean
  schedule_cron: string
  threshold_percent: number
  include_build_cache: boolean
  prune_volumes: boolean
  last_run_at: string | null
  last_run_status: string | null
  last_run_output: string | null
  updated_at: string
}

export type GitHubConnectionKind = "github_app" | "pat"

export interface GitHubConnectionPublic {
  id: string
  workspace_id: string
  kind: GitHubConnectionKind
  name: string
  account_login: string
  account_avatar_url: string | null
  app_id: number | null
  app_slug: string | null
  installation_id: number | null
  install_url: string | null
  html_url: string | null
  status: "ready" | "pending_install" | string
  automatic_webhook: boolean
  created_at: string
}

export interface GitHubRepoSummary {
  id: number
  name: string
  full_name: string
  owner: string
  private: boolean
  default_branch: string
  clone_url: string
  html_url: string
  description: string | null
  language: string | null
  updated_at: string | null
}

export interface GitHubRepoInspectResponse {
  branches: string[]
  detected_strategy: BuildStrategy | null
  dockerfile_path: string | null
  compose_path: string | null
}

export interface CreateGitHubManifestResponse {
  action_url: string
  manifest: Record<string, unknown>
  state: string
  connection_id: string
}

export interface DomainSettingsPublic {
  workspace_id: string
  panel_domain: string | null
  panel_url: string | null
  panel_auto_https: boolean
  panel_web_port: number
  panel_api_port: number
  wildcard_domain: string | null
  wildcard_auto_https: boolean
  server_public_ip: string | null
  origin_cert_configured: boolean
  origin_cert_domains: string[]
  origin_cert_fingerprint: string | null
  updated_at: string
}
