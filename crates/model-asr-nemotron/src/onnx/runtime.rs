use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ort::environment::Environment;

use crate::EngineError;

/// ONNX Runtime's library, which the process loads once, from the first folder it's asked for. It runs the encoder
/// on the CPU, its default, as `docs/decisions/dictation-model-from-our-export.md` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    dir: PathBuf,
    /// How many of the CPU's threads a session runs each operator on, or `None` for as many as ONNX Runtime chooses.
    threads: Option<NonZeroUsize>,
}

/// The folder it was loaded from, with the environment every session is made in, or why it couldn't be.
static LOADED: OnceLock<(PathBuf, Result<Environment, String>)> = OnceLock::new();

impl Runtime {
    /// The folder that holds the library, as `tools/onnxruntime-fetch.sh` puts it.
    pub fn in_dir(dir: PathBuf) -> Self {
        Self { dir, threads: None }
    }

    /// Runs each session on `threads` of the CPU's threads, so the speech eval can time the encoder on fewer than
    /// ONNX Runtime chooses.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn with_threads(self, threads: NonZeroUsize) -> Self {
        Self { threads: Some(threads), ..self }
    }

    pub(super) fn threads(&self) -> Option<NonZeroUsize> {
        self.threads
    }

    /// Where a shipped app has it.
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    pub(crate) fn beside_the_executable() -> Result<Self, EngineError> {
        let exe = std::env::current_exe().map_err(|e| EngineError(format!("couldn't find this program: {e}")))?;
        let dir = exe.parent().ok_or_else(|| EngineError(format!("{} is in no folder", exe.display())))?;
        Ok(Self::in_dir(dir.to_path_buf()))
    }

    /// Loads the library the first time, and fails if another folder's was loaded before.
    pub(crate) fn environment(&self) -> Result<&'static Environment, EngineError> {
        let (dir, loaded) = LOADED.get_or_init(|| (self.dir.clone(), start(&self.dir)));
        if *dir != self.dir {
            return Err(EngineError(format!("ONNX Runtime is already loaded from {}", dir.display())));
        }
        loaded.as_ref().map_err(|e| EngineError(e.clone()))
    }
}

fn start(dir: &Path) -> Result<Environment, String> {
    let library = dir.join(format!("{DLL_PREFIX}onnxruntime{DLL_SUFFIX}"));
    let builder =
        ort::init_from(&library).map_err(|e| format!("couldn't load ONNX Runtime from {}: {e}", library.display()))?;
    builder.with_name("model-asr-nemotron").build().map_err(|e| format!("ONNX Runtime didn't start: {e}"))
}
