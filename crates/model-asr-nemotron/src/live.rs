use std::sync::{Arc, LazyLock};
use std::time::Instant;

use crate::attention::Pass;
use crate::decoding::{Decoder, Token};
use crate::engine::Nemotron;
use crate::hints::HintGraph;
use crate::prompt::Prompt;
use crate::vocab::Vocabulary;
use crate::windows::{Place, Windows};
use crate::{EngineError, Heard, Listening, Samples};

// A buffer can fill no window or several. Count the calls that actually ran inference.
static INFERENCE: LazyLock<opentelemetry::metrics::Histogram<f64>> = LazyLock::new(|| {
    opentelemetry::global::meter("model-asr-nemotron")
        .f64_histogram("dictation.inference.duration")
        .with_unit("ms")
        .build()
});

pub(crate) struct Live<'e> {
    engine: &'e Nemotron,
    prompt: Prompt,
    hints: Arc<HintGraph>,
    windows: Windows,
    decoder: Decoder<'e>,
    /// The audio from `kept_from` on, which windows to come can still need.
    audio: Vec<f32>,
    kept_from: Samples,
    heard: Samples,
}

impl<'e> Live<'e> {
    pub(crate) fn new(engine: &'e Nemotron, hints: Arc<HintGraph>, prompt: Prompt) -> Self {
        let (audio, kept_from, heard) = (Vec::new(), Samples(0), Samples(0));
        Self {
            engine,
            decoder: Decoder::new(engine.left_out.of(prompt)),
            prompt,
            hints,
            windows: Windows::new(engine.pace.window()),
            audio,
            kept_from,
            heard,
        }
    }

    fn run(&mut self, place: Place) -> Result<Vec<Heard>, EngineError> {
        let started = Instant::now();
        let window = self.windows.window();
        let from = (place.start.audio() - self.kept_from).0;
        let audio = &self.audio[from..from + place.audio().0];
        let pass = Pass::Live(window);
        let encoded = self.engine.parts.encoders.encode(&self.engine.mel, pass, self.prompt, audio, place.start)?;
        let steps = self.windows.decode(place, encoded.made_out());
        let tokens = self.decoder.decode_live(&*self.engine.parts.transducer, &self.hints, &encoded, steps)?;
        let took = started.elapsed();
        INFERENCE.record(took.as_secs_f64() * 1000.0, &[]);
        if let Some(wider) = self.engine.pace.timed(window, place.audio(), took) {
            self.windows.change_to(wider);
        }
        Ok(self.to_heard(tokens))
    }

    fn to_heard(&self, tokens: Vec<Token>) -> Vec<Heard> {
        let vocabulary = &self.engine.vocabulary;
        tokens
            .into_iter()
            .map(|token| (vocabulary.text(token.id), token.at))
            .filter(|(text, _)| !text.is_empty())
            .map(|(text, at)| Heard { text: Vocabulary::spaced(text), at: at.audio() })
            .collect()
    }

    fn let_go(&mut self) {
        let needed_from = self.windows.needed_from();
        if needed_from > self.kept_from {
            self.audio.drain(..(needed_from - self.kept_from).0);
            self.kept_from = needed_from;
        }
    }
}

