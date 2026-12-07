use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use model_asr_nemotron::{Precision, Window};

use crate::clip::Set;

pub(crate) const BASELINE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/baseline.json");

#[derive(Parser)]
#[command(about = "Scores dictation's model on real recordings, and times it, by hand")]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Hears the sets' clips under each condition, into a run's folder, going on from where a run in it stopped.
    Run {
        /// The run's folder, outside the repository.
        #[arg(long)]
        out: PathBuf,
        /// The sets to hear; every set unless given.
        #[arg(long = "set", value_enum)]
        sets: Vec<Set>,
        /// How many clips of each set to hear, spread through it, rather than each set's own number: 300 of
        /// Tech-Sentences, 100 of `LibriSpeech`, and all of the sound-alikes.
        #[arg(long, conflicts_with = "all")]
        clips: Option<usize>,
        /// Hears every clip of each set, which takes an hour and a half.
        #[arg(long)]
        all: bool,
        /// The hint boost, rather than the app's.
        #[arg(long)]
        boost: Option<f32>,
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Hears WAV or FLAC files, and prints what was written of each, live and final, as a JSON line.
    Hear {
        files: Vec<PathBuf>,
        /// A word to bias it toward, as a field would hint it.
        #[arg(long = "hint")]
        hints: Vec<String>,
        /// The language's code, such as `en`, rather than leaving the model to tell.
        #[arg(long)]
        language: Option<String>,
        /// Hears each file with the engine alone, live and then whole, rather than through dictation, which cuts a
        /// recording at its pauses, so a problem can be put down to one or the other. A file is then no longer than
        /// 15 s.
        #[arg(long)]
        engine_only: bool,
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Times dictation's engine as the app runs it, hearing Tech-Sentences' clips: loading it, a live window, encoded
    /// and decoded, and the offline pass of a 15 s piece. It prints them, with the process's peak memory after each, as
    /// a JSON line.
    Time {
        /// The live window, as its steps of 80 ms before, new and after, such as 70/7/7. The steps before are a whole
        /// number of the new ones. Core ML's export hears only 70/2/5.
        #[arg(long, default_value_t = Window::CORE_ML)]
        window: Window,
        /// The ONNX encoder's precision, from the export's folder: int8, as the app downloads, fp16 or fp32.
        #[arg(long)]
        precision: Option<Precision>,
        /// How many of the CPU's threads ONNX Runtime runs the encoder on, rather than as many as it chooses.
        #[arg(long)]
        threads: Option<NonZeroUsize>,
        /// How many live windows and offline passes it times.
        #[arg(long, default_value = "30")]
        runs: NonZeroUsize,
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Sets a run against the baseline, in Markdown for a pull request.
    Compare {
        run: PathBuf,
        #[arg(long, default_value = BASELINE)]
        baseline: PathBuf,
    },
    /// Hears dictations someone chose to keep, and sets what's written of them against what was. Nothing from it goes in
    /// the repository.
    Kept {
        #[command(subcommand)]
        command: KeptCommand,
    },
    /// Makes a run the baseline.
    Accept {
        run: PathBuf,
        #[arg(long, default_value = BASELINE)]
        baseline: PathBuf,
    },
}

#[derive(Subcommand)]
pub(crate) enum KeptCommand {
    /// Hears each recording in a folder with the hint words, boost and language it was heard with, or with those
    /// given here, into a run's folder, going on from where a run in it stopped.
    Hear {
        /// The folder the app keeps recordings in, `recordings` in its data directory.
        recordings: PathBuf,
        /// The run's folder, outside the repository.
        #[arg(long)]
        out: PathBuf,
        /// The hint boost, rather than the one each was heard with.
        #[arg(long)]
        boost: Option<f32>,
        /// Hears each with no hint words.
        #[arg(long)]
        no_hints: bool,
        /// The hub's database, `hub.db` in its data directory, to hear each with the words today's picker gives it,
        /// rather than those it was heard with. It's only read, and its copy goes once the words are picked.
        #[arg(long, value_name = "HUB_DB", conflicts_with = "no_hints")]
        todays_words: Option<PathBuf>,
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Lists the recordings a run wrote differently from another run, or from what the app wrote as they were dictated.
    Compare { run: PathBuf, other: Option<PathBuf> },
    /// Sets what was sent against the recordings it came from, and lists those whose text was changed or left out.
    Sent {
        /// The folder the app keeps recordings in.
        recordings: PathBuf,
    },
}

/// Where the model and the datasets are.
#[derive(clap::Args)]
pub(crate) struct ModelArgs {
    /// What runs the model's encoder. `onnx` takes the ONNX export's folder as `--model`, and ONNX Runtime's library
    /// from the folder in `ROUNDHOUSE_ONNXRUNTIME`.
    #[arg(long, value_enum, default_value_t = EngineKind::CoreMl)]
    pub(crate) engine: EngineKind,
    /// An export's folder, as `tools/nemotron-export` writes it or the app keeps it, rather than downloading the pinned
    /// revision into the cache.
    #[arg(long)]
    pub(crate) model: Option<PathBuf>,
    /// The cache, rather than `roundhouse-speech-eval` in the user's caches, such as `~/Library/Caches` on a Mac.
    #[arg(long)]
    pub(crate) cache: Option<PathBuf>,
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EngineKind {
    /// Core ML's export, as the Mac app runs it.
    #[value(name = "coreml")]
    CoreMl,
    /// The ONNX export, run by ONNX Runtime on the CPU, as Windows and Linux will.
    Onnx,
}
