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
  active_deployment_id: string | null
  created_at: string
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
