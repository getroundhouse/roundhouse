WITH recent AS (
    SELECT source, batch, pid, cli, resident_bytes, observed_ns, received_ms, age_ms, missed,
           cpu_user_seconds, cpu_system_seconds
    FROM process_metrics
    WHERE source = ? AND role = ? AND instance IS NOT DISTINCT FROM ?
        AND workspace IS NOT DISTINCT FROM ? AND run_id IS NOT DISTINCT FROM ?
    ORDER BY batch DESC LIMIT 2
), rates AS (
    SELECT *, cpu_percent(observed_ns - lag(observed_ns) OVER lifetime,
                          cpu_user_seconds - lag(cpu_user_seconds) OVER lifetime,
                          cpu_system_seconds - lag(cpu_system_seconds) OVER lifetime) AS cpu_percent
    FROM recent
    WINDOW lifetime AS (PARTITION BY cli, pid ORDER BY batch)
)
SELECT rates.*, expired, evicted, rejected, dropped_bytes, oldest_age_ms, newest_age_ms
FROM rates LEFT JOIN metric_gaps USING (source, batch)
ORDER BY batch DESC LIMIT 1
