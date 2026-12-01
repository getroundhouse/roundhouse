use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::writer::BoxMakeWriter;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

use crate::json::JsonLines;
use crate::levels::Levels;
use crate::panics;

/// Only a process's `main` starts one, since a test has a log of its own.
pub struct Log {
    levels: Levels,
    json: Option<BoxMakeWriter>,
    text: Option<BoxMakeWriter>,
}

#[derive(Debug, thiserror::Error)]
#[error("this process has started its log already")]
pub struct AlreadyStarted;

impl Log {
    pub fn new(levels: Levels) -> Self {
        Self { levels, json: None, text: None }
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

    /// Starts logging, including each panic and what's logged with the `log` crate, such as by GPUI.
    pub fn start(self) -> Result<(), AlreadyStarted> {
        let Self { levels, json, text } = self;
        let unread = levels.unread().map(str::to_owned);
        tracing_subscriber::registry()
            .with(levels.filter())
            .with(json.map(JsonLines::to))
            .with(
                text.map(|to| {
                    tracing_subscriber::fmt::layer().with_writer(to).with_ansi(false).log_internal_errors(false)
                }),
            )
            .try_init()
            .map_err(|_| AlreadyStarted)?;
        panics::log_each();
        if let Some(given) = unread {
            tracing::warn!(name: "log.levels.unread", given, "Couldn't read the levels to log at, so logging at the usual ones");
        }
        Ok(())
    }
}
