-- Persistent volumes & config file mounts, container resource limits, and managed service links

ALTER TABLE applications
    ADD COLUMN IF NOT EXISTS memory_limit_mb INTEGER CHECK (memory_limit_mb IS NULL OR memory_limit_mb > 0),
    ADD COLUMN IF NOT EXISTS cpu_limit REAL CHECK (cpu_limit IS NULL OR cpu_limit > 0),
    ADD COLUMN IF NOT EXISTS pids_limit INTEGER CHECK (pids_limit IS NULL OR pids_limit > 0);

CREATE TABLE IF NOT EXISTS application_volumes (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    application_id UUID NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('volume', 'bind', 'file')),
    name TEXT NOT NULL,
    host_path TEXT,
    mount_path TEXT NOT NULL,
    file_content TEXT,
    read_only BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (application_id, mount_path)
);

CREATE INDEX IF NOT EXISTS idx_application_volumes_app
    ON application_volumes (application_id);

CREATE TABLE IF NOT EXISTS application_service_links (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    application_id UUID NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    service_id UUID NOT NULL REFERENCES managed_services(id) ON DELETE CASCADE,
    env_var_key TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (application_id, service_id)
);

CREATE INDEX IF NOT EXISTS idx_application_service_links_app
    ON application_service_links (application_id);

CREATE INDEX IF NOT EXISTS idx_application_service_links_service
    ON application_service_links (service_id);
