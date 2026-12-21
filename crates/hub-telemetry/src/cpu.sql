CREATE TEMP MACRO cpu_percent(elapsed_ns, user_delta, system_delta) AS
    CASE WHEN elapsed_ns > 0 AND user_delta >= 0 AND system_delta >= 0
         THEN (user_delta + system_delta) * 100000000000.0 / elapsed_ns END;
