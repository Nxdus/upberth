ALTER TABLE applications
    ADD COLUMN IF NOT EXISTS compose_port_overrides_json TEXT;
