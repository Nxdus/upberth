CREATE TABLE IF NOT EXISTS node_cleanup_policies (
    node_id UUID PRIMARY KEY,
    workspace_id UUID NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    schedule_cron TEXT NOT NULL DEFAULT '0 3 * * *',
    threshold_percent INTEGER NOT NULL DEFAULT 80,
    include_build_cache BOOLEAN NOT NULL DEFAULT TRUE,
    prune_volumes BOOLEAN NOT NULL DEFAULT FALSE,
    last_run_at TIMESTAMPTZ,
    last_run_status TEXT,
    last_run_output TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_node_cleanup_policies_enabled
    ON node_cleanup_policies (enabled)
    WHERE enabled = TRUE;
