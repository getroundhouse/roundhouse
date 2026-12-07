use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use model_asr_nemotron::Nemotron;
use models::ModelFiles;

use super::Load;
use crate::Engine;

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
    pub runs_here: fn() -> bool,
}

impl Setup {
    pub fn nemotron(dir: PathBuf) -> Self {
        let load: Load = Arc::new(|dir| Ok(Box::new(Nemotron::load(dir)?) as Box<dyn Engine>));
        let files = model_asr_nemotron::MODEL;
        Self { files, dir, from: files.hugging_face(), load, runs_here: model_asr_nemotron::runs_here }
    }
}
