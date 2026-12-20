-- Fold only the affected source intervals back into the summaries. A late
-- delivery can extend an interval whose other points have already aged out.
CREATE TEMP TABLE moving AS
SELECT device, producer, name, unit, attributes, bounds, 1000 AS resolution_ms,
       observed_ns // 1000000000 * 1000000000 AS bucket_ns, received_ms, observed_ns,
       readings::HUGEINT AS readings, gauge::HUGEINT AS gauge_sum, gauge AS gauge_min, gauge AS gauge_max, gauge AS gauge_last,
       histogram_sum, histogram_min, histogram_max, buckets::HUGEINT[] AS buckets, (weight + 40 + 8 * len(buckets))::UBIGINT AS weight
FROM client_metrics WHERE received_ms < $1;
INSERT INTO moving
SELECT * REPLACE (60000 AS resolution_ms, bucket_ns // 60000000000 * 60000000000 AS bucket_ns)
FROM client_metric_summaries WHERE resolution_ms = 1000 AND received_ms < $2;
UPDATE moving SET resolution_ms = 60000, bucket_ns = bucket_ns // 60000000000 * 60000000000
WHERE received_ms < $2;
DELETE FROM client_metrics WHERE received_ms < $1;
DELETE FROM client_metric_summaries WHERE resolution_ms = 1000 AND received_ms < $2;
INSERT INTO moving SELECT * FROM client_metric_summaries
WHERE (device, producer, resolution_ms, bucket_ns) IN
    (SELECT device, producer, resolution_ms, bucket_ns FROM moving);
DELETE FROM client_metric_summaries WHERE (device, producer, resolution_ms, bucket_ns) IN
    (SELECT device, producer, resolution_ms, bucket_ns FROM moving);
INSERT INTO client_metric_summaries
SELECT device, producer, name, unit, attributes, bounds, resolution_ms, bucket_ns,
       max(received_ms), max(observed_ns), sum(readings), sum(gauge_sum),
       min(gauge_min), max(gauge_max), arg_max(gauge_last, observed_ns),
       sum(histogram_sum), min(histogram_min), max(histogram_max),
       list_reduce(list(buckets), lambda a,b : list_transform(list_zip(a,b), lambda p : p[1] + p[2])),
       max(weight)
FROM moving GROUP BY ALL;
DROP TABLE moving;
