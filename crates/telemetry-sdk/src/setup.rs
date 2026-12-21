use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::writer::BoxMakeWriter;

use crate::levels::Levels;
use crate::logs::{self, AlreadyStarted};

/// The service name identifies the process across all signals. The app owns its choice of destinations.
pub struct Telemetry {
    service: &'static str,
    levels: Levels,
    json: Option<BoxMakeWriter>,
    text: Option<BoxMakeWriter>,
    export: Export,
}

enum Export {
    None,
    #[cfg(feature = "hub-export")]
    Hub(crate::hub::Hub),
    #[cfg(feature = "hub-export")]
    Client(crate::client::Exporter),
}

impl Telemetry {
    /// `directives` is the value of `ROUNDHOUSE_LOG`, if set.
    pub fn new(service: &'static str, directives: Option<&str>) -> Self {
        Self { service, levels: Levels::new(directives), json: None, text: None, export: Export::None }
    }

    #[must_use]
    pub fn json_to(mut self, to: impl for<'w> MakeWriter<'w> + Send + Sync + 'static) -> Self {
        self.json = Some(BoxMakeWriter::new(to));
        self
    }

    #[must_use]
    pub fn text_to(mut self, to: impl for<'w> MakeWriter<'w> + Send + Sync + 'static) -> Self {
        self.text = Some(BoxMakeWriter::new(to));
        self
    }

    /// Queue approved OTLP protobuf batches for the hub, as described in docs/principles/observability.md.
    /// The SDK calls `enqueue` on its collection thread. Return without waiting for delivery.
    #[cfg(feature = "hub-export")]
    #[must_use]
    pub fn metrics_to_hub(mut self, enqueue: impl Fn(Vec<u8>) + Send + Sync + 'static) -> Self {
        self.export = Export::Hub(crate::hub::Hub(Box::new(enqueue)));
        self
    }

    /// Send approved client events, traces and metrics to the owning hubs.
    #[cfg(feature = "hub-export")]
    #[must_use]
    pub fn client(exporter: crate::client::Exporter, directives: Option<&str>) -> Self {
        let mut setup = Self::new(exporter.service().name(), directives);
        setup.export = Export::Client(exporter);
        setup
    }

    /// Call once before creating instruments. Install the log first so it can report exporter failures.
    pub fn start(self) -> Result<(), AlreadyStarted> {
        #[cfg(feature = "hub-export")]
        let client = match &self.export {
            Export::Client(exporter) => Some(exporter.logs()),
            Export::None | Export::Hub(_) => None,
        };
        logs::start(
            self.service,
            self.levels,
            self.json,
            self.text,
            #[cfg(feature = "hub-export")]
            client,
        )?;
        match self.export {
            Export::None => {}
            #[cfg(feature = "hub-export")]
            Export::Hub(hub) => hub.start(self.service),
            #[cfg(feature = "hub-export")]
            Export::Client(exporter) => exporter.start(),
        }
        Ok(())
    }
}
