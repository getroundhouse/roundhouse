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
    #[cfg(feature = "local-export")]
    local: Option<crate::export::Local>,
}

impl Telemetry {
    /// `directives` is the value of `ROUNDHOUSE_LOG`, if set.
    pub fn new(service: &'static str, directives: Option<&str>) -> Self {
        Self {
            service,
            levels: Levels::new(directives),
            json: None,
            text: None,
            #[cfg(feature = "local-export")]
            local: None,
        }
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

    /// Enable local OTLP JSON for spans and metrics. The app opens each private file for append on its platform.
    #[cfg(feature = "local-export")]
    #[must_use]
    pub fn local_export(mut self, dir: &std::path::Path, open: crate::export::Open) -> Self {
        self.local = Some(crate::export::Local { dir: dir.to_owned(), open });
        self
    }

    /// Call once before creating instruments. Install the log first so it can report exporter failures.
    pub fn start(self) -> Result<(), AlreadyStarted> {
        logs::start(self.service, self.levels, self.json, self.text)?;
        #[cfg(feature = "local-export")]
        if let Some(local) = self.local {
            local.start(self.service);
        }
        Ok(())
    }
}
