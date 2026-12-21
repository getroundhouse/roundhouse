use super::shared::{columns, sql};
use crate::catalog::model::{Column, Join, Signal, Table};

const SOURCE: Column = Column::new("source", "VARCHAR", "Hub launch ID or authenticated worker key for this launch.");
const LOCATION: &[Column] = &[
    Column::new("instance", "VARCHAR", "Worker’s provider instance. NULL for the hub process."),
    Column::new("workspace", "VARCHAR", "Worker’s workspace ID. NULL for the hub process."),
    Column::new("project", "VARCHAR", "Worker’s project ID. NULL for the hub process."),
];

const RUN: &[Column] = &[
    Column::new("run_id", "UBIGINT", "Agent run ID, unique on this hub. NULL for the hub and worker."),
    Column::new("cli", "UINTEGER", "Which of the run's CLI processes this is. A run can use several in turn."),
    Column::new("pid", "UINTEGER", "OS process ID. A PID can be reused."),
];

const ROLE: Column = Column::new("role", "VARCHAR", "Which process was measured: hub, worker or agent.");
const LIFETIME: &[&str] = &["source", "role", "run_id", "cli", "pid"];

pub(super) fn process_metrics() -> Table {
    Table {
        name: "process_metrics",
        description: "One process reading per second. CPU time and resident memory exclude child processes.",
        time_column: Some("observed_ns"),
        receipt_column: Some("received_ms"),
        retention: "24h by hub receipt, then summarized by the minute in process_metric_minutes. Volume limits can shorten it.",
        coverage: "Workers buffer up to five minutes. The hub can skip its own readings when busy. Check missed, \
                   metric_gaps and telemetry_cutoffs. A missing counter is NULL. CPU needs two readings from the \
                   same process. One busy core counts as 100%.",
        columns: process_columns(),
        signals: process_signals(),
        joins: vec![
            Join {
                table: "process_metric_minutes",
                keys: LIFETIME,
                description: "One process lifetime. Compare nullable keys with IS NOT DISTINCT FROM.",
            },
            Join {
                table: "metric_gaps",
                keys: &["source", "batch"],
                description: "Why batches before this one are missing, when the worker said.",
            },
        ],
        examples: vec![
            sql(&[
                "SELECT project, workspace, source, role, run_id, cli, pid, max(resident_bytes) AS peak_bytes",
                "FROM process_metrics",
                "WHERE received_ms >= epoch_ms('2026-12-20T12:00:00Z'::TIMESTAMPTZ)",
                "GROUP BY ALL ORDER BY peak_bytes DESC LIMIT 20",
            ]),
            sql(&[
                "SELECT project, workspace, role, run_id, cli, pid, observed_ns,",
                "       cpu_percent(observed_ns - lag(observed_ns) OVER lifetime,",
                "                   cpu_user_seconds - lag(cpu_user_seconds) OVER lifetime,",
                "                   cpu_system_seconds - lag(cpu_system_seconds) OVER lifetime) AS pct",
                "FROM process_metrics",
                "WHERE received_ms >= epoch_ms('2026-12-20T12:00:00Z'::TIMESTAMPTZ)",
                "WINDOW lifetime AS (PARTITION BY source, role, run_id, cli, pid ORDER BY batch)",
                "ORDER BY pct DESC NULLS LAST LIMIT 20",
            ]),
        ],
    }
}

fn process_signals() -> Vec<Signal> {
    vec![
        Signal {
            kind: "metric",
            name: "process.memory.usage",
            description: "Resident memory in resident_bytes.".into(),
            predicate: "resident_bytes IS NOT NULL".into(),
            unit: Some("By"),
            metric_kind: Some("up_down_counter"),
            attributes: Vec::new(),
        },
        Signal {
            kind: "metric",
            name: "process.cpu.time",
            description: "Cumulative user and system CPU seconds. Use cpu_percent(elapsed_ns, user_delta, \
                          system_delta) between consecutive samples of one lifetime."
                .into(),
            predicate: "cpu_user_seconds IS NOT NULL".into(),
            unit: Some("s"),
            metric_kind: Some("counter"),
            attributes: Vec::new(),
        },
    ]
}

fn process_columns() -> Vec<Column> {
    columns(&[
        &[SOURCE],
        LOCATION,
        RUN,
        &[
            Column::new("batch", "UBIGINT", "Sequence number for the source, counted from 1 across reconnects."),
            Column::new(
                "observed_ns",
                "BIGINT",
                "Observation time on the producer clock in nanoseconds since the Unix epoch.",
            )
            .unit("ns"),
            Column::new("received_ms", "BIGINT", "When the hub received the batch, by the hub's clock.").unit("ms"),
            Column::new("age_ms", "BIGINT", "Time queued on the worker before delivery. Zero for the hub.").unit("ms"),
            Column::new("resident_bytes", "UBIGINT", "Resident memory of the process.").unit("By"),
            Column::new(
                "missed",
                "UBIGINT",
                "Skipped source batches before this one. Shared by all readings in the batch.",
            ),
            Column::new("weight", "UBIGINT", "Estimated bytes of the row, counted against the metrics allowance.")
                .unit("By"),
            ROLE,
            Column::new("cpu_user_seconds", "DOUBLE", "Cumulative CPU time in user mode.").unit("s"),
            Column::new("cpu_system_seconds", "DOUBLE", "Cumulative CPU time in system mode.").unit("s"),
        ],
    ])
}

