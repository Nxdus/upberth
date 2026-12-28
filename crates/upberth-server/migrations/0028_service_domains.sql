CREATE TABLE service_domains (
    service_id UUID PRIMARY KEY REFERENCES managed_services(id) ON DELETE CASCADE,
    workspace_id UUID NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    host TEXT NOT NULL UNIQUE,
    bucket TEXT NOT NULL
);

CREATE INDEX service_domains_workspace_idx ON service_domains (workspace_id);
