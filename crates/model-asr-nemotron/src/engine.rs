use std::path::Path;
use std::sync::Arc;

use models::ModelFiles;

use crate::attention::Pass;
use crate::decoding::Decoder;
use crate::hints::HintGraph;
use crate::live::Live;
use crate::mel::Mel;
use crate::pace::Pace;
use crate::parts::Parts;
use crate::prompt::{LeftOut, Prompt};
use crate::vocab::Vocabulary;
use crate::windows::Steps;
use crate::{DoesntRunHere, Engine, EngineError, Hints, Language, Samples, Session, files};

/// 15 s, as Core ML's offline encoder was exported, which the ONNX encoder keeps to, so both cut a recording alike.
pub(crate) const LONGEST: Samples = Samples::from_secs(15);

/// Per-token log-probability boost awarded to hint matches during beam search, unless a test sets another with
/// [`Nemotron::with_hint_boost`]. *Unconfirmed.*
pub const HINT_BOOST: f32 = 2.0;

/// The files [`Nemotron::load`] loads, which this platform downloads: our export's Core ML encoder on Apple's systems,
/// and its ONNX encoder elsewhere.
pub const MODEL: ModelFiles =
    if cfg!(any(target_os = "macos", target_os = "ios")) { files::core_ml::MODEL } else { files::onnx::MODEL };

/// Set to `1` before starting threads. The C API can only turn telemetry off after the first event.
/// Microsoft's Windows DLL ignores the public 1DS switch. Its internal test switch skips registering
/// the telemetry provider with Windows. Check both switches on every upgrade.
pub const ONNX_TELEMETRY_OPT_OUT: &str = if cfg!(windows) { "ORT_RUNNING_UNIT_TESTS" } else { "ORT_DISABLE_TELEMETRY" };

/// The oldest macOS that runs the model, since Core ML loads a function of a model by name from macOS 15 on.
pub const OLDEST_MACOS: u8 = 15;

#[cfg(target_os = "macos")]
pub fn runs_here() -> Result<(), DoesntRunHere> {
    if models::macos_is_at_least(OLDEST_MACOS) { Ok(()) } else { Err(DoesntRunHere::OlderMacos) }
}

/// One where iOS lets the app use the memory it needs. Every iOS the app runs on, 18 or later, loads a function of a
/// model by name.
#[cfg(target_os = "ios")]
pub fn runs_here() -> Result<(), DoesntRunHere> {
    if crate::memory::has_room_for_the_model() { Ok(()) } else { Err(DoesntRunHere::TooLittleMemory) }
}

/// One where ONNX Runtime, beside the executable, loads. The first call loads it, for every session after, which takes
/// long enough that a thread that draws shouldn't wait for it.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn runs_here() -> Result<(), DoesntRunHere> {
    let runtime = crate::Runtime::beside_the_executable().map_err(|e| DoesntRunHere::NoRuntime(e.0))?;
    runs_with(&runtime)
}

/// Tells a library that isn't there from one that won't load, since only the second can need something else installed.
#[cfg(any(not(any(target_os = "macos", target_os = "ios")), all(test, feature = "testing")))]
fn runs_with(runtime: &crate::Runtime) -> Result<(), DoesntRunHere> {
    let library = runtime.library();
    if !library.is_file() {
        return Err(DoesntRunHere::NoRuntime(format!("{} isn't there", library.display())));
    }
    runtime.environment().map(|_| ()).map_err(|e| DoesntRunHere::RuntimeDidntLoad(e.0))
}

/// NVIDIA's nemotron-labs-unified-asr-0.6b. Live text comes from the encoder hearing a live window at a time, 0.4 s or
/// so after each word is said with Core ML's window, and each piece's final text from the encoder hearing it whole.
pub struct Nemotron {
    pub(crate) parts: Parts,
    pub(crate) mel: Mel,
    pub(crate) vocabulary: Vocabulary,
    /// The pieces a recording isn't heard as, for each alphabet it can be heard in.
    pub(crate) left_out: LeftOut,
    pub(crate) pace: Pace,
    hint_boost: f32,
}

