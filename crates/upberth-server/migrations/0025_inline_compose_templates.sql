ALTER TABLE applications
    ADD COLUMN IF NOT EXISTS inline_compose_yaml TEXT,
    ADD COLUMN IF NOT EXISTS inline_compose_files_json TEXT;
