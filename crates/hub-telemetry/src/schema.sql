CREATE TABLE IF NOT EXISTS process_metrics (
    source VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR,
    run_id UBIGINT, cli UINTEGER, pid UINTEGER, batch UBIGINT, observed_ns BIGINT,
    received_ms BIGINT, age_ms BIGINT, resident_bytes UBIGINT, missed UBIGINT, weight UBIGINT,
    role VARCHAR, cpu_user_seconds DOUBLE, cpu_system_seconds DOUBLE
);
CREATE TABLE IF NOT EXISTS process_metric_minutes (
    source VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR,
    run_id UBIGINT, cli UINTEGER, pid UINTEGER, minute_ms BIGINT, received_ms BIGINT,
    readings UBIGINT, minimum UBIGINT, maximum UBIGINT, mean_bytes DOUBLE, last_bytes UBIGINT,
    missed UBIGINT, weight UBIGINT, last_batch UBIGINT, role VARCHAR, memory_readings UBIGINT,
    first_cpu_ns BIGINT, last_cpu_ns BIGINT,
    first_user_seconds DOUBLE, last_user_seconds DOUBLE,
    first_system_seconds DOUBLE, last_system_seconds DOUBLE
);
CREATE TABLE IF NOT EXISTS metric_gaps (
    source VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR, batch UBIGINT,
    received_ms BIGINT, expired UBIGINT, evicted UBIGINT, rejected UBIGINT,
    dropped_bytes UBIGINT, oldest_age_ms UBIGINT, newest_age_ms UBIGINT, weight UBIGINT
);

CREATE TABLE IF NOT EXISTS client_batches (
    device VARCHAR, producer VARCHAR, batch UBIGINT, received_ms BIGINT, age_ms UBIGINT, weight UBIGINT,
    signal VARCHAR, missed UBIGINT, first_batch UBIGINT
);
CREATE TABLE IF NOT EXISTS client_logs (
    device VARCHAR, producer VARCHAR, batch UBIGINT, received_ms BIGINT, age_ms UBIGINT, weight UBIGINT,
    event_name VARCHAR, observed_ns BIGINT, severity INTEGER, trace_id BLOB, span_id BLOB,
    attributes STRUCT(name VARCHAR, int_value BIGINT, double_value DOUBLE, bool_value BOOLEAN, label VARCHAR)[]
);
CREATE TABLE IF NOT EXISTS client_spans (
    device VARCHAR, producer VARCHAR, batch UBIGINT, received_ms BIGINT, age_ms UBIGINT, weight UBIGINT,
    trace_id BLOB, span_id BLOB, parent_span_id BLOB, name VARCHAR, start_ns BIGINT, end_ns BIGINT,
    status INTEGER, promoted BOOLEAN,
    attributes STRUCT(name VARCHAR, int_value BIGINT, double_value DOUBLE, bool_value BOOLEAN, label VARCHAR)[]
);
CREATE TABLE IF NOT EXISTS client_span_events (
    device VARCHAR, producer VARCHAR, batch UBIGINT, received_ms BIGINT, age_ms UBIGINT, weight UBIGINT,
    trace_id BLOB, span_id BLOB, name VARCHAR, observed_ns BIGINT,
    attributes STRUCT(name VARCHAR, int_value BIGINT, double_value DOUBLE, bool_value BOOLEAN, label VARCHAR)[]
);
CREATE TABLE IF NOT EXISTS client_metrics (
    device VARCHAR, producer VARCHAR, batch UBIGINT, received_ms BIGINT, age_ms UBIGINT, weight UBIGINT,
    name VARCHAR, unit VARCHAR, start_ns BIGINT, observed_ns BIGINT,
    attributes STRUCT(name VARCHAR, int_value BIGINT, double_value DOUBLE, bool_value BOOLEAN, label VARCHAR)[],
    gauge UBIGINT, readings UBIGINT, histogram_sum DOUBLE, histogram_min DOUBLE, histogram_max DOUBLE,
    bounds DOUBLE[], buckets UBIGINT[]
);
CREATE TABLE IF NOT EXISTS client_metric_summaries (
    device VARCHAR, producer VARCHAR, name VARCHAR, unit VARCHAR,
    attributes STRUCT(name VARCHAR, int_value BIGINT, double_value DOUBLE, bool_value BOOLEAN, label VARCHAR)[],
    bounds DOUBLE[], resolution_ms BIGINT, bucket_ns BIGINT, received_ms BIGINT, observed_ns BIGINT,
    readings HUGEINT, gauge_sum HUGEINT, gauge_min UBIGINT, gauge_max UBIGINT, gauge_last UBIGINT,
    histogram_sum DOUBLE, histogram_min DOUBLE, histogram_max DOUBLE, buckets HUGEINT[], weight UBIGINT
);
-- A query crossing a volume cutoff can be incomplete even inside the normal history window.
CREATE TABLE IF NOT EXISTS telemetry_cutoffs (
    signal VARCHAR PRIMARY KEY, routine_before_ms BIGINT, important_before_ms BIGINT
);
