-- Preserve retained agent readings without copying the raw history.
ALTER TABLE agent_memory RENAME TO process_metrics;
ALTER TABLE process_metrics RENAME worker TO source;
ALTER TABLE process_metrics ADD COLUMN role VARCHAR DEFAULT 'agent';
ALTER TABLE process_metrics ADD COLUMN cpu_user_seconds DOUBLE;
ALTER TABLE process_metrics ADD COLUMN cpu_system_seconds DOUBLE;
ALTER TABLE metric_gaps RENAME worker TO source;
