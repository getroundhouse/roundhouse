use telemetry_sdk::client::definitions::MetricKind;

use super::shared::{ATTRIBUTES, DEVICE, ORIGIN, PRODUCER, columns, sql};
use crate::catalog::model::{Column, Join, Table};
use crate::catalog::signals;

pub(super) fn client_metrics() -> Table {
    Table {
        name: "client_metrics",
        description: "Raw client metrics. Each row is one gauge reading or one histogram interval.",
        time_column: Some("observed_ns"),
        receipt_column: Some("received_ms"),
        retention: "About 1 hour by hub receipt, then summarized in client_metric_summaries, which keeps 1 s buckets \
                    to 24h and 1 min buckets to 30d. Volume limits can shorten each.",
        coverage: "A reading is here only for its first hour, so ask client_metric_summaries about older ones. Check \
                   client_batches for observed skips and telemetry_cutoffs for early deletion.",
        columns: metrics_columns(),
        signals: signals::metrics(reading),
        joins: vec![Join {
            table: "client_metric_summaries",
            keys: &["device", "producer", "name"],
            description: "The same series once it's older than an hour. Combine both for a longer window.",
        }],
        examples: vec![
            sql(&[
                "SELECT observed_ns, gauge AS backlog_ms",
                "FROM client_metrics",
                "WHERE name = 'dictation.audio.backlog'",
                "  AND observed_ns >= epoch_ns('2026-12-20T12:00:00Z'::TIMESTAMPTZ)",
                "  AND observed_ns < epoch_ns('2026-12-20T12:05:00Z'::TIMESTAMPTZ)",
                "ORDER BY observed_ns",
            ]),
            sql(&[
                "SELECT device, sum(readings) AS calls, sum(histogram_sum) / sum(readings) AS mean_ms,",
                "       max(histogram_max) AS max_ms",
                "FROM client_metrics",
                "WHERE name = 'dictation.inference.duration'",
                "GROUP BY device",
            ]),
        ],
    }
}

fn metrics_columns() -> Vec<Column> {
    columns(&[
        ORIGIN,
        &[
            Column::new("name", "VARCHAR", "Metric name, such as `dictation.audio.backlog`."),
            Column::new("unit", "VARCHAR", "Unit of the metric, such as ms."),
            Column::new(
                "start_ns",
                "BIGINT",
                "Start of the interval a histogram point covers, by the client's clock, in nanoseconds since the \
                     Unix epoch.",
            )
            .unit("ns"),
            Column::new(
                "observed_ns",
                "BIGINT",
                "When the client took the reading or ended the histogram interval, in \
                     nanoseconds since the Unix epoch.",
            )
            .unit("ns"),
            ATTRIBUTES,
            Column::new("gauge", "UBIGINT", "The reading, for a gauge. NULL for a histogram."),
            Column::new(
                "readings",
                "UBIGINT",
                "Observations in the point: 1 for a gauge, the histogram's count otherwise.",
            ),
            Column::new("histogram_sum", "DOUBLE", "Sum of the histogram's observations. NULL for a gauge."),
            Column::new("histogram_min", "DOUBLE", "Smallest observation in the interval. NULL for a gauge."),
            Column::new("histogram_max", "DOUBLE", "Largest observation in the interval. NULL for a gauge."),
            Column::new("bounds", "DOUBLE[]", "Upper bounds of the histogram's buckets, ascending. Empty for a gauge."),
            Column::new(
                "buckets",
                "UBIGINT[]",
                "Observations in each bucket: one more than bounds, the last counting those above the final bound.",
            ),
        ],
    ])
}

fn reading(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::Gauge => "Read the value from `gauge`.",
        MetricKind::Histogram => {
            "Read `readings`, `histogram_sum`, `histogram_min`, `histogram_max`, `bounds` and `buckets`."
        }
    }
}

