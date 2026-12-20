INSERT INTO agent_memory_minutes AS kept
SELECT worker, instance, workspace, project, session_id, run_id, cli, pid,
       (observed_ns // 60000000000) * 60000 AS minute_ms, max(received_ms),
       count(*), min(resident_bytes), max(resident_bytes), avg(resident_bytes),
       arg_max(resident_bytes, batch), sum(missed), max(weight) + 24, max(batch)
FROM agent_memory WHERE received_ms < ?
GROUP BY ALL
ON CONFLICT (worker, run_id, cli, minute_ms) DO UPDATE SET
   received_ms = greatest(kept.received_ms, excluded.received_ms),
   readings = kept.readings + excluded.readings,
   minimum = least(kept.minimum, excluded.minimum),
   maximum = greatest(kept.maximum, excluded.maximum),
   mean_bytes = (kept.mean_bytes * kept.readings + excluded.mean_bytes * excluded.readings)
              / (kept.readings + excluded.readings),
   last_bytes = if(excluded.last_batch > kept.last_batch, excluded.last_bytes, kept.last_bytes),
   missed = kept.missed + excluded.missed,
   last_batch = greatest(kept.last_batch, excluded.last_batch)
