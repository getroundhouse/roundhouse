//! The engine, loaded: its parts, the features its encoders take, and its vocabulary.

use std::path::Path;

use super::decoding::{Decoder, Encoded};
use super::language::{LeftOut, Prompt};
use super::live::Live;
use super::mel::{MELS, Mel};
use super::parts::{Input, Part, Parts, Tensor};
use super::vocab::Vocabulary;
use super::windows::Steps;
use crate::hints::HintGraph;
use crate::{Engine, EngineError, Hints, Language, Listening, Samples};

/// Where the vocabulary is, in the directory the engine loads from.
pub(super) const VOCABULARY: &str = "coreml/vocab.json";

/// The longest piece the offline encoder takes: 15 s, as it was exported.
pub(super) const LONGEST: Samples = Samples::from_secs(15);

/// Per-token log-probability boost awarded to hint matches during beam search, unless a test sets another with
/// [`Nemotron::with_hint_boost`]. *Unconfirmed.*
pub const HINT_BOOST: f32 = 2.0;

/// The oldest macOS that runs the model, since the export is Core ML's specification 8.
pub const OLDEST_MACOS: u8 = 14;

/// Whether this computer can run the model: a Mac with [`OLDEST_MACOS`] or later.
#[cfg(target_os = "macos")]
pub fn runs_here() -> bool {
    use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};
    let oldest = NSOperatingSystemVersion { majorVersion: OLDEST_MACOS.into(), minorVersion: 0, patchVersion: 0 };
    NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(oldest)
}

/// Whether this iPhone or iPad can run the model: one where iOS lets the app use the memory it needs. Every iOS the app
/// runs on, 17 or later, takes Core ML's specification 8.
#[cfg(target_os = "ios")]
pub fn runs_here() -> bool {
    super::memory::has_room_for_the_model()
}

/// Whether this computer can run the model: only a Mac, an iPhone or an iPad can.
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn runs_here() -> bool {
    false
}

/// NVIDIA's nemotron-labs-unified-asr-0.6b: encoders on Core ML, and beam-search RNN-T decoding with hint words in
/// Rust. Live text comes from its live encoder, 0.4 s or so after each word is said, and each piece's final text from
/// its offline encoder, which hears the piece whole.
pub struct Nemotron {
    pub(super) parts: Parts,
    mel: Mel,
    pub(super) vocabulary: Vocabulary,
    /// The pieces a recording isn't heard as, for each alphabet it can be heard in.
    pub(super) left_out: LeftOut,
    hint_boost: f32,
}

impl Nemotron {
    /// The engine, from its files in `dir`, as [`super::MODEL`] lists them. The first load after the files are
    /// downloaded has Core ML compile the encoders for the Neural Engine, which takes tens of seconds, and a lot of
    /// memory while it does. Core ML keeps what it compiled, so later loads take a fraction of a second, until it
    /// compiles them again.
    pub fn load(dir: &Path) -> Result<Self, EngineError> {
        Ok(Self::with(Parts::load(dir)?, Vocabulary::read(&dir.join(VOCABULARY))?))
    }

    /// The engine, with stand-ins for its parts.
    #[cfg(test)]
    pub(super) fn standing_in(parts: Parts, vocabulary: Vocabulary) -> Self {
        Self::with(parts, vocabulary)
    }

    fn with(parts: Parts, vocabulary: Vocabulary) -> Self {
        let left_out = LeftOut::new(&vocabulary);
        Self { parts, mel: Mel::new(), vocabulary, left_out, hint_boost: HINT_BOOST }
    }

