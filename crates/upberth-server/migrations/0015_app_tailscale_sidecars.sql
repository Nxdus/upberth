CREATE TABLE IF NOT EXISTS app_tailscale_sidecars (
    application_id UUID PRIMARY KEY REFERENCES applications(id) ON DELETE CASCADE,
    workspace_id UUID NOT NULL,
    hostname TEXT NOT NULL,
    target_port INTEGER NOT NULL DEFAULT 80 CHECK (target_port BETWEEN 1 AND 65535),
    listen_port INTEGER NOT NULL DEFAULT 443 CHECK (listen_port BETWEEN 1 AND 65535),
    compose_service TEXT NULL,
    funnel BOOLEAN NOT NULL DEFAULT FALSE,
    protocol TEXT NOT NULL DEFAULT 'https' CHECK (protocol IN ('https', 'tcp')),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
