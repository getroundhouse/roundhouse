use tracing_subscriber::fmt::writer::BoxMakeWriter;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;

use crate::json::JsonLines;
use crate::levels::Levels;
use crate::panics;

#[derive(Debug, thiserror::Error)]
#[error("this process has started its log already")]
pub struct AlreadyStarted;

/// Includes panics and events sent through the `log` crate, such as GPUI's.
pub(crate) fn start(
    service: &'static str,
    levels: Levels,
    json: Option<BoxMakeWriter>,
    text: Option<BoxMakeWriter>,
) -> Result<(), AlreadyStarted> {
    let unread = levels.unread().map(str::to_owned);
    tracing_subscriber::registry()
        .with(levels.filter())
        .with(json.map(|to| JsonLines::to(service, to)))
        .with(
            text.map(|to| tracing_subscriber::fmt::layer().with_writer(to).with_ansi(false).log_internal_errors(false)),
        )
        .try_init()
        .map_err(|_| AlreadyStarted)?;
    panics::log_each();
    if let Some(given) = unread {
        tracing::warn!(name: "log.levels.unread", given, "Couldn't read the levels to log at, so logging at the usual ones");
    }
    Ok(())
}
