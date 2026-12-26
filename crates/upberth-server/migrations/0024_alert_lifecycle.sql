ALTER TABLE alert_events ADD COLUMN last_seen_at TIMESTAMPTZ;
ALTER TABLE alert_events ADD COLUMN resolved_at TIMESTAMPTZ;

CREATE UNIQUE INDEX idx_alert_events_open_incident
    ON alert_events (workspace_id, rule_id, node_id)
    WHERE last_seen_at IS NOT NULL AND resolved_at IS NULL AND rule_id IS NOT NULL;
