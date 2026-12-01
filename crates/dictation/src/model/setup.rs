//! Which model, where its files are kept and come from, and how it's loaded from them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use models::ModelFiles;

use super::Load;
use crate::Engine;
use crate::nemotron::{self, Nemotron};

/// How long the model stays loaded with nothing dictated, after which the next recording loads it again, which takes
/// under a second once Core ML has compiled it, as `docs/spec/settings.md` says.
pub const KEEP_FOR: Duration = Duration::from_mins(15);

/// Where a model's files are kept, where they come from, and how it's loaded from them: the real model, or a test's.
pub struct Setup {
    pub files: ModelFiles,
    /// The folder every revision of it is kept in.
    pub dir: PathBuf,
    /// Where its files are downloaded from, which serves each at its path.
    pub from: String,
    pub load: Load,
    /// Whether this device can run it.
    pub runs_here: fn() -> bool,
}

impl Setup {
    /// Nemotron, with its files kept in `dir`, from Hugging Face.
    pub fn nemotron(dir: PathBuf) -> Self {
        let load: Load = Arc::new(|dir| Ok(Box::new(Nemotron::load(dir)?) as Box<dyn Engine>));
        let files = nemotron::MODEL;
        Self { files, dir, from: files.hugging_face(), load, runs_here: nemotron::runs_here }
    }
}
