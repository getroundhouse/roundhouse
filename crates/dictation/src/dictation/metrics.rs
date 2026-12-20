use std::sync::LazyLock;

use opentelemetry::global;
use opentelemetry::metrics::Gauge;

struct Metrics {
    audio: Gauge<u64>,
    processed: Gauge<u64>,
    backlog: Gauge<u64>,
    peak: Gauge<u64>,
    update_age: Gauge<u64>,
}

static METRICS: LazyLock<Metrics> = LazyLock::new(|| {
    let meter = global::meter("dictation");
    let milliseconds = |name: &'static str| meter.u64_gauge(name).with_unit("ms").build();
    Metrics {
        audio: milliseconds("dictation.audio.received"),
        processed: milliseconds("dictation.audio.processed"),
        backlog: milliseconds("dictation.audio.backlog"),
        peak: meter.u64_gauge("dictation.microphone.peak").with_unit("%").build(),
        update_age: milliseconds("dictation.transcript.age"),
    }
});

/// The current recording's totals. Recording IDs belong on logs and traces only.
pub(super) fn observe(audio: u64, processed: u64, backlog: u64, peak: u64, update_age: u64) {
    METRICS.audio.record(audio, &[]);
    METRICS.processed.record(processed, &[]);
    METRICS.backlog.record(backlog, &[]);
    METRICS.peak.record(peak, &[]);
    METRICS.update_age.record(update_age, &[]);
}
