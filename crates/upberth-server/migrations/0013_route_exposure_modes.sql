ALTER TABLE routes
    ADD COLUMN IF NOT EXISTS exposure_mode TEXT NOT NULL DEFAULT 'domain'
        CHECK (exposure_mode IN ('domain', 'local_port', 'local_domain', 'tailscale')),
    ADD COLUMN IF NOT EXISTS listen_port INTEGER NULL
        CHECK (listen_port IS NULL OR (listen_port BETWEEN 1 AND 65535)),
    ADD COLUMN IF NOT EXISTS tailscale_funnel BOOLEAN NOT NULL DEFAULT FALSE;
