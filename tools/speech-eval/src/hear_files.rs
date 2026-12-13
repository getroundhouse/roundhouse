use std::path::PathBuf;

use anyhow::{Context as _, ensure};
use dictation::{Hints, Language};

use crate::audio::decode;
use crate::hearing::Hearer;
use crate::model::Model;

/// As the microphone gives it.
const BUFFER: usize = dictation::Samples::from_millis(10).0;

pub(crate) fn hear(
    files: &[PathBuf],
    hints: Vec<String>,
    language: Option<&str>,
    engine_only: bool,
    model: &Model,
) -> anyhow::Result<()> {
    let language = match language {
        Some(code) => Language::from_code(code).with_context(|| format!("no language has the code {code:?}"))?,
        None => Language::default(),
    };
    let hints = Hints::new(hints);
    let read = |file: &PathBuf| {
        std::fs::read(file)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| decode(&bytes))
            .with_context(|| format!("couldn't read {}", file.display()))
    };
    if engine_only {
        let engine = model.engine(None)?;
        for file in files {
            let audio = read(file)?;
            ensure!(audio.len() <= engine.longest_piece().0, "{} is longer than the 15 s heard whole", file.display());
            let dictation::Session { live: mut listening, mut finalizer } = engine.session(&hints, language);
            let mut live = String::new();
            for buffer in audio.chunks(BUFFER) {
                live.extend(listening.hear(buffer)?.into_iter().map(|heard| heard.text));
            }
            live.extend(listening.finish()?.into_iter().map(|heard| heard.text));
            let whole = finalizer(&audio)?;
            println!("{}", serde_json::json!({ "file": file, "live": live.trim(), "final": whole }));
        }
        return Ok(());
    }
    let model = model.clone();
    let hearer = Hearer::start(move || model.engine(None))?;
    hearer.prepare()?;
    for file in files {
        let written = hearer.hear(&read(file)?, hints.clone(), language)?;
        println!("{}", serde_json::json!({ "file": file, "live": written.live, "final": written.final_text }));
    }
    Ok(())
}
