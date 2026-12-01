//! How the model stands, and why it couldn't be made ready.

use std::io;
use std::sync::Arc;

use models::DownloadError;

use crate::EngineError;

/// How the model stands.
#[derive(Clone, Debug)]
pub enum Readiness {
    /// It isn't on: it asks first, or it's off.
    Off,
    /// Its files are being downloaded, as [`super::Model::progress`] says.
    Downloading,
    /// The thread that hears what's dictated is loading it, which Core ML compiles for the Neural Engine the first
    /// time.
    Preparing,
    /// Recordings can be heard.
    Ready,
    Failed(Arc<Failure>),
    /// This device can't run it, as [`super::Setup::runs_here`] says.
    DoesntRunHere,
}

/// Why the model couldn't be made ready, by the step that failed.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error(transparent)]
    Download(DownloadError),
    /// A thread dictation needs couldn't start.
    #[error("a thread it needs couldn't start: {0}")]
    Start(io::Error),
    #[error(transparent)]
    Prepare(EngineError),
}

impl Failure {
    /// The step that failed, as the log says it.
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