pub(super) fn process_metric_minutes() -> Table {
    Table {
        name: "process_metric_minutes",
        description: "One minute of one process lifetime. CPU endpoints are cumulative counters at the first and last CPU observations.",
        time_column: Some("minute_ms"),
        receipt_column: Some("received_ms"),
        retention: "30d by hub receipt. Volume limits can shorten it.",
        coverage: "A minute appears once its readings are a day old, and a late reading can still extend it. missed \
                   adds up the batches missing before the minute's readings. Check telemetry_cutoffs for early \
                   deletion.",
        columns: columns(&[
            &[SOURCE],
            LOCATION,
            RUN,
            &[
                Column::new(
                    "minute_ms",
                    "BIGINT",
                    "Start of the minute, by the producer clock, in milliseconds since the Unix epoch.",
                )
                .unit("ms"),
                Column::new("received_ms", "BIGINT", "When the hub last received a reading for this minute.")
                    .unit("ms"),
                Column::new("readings", "UBIGINT", "Readings in the minute."),
                Column::new("minimum", "UBIGINT", "Smallest resident memory in the minute.").unit("By"),
                Column::new("maximum", "UBIGINT", "Largest resident memory in the minute.").unit("By"),
                Column::new("mean_bytes", "DOUBLE", "Mean resident memory in the minute.").unit("By"),
                Column::new("last_bytes", "UBIGINT", "Resident memory in the latest batch. NULL if absent.").unit("By"),
                Column::new("missed", "UBIGINT", "Batches missing before the minute's readings."),
                Column::new("weight", "UBIGINT", "Estimated bytes of the row, counted against the metrics allowance.")
                    .unit("By"),
                Column::new("last_batch", "UBIGINT", "The source's latest batch sequence number in the minute."),
                ROLE,
                Column::new("memory_readings", "UBIGINT", "Readings with a memory measurement."),
                Column::new("first_cpu_ns", "BIGINT", "First CPU observation time.").unit("ns"),
                Column::new("last_cpu_ns", "BIGINT", "Last CPU observation time.").unit("ns"),
                Column::new("first_user_seconds", "DOUBLE", "Initial user time.").unit("s"),
                Column::new("last_user_seconds", "DOUBLE", "Final user time.").unit("s"),
                Column::new("first_system_seconds", "DOUBLE", "Initial system time.").unit("s"),
                Column::new("last_system_seconds", "DOUBLE", "Final system time.").unit("s"),
            ],
        ]),
        signals: Vec::new(),
        joins: vec![Join {
            table: "process_metrics",
            keys: LIFETIME,
            description: "The last day of the same process. Compare nullable keys with IS NOT DISTINCT FROM.",
        }],
        examples: vec![sql(&[
            "SELECT minute_ms, source, role, run_id, cli, pid, maximum AS peak_bytes,",
            "       cpu_percent(last_cpu_ns - first_cpu_ns, last_user_seconds - first_user_seconds,",
            "                   last_system_seconds - first_system_seconds) AS pct",
            "FROM process_metric_minutes",
            "ORDER BY pct DESC NULLS LAST",
            "LIMIT 20",
        ])],
    }
}

pub(super) fn metric_gaps() -> Table {
    Table {
        name: "metric_gaps",
        description: "Why a worker's readings are missing. Each row is one report of batches the worker lost, sent \
                      with the next batch that arrived.",
        time_column: None,
        receipt_column: Some("received_ms"),
        retention: "30d by hub receipt. Volume limits can shorten it.",
        coverage: "The hub keeps a report only if its counts agree with the batches it saw missing, so a gap can have \
                   no row.",
        columns: columns(&[
            &[Column::new("source", "VARCHAR", "Authenticated worker key for this launch.")],
            LOCATION,
            &[
                Column::new("batch", "UBIGINT", "The worker's batch that carried the report."),
                Column::new("received_ms", "BIGINT", "When the hub received that batch, by the hub's clock.")
                    .unit("ms"),
                Column::new("expired", "UBIGINT", "Batches the worker dropped after they waited 5 minutes unsent."),
                Column::new("evicted", "UBIGINT", "Batches the worker dropped because its queue was full."),
                Column::new("rejected", "UBIGINT", "Batches the hub rejected."),
                Column::new("dropped_bytes", "UBIGINT", "Bytes in the lost batches.").unit("By"),
                Column::new("oldest_age_ms", "UBIGINT", "Age of the oldest lost batch when this one was sent.")
                    .unit("ms"),
                Column::new("newest_age_ms", "UBIGINT", "Age of the newest lost batch when this one was sent.")
                    .unit("ms"),
                Column::new("weight", "UBIGINT", "Estimated bytes of the row, counted against the metrics allowance.")
                    .unit("By"),
            ],
        ]),
        signals: Vec::new(),
        joins: vec![Join {
            table: "process_metrics",
            keys: &["source", "batch"],
            description: "The readings the batch carried.",
        }],
        examples: vec![sql(&[
            "SELECT source, batch, received_ms, expired, evicted, rejected, dropped_bytes",
            "FROM metric_gaps",
            "ORDER BY received_ms DESC",
            "LIMIT 20",
        ])],
    }
}
