-- GitHub App & Personal Access Token connections for Vercel-style repo imports

CREATE TABLE IF NOT EXISTS github_connections (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('github_app', 'pat')),
    name TEXT NOT NULL,
    account_login TEXT NOT NULL,
    account_avatar_url TEXT,
    app_id BIGINT,
    app_slug TEXT,
    installation_id BIGINT,
    client_id TEXT,
    html_url TEXT,
    secret_ciphertext BYTEA NOT NULL,
    secret_nonce BYTEA NOT NULL,
    webhook_secret_ciphertext BYTEA,
    webhook_secret_nonce BYTEA,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_github_connections_workspace
    ON github_connections(workspace_id, created_at DESC);

ALTER TABLE applications
    ADD COLUMN IF NOT EXISTS github_connection_id UUID REFERENCES github_connections(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS github_repo_full_name TEXT;

CREATE INDEX IF NOT EXISTS idx_applications_github_repo
    ON applications(github_connection_id, github_repo_full_name)
    WHERE github_connection_id IS NOT NULL;
