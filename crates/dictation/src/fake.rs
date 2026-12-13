//! An engine that stands in for the model, and audio for it to hear, so nothing needs a recording of anyone's voice.
//! Each word of a script is a tone at a different pitch, and a sentence's last word is said quieter. Like the model, it
//! hears a word live about half a second after it began, and gives the full stop after a sentence only with the next
//! word.

use std::ops::Range;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::pauses::level_db;
use crate::{Engine, EngineError, Heard, Hints, Language, Listening, Samples, Session};

const WORD: Samples = Samples::from_millis(300);

/// Shorter than a pause that ends a piece.
const BETWEEN_WORDS: Samples = Samples::from_millis(120);

/// What `/` stands for in what's said: longer than a pause that ends a piece.
const PAUSE: Samples = Samples::from_millis(1200);

const HELD_BACK: Samples = Samples::from_millis(500);

const STEP: usize = Samples::from_millis(10).0;

/// In Hz. Every word's pitch is under 8 kHz up to the 70th word.
const FIRST_PITCH: f32 = 300.0;
const PITCH_STEP: f32 = 100.0;

const BURST_DB: f32 = -30.0;

/// A burst is a sentence's last word if its loudest is nearer `FALLING`, which a burst cut short in its first 10 ms,
/// as it fades in, isn't.
const LOUDNESS: f32 = 0.3;
const FALLING: f32 = 0.1;

#[derive(Clone, Debug)]
pub struct FakeEngine {
    script: Vec<String>,
    longest: Samples,
    held_back: Samples,
    whole: Whole,
    last_asked: Arc<Mutex<(Hints, Language)>>,
}

/// How it hears a piece whole: each word, or with one of the model's failings. One at a time, since no test needs two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whole {
    EachWord,
    Failing,
    LeavingOffTheLastFullStop,
    AsNothing,
    LeavingOutAWordWithNothingAfter,
}

struct Word {
    at: Samples,
    text: String,
    ends_a_sentence: bool,
}

impl FakeEngine {
    /// Takes pieces of up to 15 s, as the model does.
    pub fn new(script: &[&str]) -> Self {
        let script = script.iter().map(|word| (*word).to_string()).collect();
        Self {
            script,
            longest: Samples::from_secs(15),
            held_back: HELD_BACK,
            whole: Whole::EachWord,
            last_asked: Arc::new(Mutex::new((Hints::default(), Language::default()))),
        }
    }

    /// The hints of the latest recording this engine, or a clone of it, heard.
    pub fn last_hints(&self) -> Hints {
        self.last_asked.lock().0.clone()
    }

    pub fn last_language(&self) -> Language {
        self.last_asked.lock().1
    }

    #[must_use]
    pub fn with_longest_piece(self, longest: Samples) -> Self {
        Self { longest, ..self }
    }

    /// Hears each word live only once `held_back` has passed since it began, as a model running slower than the audio
    /// would.
    #[must_use]
    pub fn holding_back(self, held_back: Samples) -> Self {
        Self { held_back, ..self }
    }

    #[must_use]
    pub fn failing(self) -> Self {
        Self { whole: Whole::Failing, ..self }
    }

    /// Leaves off a recording's last full stop, as the model sometimes does.
    #[must_use]
    pub fn leaving_off_the_last_full_stop(self) -> Self {
        Self { whole: Whole::LeavingOffTheLastFullStop, ..self }
    }

    /// Hears nothing in a piece heard whole, as the model does in some short phrases said quickly.
    #[must_use]
    pub fn hearing_nothing_whole(self) -> Self {
        Self { whole: Whole::AsNothing, ..self }
    }

    /// Leaves out a word that runs to the end of a piece heard whole, with no quiet after it, as the model often does.
    #[must_use]
    pub fn leaving_out_a_word_with_nothing_after(self) -> Self {
        Self { whole: Whole::LeavingOutAWordWithNothingAfter, ..self }
    }