    /// The engine, boosting each token of a hint match by `boost` rather than the boost the app uses, so the speech
    /// eval can compare boosts.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn with_hint_boost(self, boost: f32) -> Self {
        Self { hint_boost: boost, ..self }
    }

    /// The engine, with each encoder remembering what it made of its latest inputs, so a recording heard again, as
    /// the speech eval hears each with several sets of hint words, is encoded once. Its text is the same, since the
    /// encoders never see the hints.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn remembering_encodings(self) -> Self {
        use super::remembering::Remembering;
        let Parts { live, offline, transducer } = self.parts;
        let parts =
            Parts { live: Box::new(Remembering::new(live)), offline: Box::new(Remembering::new(offline)), transducer };
        Self { parts, ..self }
    }

    pub(super) fn hint_graph(&self, hints: &Hints) -> HintGraph {
        HintGraph::new(self.vocabulary.pieces(), hints, self.hint_boost)
    }

    /// What `encoder`, given `prompt`, makes out of `padded`, a window that starts at `first` in the recording, whose
    /// first `audio` is audio and the rest padding.
    pub(super) fn encode(
        &self,
        encoder: &dyn Part,
        prompt: &Prompt,
        padded: &[f32],
        audio: Samples,
        first: Steps,
    ) -> Result<Encoded, EngineError> {
        let features = self.mel.features(padded, audio);
        let audio_frames = i32::try_from(features.audio_frames).map_err(|_| EngineError("too long".to_string()))?;
        let inputs = [
            Input::Floats { name: "mel", values: &features.values, shape: &[1, MELS, features.frames] },
            Input::Ints { name: "mel_length", values: &[audio_frames], shape: &[1] },
            Input::Ints { name: "prompt_id", values: &[prompt.number], shape: &[1] },
        ];
        let outputs = encoder.run(&inputs, &["encoder", "encoder_length"])?;
        let [made_out, length] =
            <[Tensor; 2]>::try_from(outputs).map_err(|_| EngineError("an encoder didn't give both outputs".into()))?;
        Encoded::new(made_out, &length, first)
    }
}

impl Engine for Nemotron {
    fn longest_piece(&self) -> Samples {
        LONGEST
    }

    fn listen(&self, hints: &Hints, language: Language) -> Box<dyn Listening + '_> {
        Box::new(Live::new(self, hints, Prompt::of(language)))
    }

    fn transcribe(&self, piece: &[f32], hints: &Hints, language: Language) -> Result<String, EngineError> {
        if piece.is_empty() {
            return Ok(String::new());
        }
        if piece.len() > LONGEST.0 {
            return Err(EngineError(format!("a piece of {} samples is longer than {}", piece.len(), LONGEST.0)));
        }
        let mut padded = vec![0.0; LONGEST.0];
        padded[..piece.len()].copy_from_slice(piece);
        let prompt = Prompt::of(language);
        let encoded = self.encode(&*self.parts.offline, &prompt, &padded, Samples(piece.len()), Steps(0))?;
        let graph = self.hint_graph(hints);
        let tokens = Decoder::new(self.left_out.of(&prompt)).decode_all(
            &*self.parts.transducer,
            &graph,
            &encoded,
            Steps(0)..encoded.made_out(),
        )?;
        Ok(self.vocabulary.join(tokens.into_iter().map(|token| token.id)).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::Nemotron;
    use crate::nemotron::stand_in::{self, ScriptedTransducer};
    use crate::nemotron::transducer::BLANK;
    use crate::nemotron::vocab::Vocabulary;
    use crate::{Engine as _, Hints, Language, Samples};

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

        assert_eq!(engine.transcribe(&one_second, &Hints::default(), Language::Auto).unwrap(), "bat");
        assert_eq!(engine.transcribe(&one_second, &Hints::new(["cat"]), Language::Auto).unwrap(), "cat");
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
        let heard = |boost| engine(boost).transcribe(&one_second, &Hints::new(["cat"]), Language::Auto).unwrap();

        assert_eq!(heard(None), "cat");
        assert_eq!(heard(Some(0.0)), "bat");
    }

    /// Live and whole, as the speech eval hears a recording under each set of hint words.
    fn heard(engine: &Nemotron, audio: &[f32], hints: &Hints) -> (String, String) {
        let mut listening = engine.listen(hints, Language::Auto);
        let mut live: Vec<_> = audio.chunks(160).flat_map(|buffer| listening.hear(buffer).unwrap()).collect();
        live.extend(listening.finish().unwrap());
        let live = live.into_iter().map(|heard| heard.text).collect();
        (live, engine.transcribe(audio, hints, Language::Auto).unwrap())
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
        let whole = |language| engine.transcribe(&one_second, &Hints::default(), language).unwrap();
        let live = |language| {
            let mut listening = engine.listen(&Hints::default(), language);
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
}
