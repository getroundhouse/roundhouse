-- Replayed batches can extend either end of a minute. Keep cumulative CPU
-- endpoints so even a single reading can be compared with an adjacent minute.
MERGE INTO process_metric_minutes AS kept
USING (
    SELECT source, instance, workspace, project, run_id, cli, pid,
           (observed_ns // 60000000000) * 60000 AS minute_ms, max(received_ms) AS received_ms,
           count(*) AS readings, min(resident_bytes) AS minimum, max(resident_bytes) AS maximum,
           avg(resident_bytes) AS mean_bytes, arg_max_null(resident_bytes, batch) AS last_bytes,
           sum(missed) AS missed, max(weight) + 80 AS weight, max(batch) AS last_batch, role,
           count(resident_bytes) AS memory_readings,
           min(observed_ns) FILTER (WHERE cpu_user_seconds IS NOT NULL) AS first_cpu_ns,
           max(observed_ns) FILTER (WHERE cpu_user_seconds IS NOT NULL) AS last_cpu_ns,
           arg_min(cpu_user_seconds, observed_ns) AS first_user_seconds,
           arg_max(cpu_user_seconds, observed_ns) AS last_user_seconds,
           arg_min(cpu_system_seconds, observed_ns) AS first_system_seconds,
           arg_max(cpu_system_seconds, observed_ns) AS last_system_seconds
    FROM process_metrics WHERE received_ms < ?
    GROUP BY ALL
) AS incoming
ON kept.source = incoming.source AND kept.role = incoming.role AND kept.pid = incoming.pid
   AND kept.run_id IS NOT DISTINCT FROM incoming.run_id AND kept.cli IS NOT DISTINCT FROM incoming.cli
   AND kept.minute_ms = incoming.minute_ms
WHEN MATCHED THEN UPDATE SET
   received_ms = greatest(kept.received_ms, incoming.received_ms),
   readings = kept.readings + incoming.readings,
   minimum = least(kept.minimum, incoming.minimum),
   maximum = greatest(kept.maximum, incoming.maximum),
   memory_readings = kept.memory_readings + incoming.memory_readings,
   mean_bytes = (coalesce(kept.mean_bytes, 0) * kept.memory_readings + coalesce(incoming.mean_bytes, 0) * incoming.memory_readings)
                / nullif(kept.memory_readings + incoming.memory_readings, 0),
   last_bytes = if(incoming.last_batch > kept.last_batch, incoming.last_bytes, kept.last_bytes),
   missed = kept.missed + incoming.missed,
   last_batch = greatest(kept.last_batch, incoming.last_batch),
   first_cpu_ns = least(kept.first_cpu_ns, incoming.first_cpu_ns),
   last_cpu_ns = greatest(kept.last_cpu_ns, incoming.last_cpu_ns),
   first_user_seconds = if(kept.first_cpu_ns IS NULL OR incoming.first_cpu_ns < kept.first_cpu_ns, incoming.first_user_seconds, kept.first_user_seconds),
   last_user_seconds = if(kept.last_cpu_ns IS NULL OR incoming.last_cpu_ns > kept.last_cpu_ns, incoming.last_user_seconds, kept.last_user_seconds),
   first_system_seconds = if(kept.first_cpu_ns IS NULL OR incoming.first_cpu_ns < kept.first_cpu_ns, incoming.first_system_seconds, kept.first_system_seconds),
   last_system_seconds = if(kept.last_cpu_ns IS NULL OR incoming.last_cpu_ns > kept.last_cpu_ns, incoming.last_system_seconds, kept.last_system_seconds)
WHEN NOT MATCHED THEN INSERT BY NAME
