use super::shared::{ATTRIBUTES, ORIGIN, columns, sql};
use crate::catalog::model::{Column, Join, Table};
use crate::catalog::signals;

pub(super) fn client_spans() -> Table {
    Table {
        name: "client_spans",
        description: "Completed client spans. Each row describes one operation in a trace.",
        time_column: Some("start_ns"),
        receipt_column: Some("received_ms"),
        retention: "Routine traces 24h. Traces marked by the producer 7d. By hub receipt, and \
                    volume limits can shorten both.",
        coverage: "Clients send spans when they end. A span still open when the client stops has no row. \
                   Traces can expire before their logs. Check client_batches for observed skips and \
                   telemetry_cutoffs for early deletion.",
        columns: spans_columns(),
        signals: signals::spans(),
        joins: vec![
            Join {
                table: "client_logs",
                keys: &["device", "producer", "trace_id"],
                description: "Logs written inside a span carry its trace_id and span_id. Logs can outlive their trace.",
            },
            Join {
                table: "client_span_events",
                keys: &["device", "producer", "trace_id", "span_id"],
                description: "Each span can carry zero or more events.",
            },
        ],
        examples: vec![
            sql(&[
                "SELECT device, producer, hex(trace_id) AS trace, start_ns,",
                "       (end_ns - start_ns) / 1000000 AS duration_ms",
                "FROM client_spans",
                "WHERE name = 'dictation.recording'",
                "  AND attributes.get_text('dictation.outcome') = 'failed'",
                "  AND start_ns >= epoch_ns('2026-12-20T12:00:00Z'::TIMESTAMPTZ)",
                "ORDER BY start_ns DESC",
                "LIMIT 20",
            ]),
            sql(&[
                "SELECT name, hex(span_id) AS span, hex(parent_span_id) AS parent, status,",
                "       (end_ns - start_ns) / 1000000 AS duration_ms",
                "FROM client_spans",
                "WHERE trace_id = unhex('00000000000000000000000000000001')",
                "ORDER BY start_ns",
            ]),
            sql(&[
                "SELECT device, producer, start_ns, (end_ns - start_ns) / 1000000 AS load_ms,",
                "       attributes.get_int('dictation.retries') AS retries",
                "FROM client_spans",
                "WHERE name = 'dictation.model.load'",
                "ORDER BY start_ns DESC",
                "LIMIT 20",
            ]),
        ],
    }
}

fn spans_columns() -> Vec<Column> {
    columns(&[
        ORIGIN,
        &[
            Column::new("trace_id", "BLOB", "16-byte ID of the trace. Show it with hex()."),
            Column::new("span_id", "BLOB", "8-byte ID of the span, unique within its trace."),
            Column::new("parent_span_id", "BLOB", "The parent's span_id, or empty for the first span of a trace."),
            Column::new("name", "VARCHAR", "Name of the span, such as `dictation.recording`."),
            Column::new(
                "start_ns",
                "BIGINT",
                "When the span started, by the client's clock, in nanoseconds since the Unix epoch.",
            )
            .unit("ns"),
            Column::new("end_ns", "BIGINT", "When the span ended. Its duration is end_ns - start_ns.").unit("ns"),
            Column::new(
                "status",
                "INTEGER",
                "OpenTelemetry status: 0 unset, 1 ok, 2 error. The hub keeps no error text.",
            ),
            Column::new(
                "promoted",
                "BOOLEAN",
                "The producer marked this span for extended retention, for example after a failure, retry or slow \
                 operation. One marked span keeps the whole trace for up to 7 days.",
            ),
            ATTRIBUTES,
        ],
    ])
}

pub(super) fn client_span_events() -> Table {
    Table {
        name: "client_span_events",
        description: "Events attached to spans. Each row is one event on one span.",
        time_column: Some("observed_ns"),
        receipt_column: Some("received_ms"),
        retention: "Kept and expired with its trace, as client_spans.",
        coverage: "An event arrives with its parent span. The same gaps as in client_spans apply.",
        columns: columns(&[
            ORIGIN,
            &[
                Column::new("trace_id", "BLOB", "16-byte ID of the trace of the span that carried the event."),
                Column::new("span_id", "BLOB", "8-byte ID of the span that carried the event."),
                Column::new("name", "VARCHAR", "Name of the event, such as `dictation.model_load_retried`."),
                Column::new(
                    "observed_ns",
                    "BIGINT",
                    "When the event happened, by the client's clock, in nanoseconds since the Unix epoch.",
                )
                .unit("ns"),
                ATTRIBUTES,
            ],
        ]),
        signals: signals::span_events(),
        joins: vec![Join {
            table: "client_spans",
            keys: &["device", "producer", "trace_id", "span_id"],
            description: "The span that carried the event.",
        }],
        examples: vec![sql(&[
            "SELECT s.device, s.producer, s.start_ns, e.observed_ns",
            "FROM client_span_events e",
            "JOIN client_spans s USING (device, producer, trace_id, span_id)",
            "WHERE e.name = 'dictation.model_load_retried'",
            "ORDER BY e.observed_ns DESC",
            "LIMIT 20",
        ])],
    }
}