impl Nemotron {
    /// The export in `dir`, with its Core ML encoder. The first load after the files are downloaded has Core ML
    /// compile the encoder's functions, which takes seconds and a lot of memory. Core ML keeps what it compiled, so
    /// later loads take a fraction of a second, until it compiles them again.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub fn load(dir: &Path) -> Result<Self, EngineError> {
        Ok(Self::with(Parts::core_ml(dir)?, Vocabulary::read(&dir.join(files::VOCABULARY.path))?))
    }

    /// The ONNX export, in `dir`, run by the ONNX Runtime beside the executable, as a shipped app has it, with the
    /// Mac's live window, or a wider one once this machine is found too slow for it.
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    pub fn load(dir: &Path) -> Result<Self, EngineError> {
        let runtime = crate::Runtime::beside_the_executable()?;
        let engine = Self::load_onnx(dir, crate::Precision::DOWNLOADED, &runtime, crate::Window::CORE_ML)?;
        Ok(engine.widening_to(crate::Window::WIDER))
    }

    /// The ONNX export, in `dir`, with its encoder at `precision`, run by `runtime`, with `window` for its live text.
    /// Apple's systems load it only for tests and the speech eval, so it can be set against Core ML's on the same
    /// recordings.
    #[cfg(any(not(any(target_os = "macos", target_os = "ios")), feature = "testing"))]
    pub fn load_onnx(
        dir: &Path,
        precision: crate::Precision,
        runtime: &crate::Runtime,
        window: crate::Window,
    ) -> Result<Self, EngineError> {
        let (parts, vocabulary) = crate::onnx::load(dir, precision, runtime, window)?;
        Ok(Self::with(parts, vocabulary))
    }

    #[cfg(test)]
    pub(crate) fn standing_in(parts: Parts, vocabulary: Vocabulary) -> Self {
        Self::with(parts, vocabulary)
    }

    fn with(parts: Parts, vocabulary: Vocabulary) -> Self {
        let left_out = LeftOut::new(&vocabulary);
        let pace = Pace::fixed(parts.encoders.window());
        Self { parts, mel: Mel::new(), vocabulary, left_out, pace, hint_boost: HINT_BOOST }
    }

    /// Hears with `wider` once its window is found too slow, as `crate::pace` says.
    #[cfg(any(not(any(target_os = "macos", target_os = "ios")), test))]
    pub(crate) fn widening_to(self, wider: crate::Window) -> Self {
        Self { pace: Pace::widening(self.pace.window(), wider), ..self }
    }

    /// Gives hint words `boost` in place of the usual one, so the speech eval can compare boosts.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn with_hint_boost(self, boost: f32) -> Self {
        Self { hint_boost: boost, ..self }
    }

    /// Remembers each recording's encoding, so one heard again, as the speech eval hears each with several sets of hint
    /// words, is encoded once. Its text is the same, since the encoders never see the hints.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn remembering_encodings(self) -> Self {
        use crate::remembering::Remembering;
        let Parts { encoders, transducer } = self.parts;
        let encoders = encoders.wrapped(|part| Box::new(Remembering::new(part)));
        Self { parts: Parts { encoders, transducer }, ..self }
    }

    pub(crate) fn hint_graph(&self, hints: &Hints) -> HintGraph {
        HintGraph::new(self.vocabulary.pieces(), hints, self.hint_boost)
    }
}

impl Engine for Nemotron {
    fn longest_piece(&self) -> Samples {
        LONGEST
    }

    fn session(&self, hints: &Hints, language: Language) -> Session<'_> {
        let prompt = Prompt::of(language);
        let graph = Arc::new(self.hint_graph(hints));
        let live = Box::new(Live::new(self, graph.clone(), prompt));
        // The live window and its timings belong to the listening thread. Both passes use the same weights.
        let Self { parts, mel, vocabulary, left_out, .. } = self;
        let finalizer = Box::new(move |piece: &[f32]| {
            if piece.is_empty() {
                return Ok(String::new());
            }
            if piece.len() > LONGEST.0 {
                return Err(EngineError(format!("a piece of {} samples is longer than {}", piece.len(), LONGEST.0)));
            }
            let encoded = parts.encoders.encode(mel, Pass::Whole, prompt, piece, Steps(0))?;
            let tokens = Decoder::new(left_out.of(prompt)).decode_all(
                &*parts.transducer,
                &graph,
                &encoded,
                Steps(0)..encoded.made_out(),
            )?;
            Ok(vocabulary.join(tokens.into_iter().map(|token| token.id)).trim().to_string())
        });
        Session { live, finalizer }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::Nemotron;
    use crate::stand_in::{self, ScriptedTransducer};
    use crate::transducer::BLANK;
    use crate::vocab::Vocabulary;
    use crate::{Engine as _, Hints, Language, Samples, Window};

