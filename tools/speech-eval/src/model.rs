use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, ensure};
use dictation::Engine;
use model_asr_nemotron::{MODEL, Nemotron, Runtime, Window};

use crate::args::EngineKind;
use crate::cache::Cache;

/// What hears the clips: Core ML's export, as the Mac app runs it, or the ONNX export, run by ONNX Runtime, as Windows
/// and Linux will.
#[derive(Clone)]
pub(crate) struct Model {
    files: PathBuf,
    onnx: Option<Runtime>,
}

impl Model {
    /// Core ML's: the folder in `given`, once it holds the pinned revision's files, each as long as it should be, so a
    /// run is stamped with the model it heard with, or else the cache's, downloaded first if they aren't there. The
    /// ONNX export's: the folder in `given`, with ONNX Runtime's library in `runtime`.
    pub(crate) fn chosen(
        engine: EngineKind,
        given: Option<PathBuf>,
        runtime: Option<PathBuf>,
        cache: &Cache,
    ) -> anyhow::Result<Self> {
        match engine {
            EngineKind::CoreMl => {
                ensure!(
                    model_asr_nemotron::runs_here(),
                    "dictation's model runs only on a Mac with macOS {} or later",
                    model_asr_nemotron::OLDEST_MACOS
                );
                let files = match given {
                    Some(dir) => pinned(&dir).map(|()| dir)?,
                    None => download(cache)?,
                };
                Ok(Self { files, onnx: None })
            }
            EngineKind::Onnx => {
                let files = given.context("--engine onnx needs --model, the ONNX export's folder")?;
                let runtime = runtime.with_context(|| {
                    format!("--engine onnx needs {}, the folder tools/onnxruntime-fetch.sh prints", crate::RUNTIME_VAR)
                })?;
                Ok(Self { files, onnx: Some(Runtime::in_dir(runtime)) })
            }
        }
    }

    /// `boost` in place of the app's, if it's given.
    pub(crate) fn engine(&self, boost: Option<f32>) -> Result<Box<dyn Engine>, dictation::EngineError> {
        let engine = match &self.onnx {
            None => Nemotron::load(&self.files)?,
            Some(runtime) => Nemotron::load_onnx(&self.files, runtime, Window::CORE_ML)?,
        };
        // Each clip is heard under every condition in turn, so its audio is encoded once.
        let engine = engine.remembering_encodings();
        Ok(Box::new(match boost {
            Some(boost) => engine.with_hint_boost(boost),
            None => engine,
        }))
    }

    /// What a run is stamped as having heard with: Core ML's pinned revision, or the ONNX export's folder's name, since
    /// that folder can hold an export no revision pins, such as one just made.
    pub(crate) fn stamp(&self) -> String {
        match &self.onnx {
            None => MODEL.revision.to_string(),
            Some(_) => format!("onnx {}", self.files.file_name().unwrap_or_default().to_string_lossy()),
        }
    }
}

fn pinned(dir: &Path) -> anyhow::Result<()> {
    for file in MODEL.files {
        let at = dir.join(file.path);
        let length = std::fs::metadata(&at).map(|metadata| metadata.len());
        ensure!(
            length.ok() == Some(file.size_bytes),
            "{} isn't the model's revision {}: {} isn't there, or isn't {} bytes",
            dir.display(),
            MODEL.revision,
            at.display(),
            file.size_bytes
        );
    }
    Ok(())
}

fn download(cache: &Cache) -> anyhow::Result<PathBuf> {
    let dir = cache.dir().join("model-asr-nemotron");
    if !MODEL.is_here(&dir) {
        eprintln!("downloading the model ({} GB)", MODEL.size_bytes() / 1_000_000_000);
        let mut shown = 0;
        let mut progress = |progress: models::Progress| {
            let percent = progress.done_bytes * 100 / progress.total_bytes.max(1);
            if percent >= shown + 10 {
                shown = percent;
                eprintln!("{percent}%");
            }
            ControlFlow::Continue(())
        };
        MODEL.download(&dir, &MODEL.hugging_face(), &mut progress).context("couldn't download the model")?;
    }
    Ok(MODEL.dir(&dir))
}