pub(super) fn client_metric_summaries() -> Table {
    Table {
        name: "client_metric_summaries",
        description: "Metric points folded into buckets. Each row is one series in one 1 s or 1 min bucket.",
        time_column: Some("bucket_ns"),
        receipt_column: Some("received_ms"),
        retention: "1 s buckets to 24h, then 1 min buckets to 30d, by hub receipt. Volume limits can shorten both.",
        coverage: "A point becomes a bucket after about an hour, so recent readings are in client_metrics. A late \
                   batch can extend a bucket already written. Check client_batches for observed skips and \
                   telemetry_cutoffs for early deletion.",
        columns: metric_summaries_columns(),
        signals: signals::metrics(summarized),
        joins: vec![Join {
            table: "client_metrics",
            keys: &["device", "producer", "name"],
            description: "The raw points of the latest hour.",
        }],
        examples: vec![
            sql(&[
                "SELECT bucket_ns, gauge_sum::DOUBLE / readings AS mean_backlog_ms, gauge_max AS max_backlog_ms",
                "FROM client_metric_summaries",
                "WHERE name = 'dictation.audio.backlog'",
                "  AND resolution_ms = 60000",
                "  AND bucket_ns >= epoch_ns('2026-12-20T00:00:00Z'::TIMESTAMPTZ)",
                "ORDER BY bucket_ns",
            ]),
            sql(&[
                "SELECT device, sum(readings) AS calls, sum(histogram_sum) / sum(readings) AS mean_ms,",
                "       max(histogram_max) AS max_ms",
                "FROM client_metric_summaries",
                "WHERE name = 'dictation.inference.duration'",
                "GROUP BY device",
            ]),
        ],
    }
}

fn metric_summaries_columns() -> Vec<Column> {
    vec![
        DEVICE,
        PRODUCER,
        Column::new("name", "VARCHAR", "Metric name, such as `dictation.audio.backlog`."),
        Column::new("unit", "VARCHAR", "Unit of the metric, such as ms."),
        ATTRIBUTES,
        Column::new("bounds", "DOUBLE[]", "Upper bounds of the histogram's buckets. Empty for a gauge."),
        Column::new("resolution_ms", "BIGINT", "Width of the bucket: 1000 or 60000.").unit("ms"),
        Column::new(
            "bucket_ns",
            "BIGINT",
            "Start of the bucket, aligned to its width, by the client's clock, in nanoseconds since the Unix epoch.",
        )
        .unit("ns"),
        Column::new("received_ms", "BIGINT", "When the hub last committed a point in the bucket, by the hub's clock.")
            .unit("ms"),
        Column::new("observed_ns", "BIGINT", "The latest observation time among the bucket's points.").unit("ns"),
        Column::new("readings", "HUGEINT", "Observations in the bucket: gauge readings, or histogram counts."),
        Column::new("gauge_sum", "HUGEINT", "Sum of the bucket's gauge readings. The mean is gauge_sum / readings."),
        Column::new("gauge_min", "UBIGINT", "Smallest gauge reading in the bucket."),
        Column::new("gauge_max", "UBIGINT", "Largest gauge reading in the bucket."),
        Column::new("gauge_last", "UBIGINT", "The latest gauge reading by observation time."),
        Column::new("histogram_sum", "DOUBLE", "Sum of the histogram's observations."),
        Column::new("histogram_min", "DOUBLE", "Smallest histogram observation in the bucket."),
        Column::new("histogram_max", "DOUBLE", "Largest histogram observation in the bucket."),
        Column::new("buckets", "HUGEINT[]", "Histogram observations in each of bounds' buckets, one more than bounds."),
        Column::new("weight", "UBIGINT", "Estimated bytes of the row, counted against the metrics allowance.")
            .unit("By"),
    ]
}

fn summarized(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::Gauge => "Read `readings`, `gauge_sum`, `gauge_min`, `gauge_max` and `gauge_last`.",
        MetricKind::Histogram => "Read `readings`, `histogram_sum`, `histogram_min`, `histogram_max` and `buckets`.",
    }
}