    fn whole(engine: &Nemotron, audio: &[f32], hints: &Hints, language: Language) -> String {
        (engine.session(hints, language).finalizer)(audio).unwrap()
    }

    #[test]
    fn short_piece_is_padded_to_the_offline_window_and_decoded_over_its_own_audio_steps() {
        let vocabulary = Vocabulary::parse(
            r#"{"0": "<unk>", "1": "▁cat", "2": "▁bat", "3": "▁ca", "4": "▁c", "5": "▁", "6": "c", "7": "a", "8": "t"}"#,
        )
        .unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let transducer = ScriptedTransducer(move |_, history: &[usize]| {
            counted.fetch_add(1, Ordering::Relaxed);
            if history.is_empty() { vec![(2, 4.0), (1, 3.0), (BLANK, -5.0)] } else { vec![(BLANK, 10.0)] }
        });
        let engine = Nemotron::standing_in(stand_in::parts_with_transducer(transducer), vocabulary);
        let one_second = vec![0.0; Samples::from_secs(1).0];

        assert_eq!(whole(&engine, &one_second, &Hints::default(), Language::Auto), "bat");
        assert_eq!(whole(&engine, &one_second, &Hints::new(["cat"]), Language::Auto), "cat");
        assert!(calls.load(Ordering::Relaxed) < 100, "only the 1 s audio steps are decoded, not the 14 s of padding");
    }

    #[test]
    fn a_boost_of_nothing_leaves_the_hints_unheard() {
        let vocabulary = || {
            Vocabulary::parse(
                r#"{"0": "<unk>", "1": "▁cat", "2": "▁bat", "3": "▁ca", "4": "▁c", "5": "▁", "6": "c", "7": "a", "8": "t"}"#,
            )
            .unwrap()
        };
        let transducer = || {
            ScriptedTransducer(|_, history: &[usize]| {
                if history.is_empty() { vec![(2, 4.0), (1, 3.0), (BLANK, -5.0)] } else { vec![(BLANK, 10.0)] }
            })
        };
        let engine = |boost: Option<f32>| {
            let engine = Nemotron::standing_in(stand_in::parts_with_transducer(transducer()), vocabulary());
            match boost {
                Some(boost) => engine.with_hint_boost(boost),
                None => engine,
            }
        };
        let one_second = vec![0.0; Samples::from_secs(1).0];
        let heard = |boost| whole(&engine(boost), &one_second, &Hints::new(["cat"]), Language::Auto);

        assert_eq!(heard(None), "cat");
        assert_eq!(heard(Some(0.0)), "bat");
    }

    fn heard(engine: &Nemotron, audio: &[f32], hints: &Hints) -> (String, String) {
        let mut session = engine.session(hints, Language::Auto);
        let listening = &mut session.live;
        let mut live: Vec<_> = audio.chunks(160).flat_map(|buffer| listening.hear(buffer).unwrap()).collect();
        live.extend(listening.finish().unwrap());
        let live = live.into_iter().map(|heard| heard.text).collect();
        (live, (session.finalizer)(audio).unwrap())
    }

