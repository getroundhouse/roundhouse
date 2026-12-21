use super::{batches, logs, metrics, processes, traces};
use crate::catalog::model::Table;

/// What clients sent, how it arrived, then process readings.
pub(crate) fn all() -> Vec<Table> {
    vec![
        logs::client_logs(),
        traces::client_spans(),
        traces::client_span_events(),
        metrics::client_metrics(),
        metrics::client_metric_summaries(),
        batches::client_batches(),
        processes::process_metrics(),
        processes::process_metric_minutes(),
        processes::metric_gaps(),
        batches::telemetry_cutoffs(),
    ]
}