impl Listening for Live<'_> {
    fn hear(&mut self, audio: &[f32]) -> Result<Vec<Heard>, EngineError> {
        self.audio.extend_from_slice(audio);
        self.heard = self.heard + Samples(audio.len());
        let mut heard = Vec::new();
        while let Some(place) = self.windows.next(self.heard) {
            heard.extend(self.run(place)?);
        }
        self.let_go();
        Ok(heard)
    }

    fn finish(&mut self) -> Result<Vec<Heard>, EngineError> {
        let mut heard = Vec::new();
        while let Some(place) = self.windows.next_at_the_end(self.heard) {
            heard.extend(self.run(place)?);
        }
        let rest = self.decoder.finish_live(&self.hints);
        heard.extend(self.to_heard(rest));
        Ok(heard)
    }

    fn heard_through(&self) -> Samples {
        let decoded = self.windows.decoded_through();
        self.decoder.pending_from().map_or(decoded, |at| at.audio().min(decoded))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Live;
    use crate::engine::Nemotron;
    use crate::mel::HOP;
    use crate::pace::TIMED;
    use crate::prompt::Prompt;
    use crate::stand_in::{self, ScriptedTransducer};
    use crate::transducer::BLANK;
    use crate::vocab::Vocabulary;
    use crate::windows::{Steps, Window};
    use crate::{Engine as _, Hints, Language, Listening as _, Samples};

    #[test]
    fn each_step_is_heard_once_in_order_where_it_is_and_audio_no_window_needs_is_let_go_of() {
        let vocabulary = Vocabulary::parse(r#"{"0": "<unk>", "1": "▁a"}"#).unwrap();
        let engine = Nemotron::standing_in(stand_in::never_done_parts(), vocabulary);
        let mut live = Live::new(&engine, engine.hint_graph(&Hints::default()).into(), Prompt::of(Language::Auto));
        let recording = Steps(89);

        let mut heard = Vec::new();
        for buffer in vec![0.0; recording.audio().0].chunks(160) {
            heard.extend(live.hear(buffer).unwrap());
            let kept = Samples(live.audio.len());
            assert!(kept < Window::CORE_ML.audio() + Steps(2).audio(), "kept {kept:?}");
        }
        heard.extend(live.finish().unwrap());

        let at: Vec<Samples> = heard.iter().map(|heard| heard.at).collect();
        let every_step: Vec<Samples> = (0..recording.0).flat_map(|step| [Steps(step).audio(); 10]).collect();
        assert_eq!(at, every_step);
        assert!(heard.iter().all(|heard| heard.text == " a"));
        assert_eq!(live.heard_through(), recording.audio());
    }

    /// What the speech eval times a live window by.
    #[test]
    fn once_a_whole_window_has_been_heard_each_stride_heard_runs_one_whole_window() {
        let window = Window::new(9, 3, 2).unwrap();
        let silent = ScriptedTransducer(|_, _: &[usize]| vec![(BLANK, 10.0)]);
        let (parts, masked) = stand_in::windowed_parts(silent, window);
        let engine = Nemotron::standing_in(parts, Vocabulary::parse(r#"{"0": "<unk>"}"#).unwrap());
        let mut listening = engine.session(&Hints::default(), Language::Auto).live;
        listening.hear(&vec![0.0; window.audio().0]).unwrap();
        let before = masked.lock().len();

        let ran: Vec<usize> = (0..4)
            .map(|_| {
                listening.hear(&vec![0.0; window.stride().0]).unwrap();
                masked.lock().len()
            })
            .collect();

        assert_eq!(ran, [before + 1, before + 2, before + 3, before + 4], "one window for each stride");
        let frames: Vec<usize> = masked.lock()[before..].iter().map(|&(frames, _)| frames).collect();
        assert_eq!(frames, [window.audio().0 / HOP + 1; 4], "each a whole window");
    }

    #[test]
    fn a_recording_changes_to_the_wider_window_once_its_whole_windows_are_found_too_slow_and_hears_each_step_once() {
        let vocabulary = Vocabulary::parse(r#"{"0": "<unk>", "1": "▁a"}"#).unwrap();
        let (parts, masked) =
            stand_in::windowed_parts(ScriptedTransducer(|_, _: &[usize]| vec![(1, 20.0)]), Window::CORE_ML);
        let engine = Nemotron::standing_in(parts, vocabulary).widening_to(Window::WIDER);
        // Timings as if this recording's first whole window were the last of those timed, and the others were slow.
        for _ in 1..TIMED {
            engine.pace.timed(Window::CORE_ML, Window::CORE_ML.audio(), Duration::from_secs(1));
        }
        let mut live = Live::new(&engine, engine.hint_graph(&Hints::default()).into(), Prompt::of(Language::Auto));
        let recording = Steps(120);

        let mut heard = Vec::new();
        for buffer in vec![0.0; recording.audio().0].chunks(160) {
            heard.extend(live.hear(buffer).unwrap());
        }
        heard.extend(live.finish().unwrap());

        // A window of `n` steps has a frame for each 10 ms and one more.
        let held: Vec<usize> = masked.lock().iter().map(|(frames, _)| (frames - 1) / 8).collect();
        let narrow: Vec<usize> = (7..=77).step_by(2).collect();
        assert_eq!(held[..narrow.len()], narrow, "growing to a whole window of 70/2/5");
        assert_eq!(held[narrow.len()..], [84; 7], "then whole windows of 70/7/7");
        let mut at: Vec<Samples> = heard.iter().map(|heard| heard.at).collect();
        assert!(at.is_sorted());
        at.dedup();
        assert_eq!(at, (0..recording.0).map(|step| Steps(step).audio()).collect::<Vec<_>>());
        assert_eq!(engine.pace.window(), Window::WIDER, "the next recording begins with it");
    }
}
