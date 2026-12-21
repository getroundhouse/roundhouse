use super::shared::{columns, sql};
use crate::catalog::model::{Column, Join, Signal, Table};

const SOURCE: &[Column] = &[
    Column::new("worker", "VARCHAR", "The worker's connection key, as the hub saw it."),
    Column::new("instance", "VARCHAR", "Where the provider ran the worker that reported."),
    Column::new("workspace", "VARCHAR", "ID of the workspace the worker serves."),
    Column::new("project", "VARCHAR", "ID of the workspace's project."),
];

const RUN: &[Column] = &[
    Column::new("run_id", "UBIGINT", "The agent run the process belongs to, unique on this hub."),
    Column::new("cli", "UINTEGER", "Which of the run's CLI processes this is. A run can use several in turn."),
    Column::new("pid", "UINTEGER", "Operating system process ID of the CLI."),
];

pub(super) fn agent_memory() -> Table {
    Table {
        name: "agent_memory",
        description: "Resident memory of each agent CLI process, read by its worker every second. Each row is one \
                      reading.",
        time_column: Some("observed_ns"),
        receipt_column: Some("received_ms"),
        retention: "24h by hub receipt, then summarized by the minute in agent_memory_minutes. Volume limits can \
                    shorten it.",
        coverage: "A worker keeps unsent readings for 5 minutes, so a reading can arrive late. missed counts batches \
                   missing just before one, and metric_gaps says why when the worker reported it. Check \
                   telemetry_cutoffs for early deletion.",
        columns: memory_columns(),
        signals: vec![Signal {
            kind: "metric",
            name: "process.memory.usage",
            description: "Resident memory of an agent CLI process. Read it from `resident_bytes`.".into(),
            predicate: "TRUE".into(),
            unit: Some("By"),
            metric_kind: Some("up_down_counter"),
            attributes: Vec::new(),
        }],
        joins: vec![
            Join {
                table: "agent_memory_minutes",
                keys: &["worker", "run_id", "cli"],
                description: "The same process once its readings are a day old.",
            },
            Join {
                table: "metric_gaps",
                keys: &["worker", "batch"],
                description: "Why batches before this one are missing, when the worker said.",
            },
        ],
        examples: vec![sql(&[
            "SELECT run_id, cli, pid, arg_max(resident_bytes, observed_ns) AS latest_bytes,",
            "       max(resident_bytes) AS peak_bytes",
            "FROM agent_memory",
            "WHERE received_ms >= epoch_ms('2026-12-20T12:00:00Z'::TIMESTAMPTZ)",
            "GROUP BY run_id, cli, pid",
            "ORDER BY peak_bytes DESC",
            "LIMIT 20",
        ])],
    }
}

fn memory_columns() -> Vec<Column> {
    columns(&[
        SOURCE,
        RUN,
        &[
            Column::new("batch", "UBIGINT", "The worker's batch sequence number, counted from 1 across reconnects."),
            Column::new(
                "observed_ns",
                "BIGINT",
                "When the worker read the process, by the worker's clock, in nanoseconds since the Unix epoch.",
            )
            .unit("ns"),
            Column::new("received_ms", "BIGINT", "When the hub committed the batch, by the hub's clock.").unit("ms"),
            Column::new("age_ms", "BIGINT", "How long the batch waited on the worker before delivery.").unit("ms"),
            Column::new("resident_bytes", "UBIGINT", "Resident memory of the process.").unit("By"),
            Column::new("missed", "UBIGINT", "Batches missing between the worker's previous batch and this one."),
            Column::new("weight", "UBIGINT", "Estimated bytes of the row, counted against the metrics allowance.")
                .unit("By"),
        ],
    ])
}

pub(super) fn agent_memory_minutes() -> Table {
    Table {
        name: "agent_memory_minutes",
        description: "One-minute summaries of agent_memory. Each row is one minute of one agent CLI process.",
        time_column: Some("minute_ms"),
        receipt_column: Some("received_ms"),
        retention: "30d by hub receipt. Volume limits can shorten it.",
        coverage: "A minute appears once its readings are a day old, and a late reading can still extend it. missed \
                   adds up the batches missing before the minute's readings. Check telemetry_cutoffs for early \
                   deletion.",
        columns: columns(&[
            SOURCE,
            RUN,
            &[
                Column::new(
                    "minute_ms",
                    "BIGINT",
                    "Start of the minute, by the worker's clock, in milliseconds since the Unix epoch.",
                )
                .unit("ms"),
                Column::new("received_ms", "BIGINT", "When the hub last committed a reading in the minute.").unit("ms"),
                Column::new("readings", "UBIGINT", "Readings in the minute."),
                Column::new("minimum", "UBIGINT", "Smallest resident memory in the minute.").unit("By"),
                Column::new("maximum", "UBIGINT", "Largest resident memory in the minute.").unit("By"),
                Column::new("mean_bytes", "DOUBLE", "Mean resident memory in the minute.").unit("By"),
                Column::new("last_bytes", "UBIGINT", "Resident memory of the minute's latest batch.").unit("By"),
                Column::new("missed", "UBIGINT", "Batches missing before the minute's readings."),
                Column::new("weight", "UBIGINT", "Estimated bytes of the row, counted against the metrics allowance.")
                    .unit("By"),
                Column::new("last_batch", "UBIGINT", "The worker's latest batch sequence number in the minute."),
            ],
        ]),
        signals: Vec::new(),
        joins: vec![Join {
            table: "agent_memory",
            keys: &["worker", "run_id", "cli"],
            description: "The readings of the latest day.",
        }],
        examples: vec![sql(&[
            "SELECT run_id, cli, max(maximum) AS peak_bytes",
            "FROM agent_memory_minutes",
            "GROUP BY run_id, cli",
            "ORDER BY peak_bytes DESC",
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
            SOURCE,
            &[
                Column::new("batch", "UBIGINT", "The worker's batch that carried the report."),
                Column::new("received_ms", "BIGINT", "When the hub committed that batch, by the hub's clock.")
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
            table: "agent_memory",
            keys: &["worker", "batch"],
            description: "The readings the batch carried.",
        }],
        examples: vec![sql(&[
            "SELECT worker, batch, received_ms, expired, evicted, rejected, dropped_bytes",
            "FROM metric_gaps",
            "ORDER BY received_ms DESC",
            "LIMIT 20",
        ])],
    }
}