    #[test]
    fn an_engine_remembering_its_encodings_encodes_a_recording_heard_again_once_and_hears_it_the_same() {
        let vocabulary = || Vocabulary::parse(r#"{"0": "<unk>", "1": "▁cat", "2": "▁bat"}"#).unwrap();
        let transducer = || {
            ScriptedTransducer(|step, history: &[usize]| {
                if history.len() < step / 4 { vec![(2, 4.0), (1, 3.0), (BLANK, -5.0)] } else { vec![(BLANK, 10.0)] }
            })
        };
        // A tone that rises, so no two windows of it are the same.
        let audio: Vec<f32> =
            (0..Samples::from_secs(4).0).map(|i| (stand_in::real(i * i) * 1e-7).sin() * 0.1).collect();
        let (parts, encoded) = stand_in::parts_noting_prompts(transducer());
        let remembering = Nemotron::standing_in(parts, vocabulary()).remembering_encodings();
        let plain = Nemotron::standing_in(stand_in::parts_with_transducer(transducer()), vocabulary());

        let first = heard(&remembering, &audio, &Hints::default());
        let calls = encoded.lock().len();
        let again = heard(&remembering, &audio, &Hints::new(["cat"]));

        assert!(calls > 20, "{calls} calls, so the windows weren't all the same");
        assert_eq!(encoded.lock().len(), calls, "heard again, neither encoder is called");
        assert_eq!(first, heard(&plain, &audio, &Hints::default()));
        assert_eq!(again, heard(&plain, &audio, &Hints::new(["cat"])));
    }

    #[test]
    fn each_encoder_is_told_the_recordings_language_and_hears_nothing_in_another_alphabet() {
        let vocabulary = Vocabulary::parse(r#"{"0": "<unk>", "1": "▁Та", "2": "▁Too"}"#).unwrap();
        // The Cyrillic piece sounds likeliest, by more than the acoustic beam, and silence is likelier than neither.
        let transducer = ScriptedTransducer(|_, history: &[usize]| {
            if history.is_empty() { vec![(1, 5.0), (2, -6.0), (BLANK, -8.0)] } else { vec![(BLANK, 10.0)] }
        });
        let (parts, prompts) = stand_in::parts_noting_prompts(transducer);
        let engine = Nemotron::standing_in(parts, vocabulary);
        let one_second = vec![0.0; Samples::from_secs(1).0];
        let whole = |language| whole(&engine, &one_second, &Hints::default(), language);
        let live = |language| {
            let mut listening = engine.session(&Hints::default(), language).live;
            let mut heard = listening.hear(&one_second).unwrap();
            heard.extend(listening.finish().unwrap());
            heard.into_iter().map(|heard| heard.text).collect::<String>().trim().to_string()
        };

        assert_eq!(whole(Language::English), "Too");
        assert_eq!(whole(Language::Auto), "Та");
        assert_eq!(live(Language::English), "Too");
        assert_eq!(live(Language::Russian), "Та");
        let mut given = prompts.lock().clone();
        given.dedup();
        assert_eq!(given, [("offline", 0), ("offline", 127), ("live", 0), ("live", 11)]);
    }

    #[test]
    fn an_encoder_told_its_window_hears_any_window_and_a_whole_piece_without_padding() {
        let vocabulary = Vocabulary::parse(r#"{"0": "<unk>", "1": "▁a"}"#).unwrap();
        let silent = ScriptedTransducer(|_, _: &[usize]| vec![(BLANK, 10.0)]);
        let (parts, masked) = stand_in::windowed_parts(silent, Window::new(9, 3, 2).unwrap());
        let engine = Nemotron::standing_in(parts, vocabulary);
        let one_second = vec![0.0; Samples::from_secs(1).0];

        let mut session = engine.session(&Hints::default(), Language::Auto);
        (session.finalizer)(&one_second).unwrap();
        let mut listening = session.live;
        listening.hear(&one_second).unwrap();
        listening.finish().unwrap();

        // A frame for each 10 ms and one more, and a step for each 8 frames. The live windows hold the first 5 steps,
        // then 3 more each, then the last half step.
        let frames = |steps_audio: usize| steps_audio * 8 + 1;
        let windows: Vec<usize> = [5, 8, 11].into_iter().map(frames).chain([101]).collect();
        let whole_then_live: Vec<(usize, usize)> =
            [101].into_iter().chain(windows).map(|frames| (frames, frames.div_ceil(8))).collect();
        assert_eq!(*masked.lock(), whole_then_live);
    }

    /// Without loading anything, which a process does once.
    #[cfg(any(not(any(target_os = "macos", target_os = "ios")), feature = "testing"))]
    #[test]
    fn a_runtime_that_isnt_there_is_said_to_be_missing_rather_than_not_loading() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = crate::Runtime::in_dir(dir.path().to_path_buf());

        let found = super::runs_with(&runtime);

        let missing = format!("{} isn't there", runtime.library().display());
        assert_eq!(found, Err(crate::DoesntRunHere::NoRuntime(missing)));
    }
}
