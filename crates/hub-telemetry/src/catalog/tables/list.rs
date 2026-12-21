use super::{batches, logs, metrics, traces, workers};
use crate::catalog::model::Table;

/// In the order a reader would meet them: what clients sent, how it arrived, then the workers' readings.
pub(crate) fn all() -> Vec<Table> {
    vec![
        logs::client_logs(),
        traces::client_spans(),
        traces::client_span_events(),
        metrics::client_metrics(),
        metrics::client_metric_summaries(),
        batches::client_batches(),
        workers::agent_memory(),
        workers::agent_memory_minutes(),
        workers::metric_gaps(),
        batches::telemetry_cutoffs(),
    ]
}
