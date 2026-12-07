//! Times dictation's engine as the app runs it, for the numbers that say which live window a machine keeps up with:
//! loading it, a live window, and the offline pass of a whole piece. It hears Tech-Sentences' clips one after
//! another, with the first's hint words among others, as a field gives them, since the decoder's work depends on what's
//! said and hinted.

use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use anyhow::ensure;
use dictation::{Engine, Heard, Hints, Language, Samples};
use model_asr_nemotron::Window;
use serde::Serialize;

use crate::cache::Cache;
use crate::clip::{Clip, Condition, Set};
use crate::hear_all::clip_audio;
use crate::model::{Encoder, Model};
use crate::peak_memory;

pub(crate) fn time(model: &Model, encoder: Encoder, runs: NonZeroUsize, cache: Cache) -> anyhow::Result<()> {
    eprintln!("loading the model");
    let started = Instant::now();
    let engine = model.load(encoder)?;
    let load = started.elapsed();
    let loaded = peak_memory::bytes()?;
    let window = encoder.window;
    let clips = crate::sets::clips(Set::TechSentences, None, &[], &cache)?;
    let long = heard(window, runs, engine.longest_piece());
    let recording = recording(&clips, long, &|clip| clip_audio(&cache, clip))?;
    // Only the clips were needed from it, so another run can have it.
    drop(cache);
    let timings = timings(&engine, window, runs, &recording)?;
    let report = Report {
        engine: model.described(encoder),
        load_ms: round(ms(load)),
        stride_ms: audio_ms(window.stride()),
        live_window_ms: Spread::of(&timings.live),
        piece_ms: audio_ms(engine.longest_piece()),
        first_offline_ms: round(ms(timings.first_offline)),
        offline_ms: Spread::of(&timings.offline),
        peak_memory_mb: PeakMemory {
            loaded: loaded / 1_000_000,
            live: timings.peak_after_live / 1_000_000,
            offline: timings.peak_after_offline / 1_000_000,
        },
        words: timings.words,
        clips: recording.clips,
    };
    println!("{}", serde_json::to_string(&report)?);
    Ok(())
}

/// In the order a person reads it.
#[derive(Serialize)]
struct Report {
    engine: serde_json::Value,
    load_ms: f64,
    /// How long each live window has, for the engine to keep up.
    stride_ms: usize,
    live_window_ms: Spread,
    piece_ms: usize,
    first_offline_ms: f64,
    offline_ms: Spread,
    peak_memory_mb: PeakMemory,
    words: Words,
    clips: Vec<String>,
}

/// The most the process has held, by the end of each part.
#[derive(Serialize)]
struct PeakMemory {
    loaded: u64,
    live: u64,
    offline: u64,
}

/// Clips heard one after another, at the model's rate.
pub(crate) struct Recording {
    pub(crate) audio: Vec<f32>,
    pub(crate) hints: Hints,
    /// Each clip's set and ID.
    pub(crate) clips: Vec<String>,
}

/// As many of `clips` as make it at least `long`, in their order, with the first's hint words among others.
pub(crate) fn recording(
    clips: &[Clip],
    long: Samples,
    audio_of: &dyn Fn(&Clip) -> anyhow::Result<Vec<f32>>,
) -> anyhow::Result<Recording> {
    let (mut audio, mut taken) = (Vec::new(), Vec::new());
    for clip in clips {
        if audio.len() >= long.0 {
            break;
        }
        audio.extend(audio_of(clip)?);
        taken.push(clip.key());
    }
    ensure!(audio.len() >= long.0, "the clips aren't {} s long together", long.0 / Samples::SECOND.0);
    let hints = Hints::new(clips.first().map_or_else(Vec::new, |clip| clip.hint_words(Condition::AmongOthers)));
    Ok(Recording { audio, hints, clips: taken })
}

pub(crate) struct Timings {
    /// Each live window once the windows are whole, encoded and decoded.
    pub(crate) live: Vec<Duration>,
    /// The first offline pass, which a runtime can take longer over, as Core ML does, so it's left out of `offline`.
    pub(crate) first_offline: Duration,
    pub(crate) offline: Vec<Duration>,
    pub(crate) peak_after_live: u64,
    pub(crate) peak_after_offline: u64,
    pub(crate) words: Words,
}

/// How many words were heard live, and in the offline pass, so a run that heard nothing shows.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub(crate) struct Words {
    pub(crate) live: usize,
    pub(crate) offline: usize,
}

/// How long a recording [`timings`] hears: a whole window and a stride for each live window it times, or the longest
/// piece the engine takes, whichever is longer.
pub(crate) fn heard(window: Window, runs: NonZeroUsize, longest: Samples) -> Samples {
    let live = window.audio().0 + window.stride().0 * runs.get();
    Samples(live.max(longest.0))
}

/// Hears the recording live until the windows are whole, then times `runs` live windows, each one stride heard, then
/// `runs` offline passes of its first piece as long as the engine takes. The recording is as long as [`heard`] says.
pub(crate) fn timings(
    engine: &dyn Engine,
    window: Window,
    runs: NonZeroUsize,
    recording: &Recording,
) -> anyhow::Result<Timings> {
    let (hints, language) = (&recording.hints, Language::default());
    eprintln!("timing {runs} live windows of {window}");
    let mut listening = engine.listen(hints, language);
    let (whole, rest) = recording.audio.split_at(window.audio().0);
    let mut live_words = count(&listening.hear(whole)?);
    let mut live = Vec::new();
    for stride in rest.chunks_exact(window.stride().0).take(runs.get()) {
        let started = Instant::now();
        let heard = listening.hear(stride)?;
        live.push(started.elapsed());
        live_words += count(&heard);
    }
    drop(listening);
    let peak_after_live = peak_memory::bytes()?;

    eprintln!("timing {runs} offline passes");
    let piece = &recording.audio[..engine.longest_piece().0];
    let started = Instant::now();
    let offline_words = engine.transcribe(piece, hints, language)?.split_whitespace().count();
    let first_offline = started.elapsed();
    let mut offline = Vec::new();
    for _ in 0..runs.get() {
        let started = Instant::now();
        engine.transcribe(piece, hints, language)?;
        offline.push(started.elapsed());
    }
    let peak_after_offline = peak_memory::bytes()?;
    let words = Words { live: live_words, offline: offline_words };
    Ok(Timings { live, first_offline, offline, peak_after_live, peak_after_offline, words })
}

/// The times at the 10th, 50th and 90th percentiles, in milliseconds, each the nearest at or below its place.
#[derive(Serialize, Debug, PartialEq)]
pub(crate) struct Spread {
    pub(crate) p10: f64,
    pub(crate) median: f64,
    pub(crate) p90: f64,
}

impl Spread {
    /// Of at least one time.
    pub(crate) fn of(times: &[Duration]) -> Self {
        let mut sorted: Vec<f64> = times.iter().copied().map(ms).collect();
        sorted.sort_by(f64::total_cmp);
        let at = |percent: usize| round(sorted[(sorted.len() - 1) * percent / 100]);
        Self { p10: at(10), median: at(50), p90: at(90) }
    }
}

/// The words heard: those that start with a space.
fn count(heard: &[Heard]) -> usize {
    heard.iter().filter(|heard| heard.text.starts_with(' ')).count()
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn audio_ms(samples: Samples) -> usize {
    samples.0 * 1000 / Samples::SECOND.0
}

/// To a tenth.
fn round(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}
