-- Phase 5 complete suite:
-- 1) Cron jobs & one-off tasks
-- 2) HTTP uptime monitoring & SSL expiry checks
-- 3) Application volume S3 backups
-- 4) Expanded managed service engines (mysql, mariadb, mongodb, valkey, meilisearch)
-- 5) Generic Git / GitLab / Gitea / Forgejo + SSH deploy keys
-- 6) Zero-config build strategies (nixpacks, railpack)
-- 8) Auto fan curves per node/fan
-- 9) GPU passthrough on applications

-- #4: Expand managed_services.kind CHECK constraint
ALTER TABLE managed_services DROP CONSTRAINT IF EXISTS managed_services_kind_check;
ALTER TABLE managed_services ADD CONSTRAINT managed_services_kind_check
    CHECK (kind IN ('postgres', 'redis', 'seaweedfs', 'mysql', 'mariadb', 'mongodb', 'valkey', 'meilisearch'));

-- #6: Expand applications.build_strategy CHECK constraint
ALTER TABLE applications DROP CONSTRAINT IF EXISTS applications_build_strategy_check;
ALTER TABLE applications ADD CONSTRAINT applications_build_strategy_check
    CHECK (build_strategy IN ('dockerfile', 'compose', 'prebuilt_image', 'nixpacks', 'railpack'));

-- #5: SSH Deploy Keys
CREATE TABLE IF NOT EXISTS git_deploy_keys (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    provider TEXT NOT NULL DEFAULT 'generic' CHECK (provider IN ('generic', 'gitlab', 'gitea', 'forgejo', 'github')),
    public_key_hint TEXT NOT NULL DEFAULT '',
    private_key_ciphertext BYTEA NOT NULL,
    private_key_nonce BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (workspace_id, name)
);

-- #5 & #9: Application columns for Git provider/deploy key and GPU passthrough
ALTER TABLE applications
    ADD COLUMN IF NOT EXISTS git_provider TEXT DEFAULT 'github',
    ADD COLUMN IF NOT EXISTS git_deploy_key_id UUID REFERENCES git_deploy_keys(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS gpu_passthrough BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS gpu_device_path TEXT;

-- #1: Scheduled Cron Jobs & One-Off Tasks
CREATE TABLE IF NOT EXISTS cron_jobs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    application_id UUID NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    schedule_cron TEXT NOT NULL,
    command TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    last_run_at TIMESTAMPTZ,
    last_status TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_cron_jobs_app ON cron_jobs (application_id);

CREATE TABLE IF NOT EXISTS cron_job_runs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    job_id UUID NOT NULL REFERENCES cron_jobs(id) ON DELETE CASCADE,
    application_id UUID NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'failed')),
    exit_code INTEGER,
    output TEXT NOT NULL DEFAULT '',
    error_message TEXT,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_cron_job_runs_job ON cron_job_runs (job_id, started_at DESC);

-- #2: HTTP Uptime Monitoring & SSL Expiry Checks
CREATE TABLE IF NOT EXISTS uptime_checks (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    application_id UUID REFERENCES applications(id) ON DELETE SET NULL,
    name TEXT NOT NULL,
    url TEXT NOT NULL,
    interval_secs INTEGER NOT NULL DEFAULT 60,
    timeout_secs INTEGER NOT NULL DEFAULT 10,
    expected_status INTEGER NOT NULL DEFAULT 200,
    ssl_alert_days INTEGER NOT NULL DEFAULT 14,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    last_status TEXT NOT NULL DEFAULT 'pending',
    last_status_code INTEGER,
    last_latency_ms INTEGER,
    last_ssl_days_remaining INTEGER,
    last_error TEXT,
    last_checked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_uptime_checks_workspace ON uptime_checks (workspace_id);

-- #3: Application Volume Backups
CREATE TABLE IF NOT EXISTS volume_backup_policies (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    application_id UUID NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    volume_id UUID NOT NULL REFERENCES application_volumes(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    schedule_cron TEXT NOT NULL DEFAULT '0 3 * * *',
    retention_count INTEGER NOT NULL DEFAULT 7,
    s3_endpoint TEXT,
    s3_bucket TEXT NOT NULL,
    s3_prefix TEXT NOT NULL DEFAULT 'upberth-volume-backups/',
    s3_credentials_ciphertext BYTEA,
    s3_credentials_nonce BYTEA,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS volume_backup_runs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    policy_id UUID NOT NULL REFERENCES volume_backup_policies(id) ON DELETE CASCADE,
    application_id UUID NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    volume_id UUID NOT NULL REFERENCES application_volumes(id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'succeeded', 'failed')),
    object_key TEXT NOT NULL,
    local_path TEXT,
    size_bytes BIGINT NOT NULL DEFAULT 0,
    sha256 TEXT,
    error_message TEXT,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ
);

-- #8: Auto Fan Curves
CREATE TABLE IF NOT EXISTS node_fan_curves (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    node_id UUID NOT NULL REFERENCES nodes(id) ON DELETE CASCADE,
    fan_id TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    points_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (node_id, fan_id)
);
