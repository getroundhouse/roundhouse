use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use model_asr_nemotron::Nemotron;
use models::ModelFiles;

use super::Load;
use crate::{DoesntRunHere, Engine};

/// The next recording loads it again, which takes under a second once Core ML has compiled it, as
/// `docs/spec/settings.md` says.
pub const KEEP_FOR: Duration = Duration::from_mins(15);

pub struct Setup {
    pub files: ModelFiles,
    /// The folder every revision of it is kept in.
    pub dir: PathBuf,
    /// It serves each file at its path.
    pub from: String,
    pub load: Load,
    pub runs_here: RunsHere,
}

/// Whether the model runs on this device, or how to find out.
#[derive(Clone)]
pub enum RunsHere {
    /// Known at once, as Apple's systems say, or as a test says.
    Known(Result<(), DoesntRunHere>),
    /// Found on a separate thread once the model is made, since finding out takes a while, as loading ONNX Runtime
    /// does, and the thread that draws shouldn't wait for it.
    FoundOnAThread(Arc<dyn Fn() -> Result<(), DoesntRunHere> + Send + Sync>),
}

impl Setup {
    pub fn nemotron(dir: PathBuf) -> Self {
        let load: Load = Arc::new(|dir| Ok(Box::new(Nemotron::load(dir)?) as Box<dyn Engine>));
        let files = model_asr_nemotron::MODEL;
        // Apple's systems say at once, and elsewhere finding out loads ONNX Runtime.
        let runs_here = if cfg!(any(target_os = "macos", target_os = "ios")) {
            RunsHere::Known(model_asr_nemotron::runs_here())
        } else {
            RunsHere::FoundOnAThread(Arc::new(model_asr_nemotron::runs_here))
        };
        Self { files, dir, from: files.hugging_face(), load, runs_here }
    }
}