    /// `said` is words of the script, with a full stop after a word that ends a sentence, and `/` for a pause long
    /// enough to end a piece. Panics on a word that isn't in the script.
    pub fn saying(&self, said: &str) -> Vec<f32> {
        let mut noise = Noise(1);
        let mut audio = Vec::new();
        let mut quiet = |audio: &mut Vec<f32>, length: Samples| audio.extend((0..length.0).map(|_| noise.next()));
        for (i, part) in said.split('/').enumerate() {
            if i > 0 {
                quiet(&mut audio, PAUSE);
            }
            for (j, word) in part.split_whitespace().enumerate() {
                if j > 0 {
                    quiet(&mut audio, BETWEEN_WORDS);
                }
                let (word, loudness) = word.strip_suffix('.').map_or((word, LOUDNESS), |word| (word, FALLING));
                let at = self.script.iter().position(|w| w.eq_ignore_ascii_case(word));
                let Some(at) = at else { panic!("{word:?} isn't in the script {:?}", self.script) };
                audio.extend(tone(FIRST_PITCH + PITCH_STEP * small(at), loudness));
            }
        }
        quiet(&mut audio, BETWEEN_WORDS);
        audio
    }

    fn word(&self, audio: &[f32], range: Range<usize>, hints: &Hints) -> Option<Word> {
        let at = Samples(range.start);
        let burst = &audio[range];
        let word = self.script.get(nearest((pitch(burst) - FIRST_PITCH) / PITCH_STEP))?;
        let text = hints
            .words()
            .iter()
            .find(|hint| hint.eq_ignore_ascii_case(word))
            .cloned()
            .unwrap_or_else(|| word.to_lowercase());
        let loudest = burst.iter().fold(0f32, |loudest, x| loudest.max(x.abs()));
        let ends_a_sentence = loudest < f32::midpoint(LOUDNESS, FALLING);
        Some(Word { at, text, ends_a_sentence })
    }
}

impl Engine for FakeEngine {
    fn longest_piece(&self) -> Samples {
        self.longest
    }

    fn session(&self, hints: &Hints, language: Language) -> Session<'_> {
        *self.last_asked.lock() = (hints.clone(), language);
        let live = Box::new(FakeListening {
            engine: self,
            hints: hints.clone(),
            audio: Vec::new(),
            bursts: Bursts::default(),
            words: Vec::new(),
            told: 0,
        });
        let hints = hints.clone();
        Session { live, finalizer: Box::new(move |piece| self.transcribe(piece, &hints)) }
    }
}

impl FakeEngine {
    fn transcribe(&self, piece: &[f32], hints: &Hints) -> Result<String, EngineError> {
        if self.whole == Whole::Failing {
            return Err(EngineError("the model's files are damaged".to_string()));
        }
        // As the model can't take more than it was made for.
        if piece.len() > self.longest.0 {
            return Err(EngineError(format!("a piece of {} samples is longer than {}", piece.len(), self.longest.0)));
        }
        if self.whole == Whole::AsNothing {
            return Ok(String::new());
        }
        let mut text = String::new();
        let mut sentence_begins = true;
        let mut bursts = Bursts::default();
        let mut ranges: Vec<_> = bursts.ended(piece).collect();
        ranges.extend(bursts.tail(piece).filter(|_| self.whole != Whole::LeavingOutAWordWithNothingAfter));
        for word in ranges.into_iter().filter_map(|range| self.word(piece, range, hints)) {
            if !text.is_empty() {
                text.push(' ');
            }
            let mut chars = word.text.chars();
            if sentence_begins && let Some(first) = chars.next() {
                text.extend(first.to_uppercase());
            }
            text.push_str(chars.as_str());
            if word.ends_a_sentence {
                text.push('.');
            }
            sentence_begins = word.ends_a_sentence;
        }
        if self.whole == Whole::LeavingOffTheLastFullStop {
            text.truncate(text.trim_end_matches('.').len());
        } else if !text.is_empty() && !text.ends_with('.') {
            text.push('.');
        }
        Ok(text)
    }
}

/// Kept whole, since tests' recordings are short.
struct FakeListening<'e> {
    engine: &'e FakeEngine,
    hints: Hints,
    audio: Vec<f32>,
    bursts: Bursts,
    /// Decoded once, so hearing a long recording live isn't quadratic.
    words: Vec<Word>,
    told: usize,
}

