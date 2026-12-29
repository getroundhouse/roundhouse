use std::sync::Arc;

use opentelemetry::{Context, ContextGuard, global};
use opentelemetry_sdk::metrics::SdkMeterProvider;
use prost::Message;

use super::definitions::Definitions;
use super::{Logs, Service, metrics, traces};

type Export = dyn Fn(&[i64], Signal, Vec<u8>) + Send + Sync;

pub(super) const ROUTE: &str = "roundhouse.pairing";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Logs,
    Metrics,
    Traces,
}

#[derive(Clone)]
pub struct Exporter {
    destinations: Arc<Destinations>,
    metrics: SdkMeterProvider,
}

pub(super) struct Destinations {
    pub(super) service: Service,
    pub(super) definitions: &'static Definitions,
    device: Box<dyn Fn() -> Vec<i64> + Send + Sync>,
    export: Box<Export>,
}

struct Owner(Option<i64>);

/// Set an opaque destination for synchronous work. An explicitly unavailable
/// destination must never fall back to device-wide export.
///
/// Attach the captured OpenTelemetry context on a new thread. Wrap a future with
/// `with_current_context()` before spawning it. A guard held across an await
/// could send another task's readings to this hub.
pub fn for_destination(destination: Option<i64>) -> ContextGuard {
    Context::new().with_value(Owner(destination)).attach()
}

impl Exporter {
    /// Capture destinations at observation time. The exporter may call
    /// `enqueue` much later, on the SDK's collection thread.
    pub fn new(
        service: Service,
        definitions: &'static Definitions,
        device: impl Fn() -> Vec<i64> + Send + Sync + 'static,
        enqueue: impl Fn(&[i64], Signal, Vec<u8>) + Send + Sync + 'static,
    ) -> Self {
        let destinations =
            Arc::new(Destinations { service, definitions, device: Box::new(device), export: Box::new(enqueue) });
        let metrics = metrics::provider(destinations.clone());
        Self { destinations, metrics }
    }

    /// Logs and finished spans enqueue synchronously. Collect the final
    /// interval of metrics on a background thread before flushing the queue.
    pub fn flush(&self) {
        if self.metrics.force_flush().is_err() {
            tracing::warn!(name: "telemetry.flush_failed", "Couldn't flush pending metrics");
        }
    }

    pub(crate) fn service(&self) -> Service {
        self.destinations.service
    }

    pub(crate) fn logs(&self) -> Logs {
        Logs(self.destinations.clone())
    }

    pub(crate) fn start(self) {
        global::set_tracer_provider(traces::provider(self.destinations.clone()));
        global::set_meter_provider(metrics::Meters(self.metrics, self.destinations));
    }
}

impl Destinations {
    pub(super) fn targets(&self, cx: &Context, device_wide: bool) -> Vec<i64> {
        if let Some(owner) = cx.get::<Owner>() {
            return owner.0.into_iter().collect();
        }
        if device_wide {
            return (self.device)();
        }
        Vec::new()
    }

    pub(super) fn send(&self, targets: &[i64], signal: Signal, request: &impl Message) {
        (self.export)(targets, signal, request.encode_to_vec());
    }
}
