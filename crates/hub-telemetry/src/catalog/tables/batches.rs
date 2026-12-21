use super::shared::{DEVICE, PRODUCER, sql};
use crate::catalog::model::{Column, Join, Table};

pub(super) fn client_batches() -> Table {
    Table {
        name: "client_batches",
        description: "Client delivery receipts. Each row covers consecutive batches from one device, producer and signal.",
        time_column: None,
        receipt_column: Some("received_ms"),
        retention: "Logs and traces 7d, metrics 30d, by hub receipt. Volume limits can shorten both.",
        coverage: "Each producer starts a new sequence. A missing final batch can leave no gap. Late batches can \
                   fill gaps without changing missed. Check telemetry_cutoffs for early deletion.",
        columns: vec![
            DEVICE,
            PRODUCER,
            Column::new("batch", "UBIGINT", "Sequence number of the latest batch in the run."),
            Column::new(
                "received_ms",
                "BIGINT",
                "When the hub committed the latest batch in the run, by the hub's clock.",
            )
            .unit("ms"),
            Column::new("age_ms", "UBIGINT", "How long the latest batch waited on the client before delivery.")
                .unit("ms"),
            Column::new("weight", "UBIGINT", "Estimated bytes of the row, counted against its signal's allowance.")
                .unit("By"),
            Column::new("signal", "VARCHAR", "Which signal the batches carry: `logs`, `metrics` or `traces`."),
            Column::new(
                "missed",
                "UBIGINT",
                "Sequence numbers skipped before first_batch when the hub received it. The client may have discarded \
                 them, or they may arrive late.",
            ),
            Column::new("first_batch", "UBIGINT", "Sequence number of the first batch in the run."),
        ],
        signals: Vec::new(),
        joins: joins(),
        examples: vec![sql(&[
            "SELECT device, producer, signal, first_batch, batch, missed, received_ms",
            "FROM client_batches",
            "WHERE missed > 0",
            "ORDER BY received_ms DESC",
            "LIMIT 50",
        ])],
    }
}

fn joins() -> Vec<Join> {
    vec![
        Join {
            table: "client_logs",
            keys: &["device", "producer"],
            description: "Rows of signal = 'logs' whose batch is BETWEEN first_batch AND batch.",
        },
        Join {
            table: "client_spans",
            keys: &["device", "producer"],
            description: "Rows of signal = 'traces' whose batch is BETWEEN first_batch AND batch.",
        },
        Join {
            table: "client_metrics",
            keys: &["device", "producer"],
            description: "Rows of signal = 'metrics' whose batch is BETWEEN first_batch AND batch. Summaries keep \
                          no batch.",
        },
    ]
}

pub(super) fn telemetry_cutoffs() -> Table {
    Table {
        name: "telemetry_cutoffs",
        description: "Where volume limits deleted history early. Each row is one signal.",
        time_column: None,
        receipt_column: None,
        retention: "Kept for good. A cutoff only moves forward.",
        coverage: "A cutoff of 0 means volume limits have deleted nothing. Rows received before a cutoff can be \
                   missing even inside normal retention. routine_before_ms covers metric tables, debug logs and \
                   routine traces. important_before_ms covers info and above logs, promoted traces and \
                   client_batches.",
        columns: vec![
            Column::new("signal", "VARCHAR", "Which signal the cutoff applies to: `logs`, `metrics` or `traces`."),
            Column::new(
                "routine_before_ms",
                "BIGINT",
                "Routine rows the hub received before this time, by the hub's clock, can be missing.",
            )
            .unit("ms"),
            Column::new(
                "important_before_ms",
                "BIGINT",
                "Important rows the hub received before this time, by the hub's clock, can be missing.",
            )
            .unit("ms"),
        ],
        signals: Vec::new(),
        joins: Vec::new(),
        examples: vec![sql(&[
            "SELECT signal, epoch_ms(routine_before_ms) AS routine_before,",
            "       epoch_ms(important_before_ms) AS important_before",
            "FROM telemetry_cutoffs",
        ])],
    }
}
