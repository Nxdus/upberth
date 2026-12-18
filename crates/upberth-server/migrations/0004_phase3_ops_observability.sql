-- Phase 3: Managed services, S3 backups, host metrics history, alert rules/events, notifications

CREATE TABLE IF NOT EXISTS managed_services (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    project_id UUID REFERENCES projects(id) ON DELETE SET NULL,
    node_id UUID REFERENCES nodes(id) ON DELETE SET NULL,
    kind TEXT NOT NULL CHECK (kind IN ('postgres', 'redis', 'seaweedfs')),
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    image TEXT NOT NULL,
    container_name TEXT NOT NULL,
    host_port INTEGER NOT NULL CHECK (host_port BETWEEN 1 AND 65535),
    status TEXT NOT NULL DEFAULT 'provisioning' CHECK (status IN ('provisioning', 'running', 'stopped', 'failed')),
    username TEXT NOT NULL DEFAULT 'upberth',
    database_name TEXT NOT NULL DEFAULT 'app',
    credentials_ciphertext BYTEA NOT NULL,
    credentials_nonce BYTEA NOT NULL,
    connection_uri_ciphertext BYTEA NOT NULL,
    connection_uri_nonce BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (workspace_id, slug)
);

CREATE TABLE IF NOT EXISTS backup_policies (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    service_id UUID NOT NULL REFERENCES managed_services(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    schedule_cron TEXT NOT NULL DEFAULT '0 2 * * *',
    retention_count INTEGER NOT NULL DEFAULT 7,
    s3_endpoint TEXT,
    s3_bucket TEXT NOT NULL,
    s3_prefix TEXT NOT NULL DEFAULT 'upberth-backups/',
    s3_credentials_ciphertext BYTEA,
    s3_credentials_nonce BYTEA,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS backup_runs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    policy_id UUID NOT NULL REFERENCES backup_policies(id) ON DELETE CASCADE,
    service_id UUID NOT NULL REFERENCES managed_services(id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'succeeded', 'failed')),
    object_key TEXT NOT NULL,
    local_path TEXT,
    size_bytes BIGINT NOT NULL DEFAULT 0,
    sha256 TEXT,
    error_message TEXT,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ
);

CREATE TABLE IF NOT EXISTS node_metrics_samples (
    id BIGSERIAL PRIMARY KEY,
    node_id UUID NOT NULL,
    cpu_usage_percent REAL NOT NULL,
    memory_used_bytes BIGINT NOT NULL,
    memory_total_bytes BIGINT NOT NULL,
    uptime_secs BIGINT NOT NULL,
    running_containers INTEGER NOT NULL DEFAULT 0,
    recorded_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_node_metrics_node_time
    ON node_metrics_samples (node_id, recorded_at DESC);

CREATE TABLE IF NOT EXISTS alert_rules (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    metric TEXT NOT NULL CHECK (metric IN ('cpu_percent', 'memory_percent')),
    threshold REAL NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS alert_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    rule_id UUID REFERENCES alert_rules(id) ON DELETE SET NULL,
    node_id UUID NOT NULL,
    node_name TEXT NOT NULL,
    metric TEXT NOT NULL,
    value REAL NOT NULL,
    threshold REAL NOT NULL,
    message TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_alert_events_workspace_time
    ON alert_events (workspace_id, created_at DESC);

CREATE TABLE IF NOT EXISTS notification_channels (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('discord', 'slack', 'webhook')),
    target_url_ciphertext BYTEA NOT NULL,
    target_url_nonce BYTEA NOT NULL,
    signing_secret_ciphertext BYTEA,
    signing_secret_nonce BYTEA,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