impl FakeListening<'_> {
    fn heard(&mut self, everything: bool) -> Vec<Heard> {
        let now = self.audio.len();
        let held_back = self.engine.held_back;
        let decode = |range| self.engine.word(&self.audio, range, &self.hints);
        self.words.extend(self.bursts.ended(&self.audio).filter_map(decode));
        let tail = self
            .bursts
            .tail(&self.audio)
            .filter(|range| everything || range.start + held_back.0 <= now)
            .and_then(decode);
        let words = self.words.iter().chain(tail.iter());
        let mut heard = Vec::new();
        for (i, word) in words.enumerate().skip(self.told) {
            if !(everything || word.at.0 + held_back.0 <= now) {
                break;
            }
            if i > 0 && self.words[i - 1].ends_a_sentence {
                heard.push(Heard { text: ".".to_string(), at: word.at });
            }
            heard.push(Heard { text: format!(" {}", word.text), at: word.at });
            self.told += 1;
        }
        if everything
            && let Some(last) = tail.as_ref().or_else(|| self.words.last()).filter(|word| word.ends_a_sentence)
        {
            heard.push(Heard { text: ".".to_string(), at: last.at + WORD });
        }
        heard
    }
}

impl Listening for FakeListening<'_> {
    fn hear(&mut self, audio: &[f32]) -> Result<Vec<Heard>, EngineError> {
        self.audio.extend_from_slice(audio);
        Ok(self.heard(false))
    }

    fn finish(&mut self) -> Result<Vec<Heard>, EngineError> {
        Ok(self.heard(true))
    }

    fn heard_through(&self) -> Samples {
        Samples(self.audio.len().saturating_sub(self.engine.held_back.0))
    }
}

#[derive(Default)]
struct Bursts {
    next: usize,
    start: Option<usize>,
}

impl Bursts {
    /// The bursts in `audio` that have ended: only those followed by a whole quiet frame, since a partial frame's level
    /// can still change as audio arrives.
    fn ended<'a>(&'a mut self, audio: &'a [f32]) -> impl Iterator<Item = Range<usize>> + 'a {
        let (frames, _) = audio[self.next..].as_chunks::<STEP>();
        frames.iter().filter_map(|frame| {
            let at = self.next;
            self.next += STEP;
            if level_db(frame) > BURST_DB {
                self.start.get_or_insert(at);
                None
            } else {
                self.start.take().map(|start| start..at)
            }
        })
    }

    fn tail(&self, audio: &[f32]) -> Option<Range<usize>> {
        let partial = &audio[self.next..];
        let sounding = !partial.is_empty() && level_db(partial) > BURST_DB;
        let start = self.start.or_else(|| sounding.then_some(self.next))?;
        let end = if sounding { audio.len() } else { self.next };
        Some(start..end)
    }
}

fn pitch(burst: &[f32]) -> f32 {
    let ups = burst.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    small(ups) * small(Samples::SECOND.0) / small(burst.len())
}

/// Fades in and out over 10 ms, so it doesn't click.
fn tone(hz: f32, loudness: f32) -> Vec<f32> {
    let fade = small(STEP);
    (0..WORD.0)
        .map(|i| {
            let edge = (small(i).min(small(WORD.0 - i)) / fade).min(1.0);
            loudness * edge * (std::f32::consts::TAU * hz * small(i) / small(Samples::SECOND.0)).sin()
        })
        .collect()
}

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (small(usize::try_from(self.0 >> 16).unwrap_or(0)) / 32_768.0 - 1.0) * 0.001
    }
}

#[expect(clippy::cast_precision_loss, reason = "counts in a test's short recording, which an f32 holds exactly")]
fn small(n: usize) -> f32 {
    n as f32
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a word's place in a short script")]
fn nearest(x: f32) -> usize {
    x.round().max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::{BETWEEN_WORDS, FakeEngine, STEP, WORD};
    use crate::{Engine, Heard, Hints, Language, Samples};

    #[test]
    fn live_words_and_the_last_full_stop_survive_partial_frames() {
        let engine = FakeEngine::new(&["fix", "the", "test"]);
        let audio = engine.saying("fix the test.");
        // Finish during the last tone, with half a frame still in the buffer.
        let audio = &audio[..audio.len() - BETWEEN_WORDS.0 - STEP / 2];
        let mut listening = engine.session(&Hints::default(), Language::Auto).live;

        let mut heard: Vec<_> = audio.chunks(STEP - 3).flat_map(|chunk| listening.hear(chunk).unwrap()).collect();
        heard.extend(listening.finish().unwrap());

        let second = WORD + BETWEEN_WORDS;
        let third = second + WORD + BETWEEN_WORDS;
        assert_eq!(
            heard,
            [
                Heard { text: " fix".into(), at: Samples(0) },
                Heard { text: " the".into(), at: second },
                Heard { text: " test".into(), at: third },
                Heard { text: ".".into(), at: third + WORD },
            ]
        );
    }
}
