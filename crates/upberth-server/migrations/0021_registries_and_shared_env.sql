-- Private container registry credentials and project/environment shared env variables

CREATE TABLE IF NOT EXISTS container_registries (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    server TEXT NOT NULL,
    username TEXT NOT NULL,
    secret_ciphertext BYTEA NOT NULL,
    secret_nonce BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (workspace_id, server, username)
);

CREATE INDEX IF NOT EXISTS idx_container_registries_workspace
    ON container_registries (workspace_id);

ALTER TABLE applications
    ADD COLUMN IF NOT EXISTS registry_id UUID REFERENCES container_registries(id) ON DELETE SET NULL;

CREATE TABLE IF NOT EXISTS project_env_variables (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    project_id UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    environment_id UUID REFERENCES environments(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    ciphertext BYTEA NOT NULL,
    nonce BYTEA NOT NULL,
    is_build_time BOOLEAN NOT NULL DEFAULT FALSE,
    is_secret BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_project_env_unique_scope
    ON project_env_variables (
        project_id,
        COALESCE(environment_id, '00000000-0000-0000-0000-000000000000'::uuid),
        key
    );

CREATE INDEX IF NOT EXISTS idx_project_env_project
    ON project_env_variables (project_id);
