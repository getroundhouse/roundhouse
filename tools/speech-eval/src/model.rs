use std::num::NonZeroUsize;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, ensure};
use dictation::{Engine, EngineError};
use model_asr_nemotron::{MODEL, Nemotron, Precision, Runtime, Window};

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
    pub(crate) fn engine(&self, boost: Option<f32>) -> Result<Box<dyn Engine>, EngineError> {
        // Each clip is heard under every condition in turn, so its audio is encoded once.
        let engine = self.load(Encoder::AS_IN_THE_APP)?.remembering_encodings();
        Ok(Box::new(match boost {
            Some(boost) => engine.with_hint_boost(boost),
            None => engine,
        }))
    }

    /// The engine alone, with its encoder run as `encoder` says. Core ML's export runs only as the app runs it.
    pub(crate) fn load(&self, encoder: Encoder) -> Result<Nemotron, EngineError> {
        match &self.onnx {
            None if encoder == Encoder::AS_IN_THE_APP => Nemotron::load(&self.files),
            None => Err(EngineError(
                "Core ML's export runs only as the app runs it: at 70/2/5, at its own precision, on what Core ML \
                 chooses"
                    .to_string(),
            )),
            Some(runtime) => {
                let runtime = encoder.threads.map_or_else(|| runtime.clone(), |n| runtime.clone().with_threads(n));
                Nemotron::load_onnx(&self.files, encoder.precision(), &runtime, encoder.window)
            }
        }
    }

    /// What a timing says it timed: the export, and how its encoder ran.
    pub(crate) fn described(&self, encoder: Encoder) -> serde_json::Value {
        let window = encoder.window.to_string();
        if self.onnx.is_none() {
            return serde_json::json!({ "export": "coreml", "model": self.stamp(), "window": window });
        }
        let threads: serde_json::Value =
            encoder.threads.map_or_else(|| "default".into(), |threads| threads.get().into());
        serde_json::json!({
            "export": "onnx",
            "model": self.stamp(),
            "precision": encoder.precision().to_string(),
            "threads": threads,
            "window": window,
        })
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

/// How the engine runs its encoder: the live window, and the ONNX export's precision and how many threads ONNX Runtime
/// runs it on, each the app's unless given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Encoder {
    pub(crate) window: Window,
    pub(crate) precision: Option<Precision>,
    pub(crate) threads: Option<NonZeroUsize>,
}

impl Encoder {
    pub(crate) const AS_IN_THE_APP: Self = Self { window: Window::CORE_ML, precision: None, threads: None };

    fn precision(self) -> Precision {
        self.precision.unwrap_or(Precision::DOWNLOADED)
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
