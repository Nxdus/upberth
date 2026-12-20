ALTER TABLE node_metrics_samples
    ADD COLUMN IF NOT EXISTS max_temperature_celsius REAL,
    ADD COLUMN IF NOT EXISTS temperatures_json JSONB NOT NULL DEFAULT '[]'::jsonb;

ALTER TABLE alert_rules
    DROP CONSTRAINT IF EXISTS alert_rules_metric_check;

ALTER TABLE alert_rules
    ADD CONSTRAINT alert_rules_metric_check
    CHECK (metric IN ('cpu_percent', 'memory_percent', 'temperature_celsius'));
