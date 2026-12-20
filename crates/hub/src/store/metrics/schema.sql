CREATE TABLE IF NOT EXISTS agent_memory (
    worker VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR, session_id VARCHAR,
    run_id UBIGINT, cli UINTEGER, pid UINTEGER, batch UBIGINT, observed_ns BIGINT,
    received_ms BIGINT, age_ms BIGINT, resident_bytes UBIGINT, missed UBIGINT, weight UBIGINT
);
CREATE TABLE IF NOT EXISTS agent_memory_minutes (
    worker VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR, session_id VARCHAR,
    run_id UBIGINT, cli UINTEGER, pid UINTEGER, minute_ms BIGINT, received_ms BIGINT,
    readings UBIGINT, minimum UBIGINT, maximum UBIGINT, mean_bytes DOUBLE, last_bytes UBIGINT,
    missed UBIGINT, weight UBIGINT, last_batch UBIGINT,
    PRIMARY KEY(worker, run_id, cli, minute_ms)
);
CREATE TABLE IF NOT EXISTS metric_gaps (
    worker VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR, batch UBIGINT,
    received_ms BIGINT, expired UBIGINT, evicted UBIGINT, rejected UBIGINT,
    dropped_bytes UBIGINT, oldest_age_ms UBIGINT, newest_age_ms UBIGINT, weight UBIGINT
);
