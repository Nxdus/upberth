-- Monorepo support: per-application base directory and webhook watch paths

ALTER TABLE applications
    ADD COLUMN IF NOT EXISTS base_dir TEXT,
    ADD COLUMN IF NOT EXISTS watch_paths TEXT[] NOT NULL DEFAULT '{}';
