ALTER TABLE routes
    ADD COLUMN IF NOT EXISTS tailscale_protocol TEXT NOT NULL DEFAULT 'https'
        CHECK (tailscale_protocol IN ('https', 'tcp'));
