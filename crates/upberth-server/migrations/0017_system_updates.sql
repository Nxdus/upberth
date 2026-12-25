-- System & Agent Updates: policy settings, cached release info, and run history

CREATE TABLE IF NOT EXISTS system_update_settings (
    id INT PRIMARY KEY CHECK (id = 1),
    auto_check_enabled BOOLEAN NOT NULL DEFAULT TRUE,
    auto_update_head BOOLEAN NOT NULL DEFAULT FALSE,
    auto_update_agents BOOLEAN NOT NULL DEFAULT FALSE,
    allow_major_updates BOOLEAN NOT NULL DEFAULT FALSE,
    check_interval_hours INT NOT NULL DEFAULT 6,
    maintenance_window_start TEXT NOT NULL DEFAULT '03:00',
    maintenance_window_end TEXT NOT NULL DEFAULT '05:00',
    maintenance_timezone TEXT NOT NULL DEFAULT 'UTC',
    release_repo TEXT,
    release_base_url TEXT,
    image_registry_prefix TEXT,
    last_checked_at TIMESTAMPTZ,
    last_etag TEXT,
    latest_version TEXT,
    latest_release_url TEXT,
    latest_release_notes TEXT,
    latest_published_at TIMESTAMPTZ,
    latest_assets_json JSONB,
    last_notified_version TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO system_update_settings (id) VALUES (1) ON CONFLICT (id) DO NOTHING;

CREATE TABLE IF NOT EXISTS system_update_runs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    target_type TEXT NOT NULL,
    node_id UUID,
    node_name TEXT,
    previous_version TEXT,
    target_version TEXT NOT NULL,
    status TEXT NOT NULL,
    triggered_by TEXT NOT NULL,
    actor_user_id UUID,
    message TEXT,
    error TEXT,
    backup_path TEXT,
    request_id UUID,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_system_update_runs_started_at
    ON system_update_runs (started_at DESC);

CREATE INDEX IF NOT EXISTS idx_system_update_runs_request_id
    ON system_update_runs (request_id)
    WHERE request_id IS NOT NULL;
