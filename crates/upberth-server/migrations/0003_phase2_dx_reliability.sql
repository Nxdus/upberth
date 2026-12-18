-- Phase 2: Blue/green container tracking, pre-deploy diff snapshots, rollbacks, and PR previews

ALTER TABLE applications
    ADD COLUMN IF NOT EXISTS pr_previews_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS preview_base_domain TEXT;

ALTER TABLE deployments
    ADD COLUMN IF NOT EXISTS container_name TEXT,
    ADD COLUMN IF NOT EXISTS config_snapshot JSONB,
    ADD COLUMN IF NOT EXISTS env_keys TEXT[] NOT NULL DEFAULT ARRAY[]::TEXT[],
    ADD COLUMN IF NOT EXISTS preview_pr_number INTEGER,
    ADD COLUMN IF NOT EXISTS preview_domain TEXT;

CREATE TABLE IF NOT EXISTS preview_deployments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    application_id UUID NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
    pr_number INTEGER NOT NULL,
    branch TEXT NOT NULL,
    domain TEXT NOT NULL,
    deployment_id UUID REFERENCES deployments(id) ON DELETE SET NULL,
    container_name TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'closed', 'failed')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (application_id, pr_number)
);

CREATE INDEX IF NOT EXISTS idx_preview_deployments_app_status
    ON preview_deployments (application_id, status);
