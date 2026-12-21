use super::shared::{ATTRIBUTES, ORIGIN, columns, sql};
use crate::catalog::model::{Column, Join, Table};
use crate::catalog::signals;

pub(super) fn client_logs() -> Table {
    Table {
        name: "client_logs",
        description: "Structured client events. Each row is one log record.",
        time_column: Some("observed_ns"),
        receipt_column: Some("received_ms"),
        retention: "Debug and below 24h, info and above 7d by hub receipt. Volume limits can shorten both.",
        coverage: "Check client_batches for observed skips and telemetry_cutoffs for early deletion. A missing final \
                   batch can leave no evidence. An event with a specific owner goes only to that hub.",
        columns: logs_columns(),
        signals: signals::events(),
        joins: vec![
            Join {
                table: "client_spans",
                keys: &["device", "producer", "trace_id"],
                description: "One trace can contain many spans. Include span_id for one span. Traces can expire \
                              before logs. Skip logs whose trace_id is empty.",
            },
            Join {
                table: "client_batches",
                keys: &["device", "producer"],
                description: "A row covers a run of consecutive batches. Match signal = 'logs' and the log's batch \
                              BETWEEN first_batch AND batch. missed is the gap before the run.",
            },
        ],
        examples: vec![
            sql(&[
                "SELECT device, producer, observed_ns, hex(trace_id) AS trace",
                "FROM client_logs",
                "WHERE event_name = 'dictation.stalled'",
                "  AND attributes.get_bool('recognition')",
                "  AND observed_ns >= epoch_ns('2026-12-20T12:00:00Z'::TIMESTAMPTZ)",
                "  AND observed_ns < epoch_ns('2026-12-20T12:05:00Z'::TIMESTAMPTZ)",
                "ORDER BY observed_ns DESC",
                "LIMIT 20",
            ]),
            sql(&[
                "SELECT observed_ns, attributes.get_int('audio_ms') AS audio_ms,",
                "       attributes.get_int('processed_ms') AS processed_ms,",
                "       attributes.get_int('backlog_ms') AS backlog_ms",
                "FROM client_logs",
                "WHERE event_name = 'dictation.progress'",
                "  AND trace_id = unhex('00000000000000000000000000000001')",
                "ORDER BY observed_ns",
            ]),
            sql(&[
                "SELECT device, producer, hex(trace_id) AS trace, observed_ns,",
                "       attributes.get_text('how') AS how, attributes.get_int('recorded_ms') AS recorded_ms",
                "FROM client_logs",
                "WHERE event_name = 'dictation.ended'",
                "  AND observed_ns >= epoch_ns('2026-12-20T12:00:00Z'::TIMESTAMPTZ)",
                "ORDER BY observed_ns DESC",
                "LIMIT 20",
            ]),
        ],
    }
}

fn logs_columns() -> Vec<Column> {
    columns(&[
        ORIGIN,
        &[
            Column::new("event_name", "VARCHAR", "Stable name of the event, such as `dictation.stalled`."),
            Column::new(
                "observed_ns",
                "BIGINT",
                "When the client recorded the event, in nanoseconds since the Unix epoch. \
                     The hub can receive it much later.",
            )
            .unit("ns"),
            Column::new(
                "severity",
                "INTEGER",
                "OpenTelemetry severity number: 1 trace, 5 debug, 9 info, 13 warn, 17 error.",
            ),
            Column::new(
                "trace_id",
                "BLOB",
                "16-byte ID of the trace the event happened in, or empty outside any span. Show it with hex().",
            ),
            Column::new("span_id", "BLOB", "8-byte ID of the span the event happened in, or empty outside any span."),
            ATTRIBUTES,
        ],
    ])
}
