use gpui_kit::ElementId;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// GPUI gives its own errors as messages, with nothing to match.
    #[error("couldn't {step}")]
    Gpui {
        step: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("nothing drawn has the ID {0}")]
    NotDrawn(ElementId),
}

impl Error {
    pub(crate) fn gpui<E: Into<Box<dyn std::error::Error + Send + Sync>>>(
        step: &'static str,
    ) -> impl FnOnce(E) -> Self {
        move |source| Error::Gpui { step, source: source.into() }
    }
}
