CREATE INDEX IF NOT EXISTS idx_deployments_workspace_history
    ON deployments (workspace_id, created_at DESC, id DESC);
