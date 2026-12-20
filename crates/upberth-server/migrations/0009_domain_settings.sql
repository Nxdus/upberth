-- Workspace panel domain and wildcard application domain configuration

CREATE TABLE IF NOT EXISTS domain_settings (
    workspace_id UUID PRIMARY KEY REFERENCES workspaces(id) ON DELETE CASCADE,
    panel_domain TEXT,
    panel_auto_https BOOLEAN NOT NULL DEFAULT TRUE,
    panel_web_port INTEGER NOT NULL DEFAULT 3000,
    panel_api_port INTEGER NOT NULL DEFAULT 8080,
    wildcard_domain TEXT,
    wildcard_auto_https BOOLEAN NOT NULL DEFAULT TRUE,
    server_public_ip TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
