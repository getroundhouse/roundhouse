use std::io;
use std::sync::Arc;

use models::DownloadError;

use crate::{DoesntRunHere, EngineError};

#[derive(Clone, Debug)]
pub enum Readiness {
    /// It asks first, or it's off.
    Off,
    Downloading,
    /// Core ML compiles it for the Neural Engine the first time.
    Preparing,
    Ready,
    Failed(Arc<Failure>),
    DoesntRunHere(DoesntRunHere),
}

#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error(transparent)]
    Download(DownloadError),
    #[error("a thread it needs couldn't start: {0}")]
    Start(io::Error),
    #[error(transparent)]
    Prepare(EngineError),
}

impl Failure {
    pub fn step(&self) -> &'static str {
        match self {
            Failure::Download(_) => "download",
            Failure::Start(_) => "start",
            Failure::Prepare(_) => "prepare",
        }
    }

    /// Why, in a few words for a person, finishing a sentence such as "Couldn't download the model:", with `here`
    /// naming the device, such as "this Mac".
    pub fn why(&self, here: &str) -> String {
        match self {
            Failure::Download(e) => e.why(here),
            Failure::Start(e) => format!("{e}."),
            Failure::Prepare(e) => format!("{e}."),
        }
    }
}
