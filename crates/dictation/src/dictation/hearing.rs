//! Hearing one recording. It's cut into pieces at its pauses, which can come anywhere, and a piece heard whole on its
//! own comes back as a sentence, with a capital and a full stop. So pieces are heard whole together, a
//! sentence at a time, and a sentence ends where the live text ends one.

use std::collections::VecDeque;

use super::buffer::Buffer;
use super::joins::{self, Ends, Join, is_mark};
use super::recording::{Cancelled, Input, Update};
use crate::pauses::{Cut, INTO_PAUSE, Pauses};
use crate::{DictationError, Ending, Engine, Heard, Hints, Language, Listening, Samples};

/// `None` if the recording is cancelled rather than stopped.
pub(super) fn hear(
    engine: &dyn Engine,
    hints: &Hints,
    language: Language,
    input: &Buffer,
    updates: &flume::Sender<Update>,
    cancelled: &Cancelled,
) -> Result<Option<Ending>, DictationError> {
    let mut hearing = Hearing {
        engine,
        hints,
        language,
        listening: engine.listen(hints, language),
        pauses: Pauses::new(engine.longest_piece()),
        ended: VecDeque::new(),
        audio: Vec::new(),
        start: Samples(0),
        live: Vec::new(),
        shown: String::new(),
        said: false,
        carries_on: false,
        updates,
        cancelled,
    };
    loop {
        let next = input.next();
        // Whatever was queued before the cancel goes unheard.
        if cancelled.is_set() {
            return Ok(None);
        }
        match next {
            Input::Audio(audio) => hearing.audio(&audio)?,
            Input::Stop => return hearing.stop().map(Some),
            Input::Failed(e) => return Err(e),
            Input::Cancel => return Ok(None),
        }
    }
}

struct Hearing<'e> {
    engine: &'e dyn Engine,
    hints: &'e Hints,
    language: Language,
    listening: Box<dyn Listening + 'e>,
    pauses: Pauses,
    /// In order. A piece with no speech by its level stays until the live text has been given past its end, in case it
    /// finds words in it.
    ended: VecDeque<Ended>,
    audio: Vec<f32>,
    start: Samples,
    live: Vec<Heard>,
    shown: String,
    said: bool,
    /// Whether the next final text begins in lower case: the last was a sentence cut short, and the live text has the
    /// word after the cut in lower case.
    carries_on: bool,
    updates: &'e flume::Sender<Update>,
    cancelled: &'e Cancelled,
}

struct Ended {
    audio: Vec<f32>,
    start: Samples,
    end: Samples,
    speech: bool,
    live: Vec<Heard>,
    after: After,
}

/// What the recording has after a piece.
#[derive(Clone, Copy, PartialEq, Eq)]
enum After {
    /// More of it: the pause the piece was cut in, or the next words of a sentence too long to hear whole.
    More,
    /// Nothing, since it was stopped there, which can be as the last word ends.
    Nothing,
}

impl Ended {
    /// Someone speaking quietly enough that the level doesn't count it can still be heard, but a mark such as `.` isn't
    /// a word.
    fn said(&self) -> bool {
        self.speech || self.live.iter().any(|heard| !is_mark(heard))
    }

    /// `None` until that's known: at once when it was, and once the live text has been given past its end when it
    /// wasn't.
    fn known_said(&self, given: Given) -> Option<bool> {
        match given {
            _ if self.said() => Some(true),
            Given::All => Some(false),
            Given::Through(through) => (through >= self.end).then_some(false),
        }
    }
}

#[derive(Clone, Copy)]
enum Given {
    Through(Samples),
    All,
}

impl Hearing<'_> {
    fn audio(&mut self, audio: &[f32]) -> Result<(), DictationError> {
        let heard = self.listening.hear(audio)?;
        self.take(heard);
        self.audio.extend_from_slice(audio);
        for cut in self.pauses.hear(audio) {
            self.end_piece(cut, After::More);
        }
        self.finish_sentences(Given::Through(self.listening.heard_through()))?;
        self.show();
        Ok(())
    }

    fn stop(mut self) -> Result<Ending, DictationError> {
        let held = self.listening.finish()?;
        self.take(held);
        let end = self.start + Samples(self.audio.len());
        self.end_piece(Cut { at: end, speech: self.pauses.speech() }, After::Nothing);
        // Text given as said at the very end, or past it, is the last piece's, since nothing follows it.
        let past_the_end = std::mem::take(&mut self.live);
        if let Some(last) = self.ended.back_mut() {
            last.live.extend(past_the_end);
        }
        self.finish_sentences(Given::All)?;
        self.show();
        Ok(if self.said { Ending::Heard } else { Ending::NothingHeard })
    }

    /// What's heard of a piece that's final already is dropped, since its words are in its final text.
    fn take(&mut self, heard: Vec<Heard>) {
        for heard in heard {
            if heard.at >= self.start {
                self.live.push(heard);
            } else if let Some(piece) =
                self.ended.iter_mut().find(|piece| piece.start <= heard.at && heard.at < piece.end)
            {
                piece.live.push(heard);
            }
        }
    }

    fn end_piece(&mut self, cut: Cut, after: After) {
        let audio = self.audio.drain(..(cut.at - self.start).0).collect();
        let (live, later) = self.live.drain(..).partition(|heard| heard.at < cut.at);
        self.live = later;
        self.ended.push_back(Ended { audio, start: self.start, end: cut.at, speech: cut.speech, live, after });
        self.start = cut.at;
    }

    fn finish_sentences(&mut self, given: Given) -> Result<(), DictationError> {
        loop {
            if self.cancelled.is_set() {
                return Ok(());
            }
            while self.ended.front().is_some_and(|piece| piece.known_said(given) == Some(false)) {
                self.ended.pop_front();
            }
            // Behind a sentence that hasn't ended, a pause can go on as long as the person thinks, so its audio goes
            // now.
            for piece in self.ended.iter_mut().filter(|piece| piece.known_said(given) == Some(false)) {
                piece.audio = Vec::new();
            }
            let Some((pieces, ends)) = self.next_sentence(given) else { return Ok(()) };
            let pieces: Vec<Ended> = self.ended.drain(..pieces).collect();
            self.finish_sentence(pieces, ends)?;
        }
    }

    /// `None` until that's known from the live text `given`. A sentence ends where the live text ends one, which it
    /// often does only once it has heard the next word begin, where it would be too long to hear whole with the next
    /// piece said, or where the recording ends.
    fn next_sentence(&self, given: Given) -> Option<(usize, Ends)> {
        self.ended.front()?.known_said(given)?;
        let (mut last, mut length) = (0, self.ended[0].audio.len());
        loop {
            let join = self.join_after(last);
            let Some(next_word) = join.next else {
                let ends = join.ends_sentence().map_or(Ends::Unmarked, Ends::Marked);
                return matches!(given, Given::All).then_some((last + 1, ends));
            };
            if let Some(mark) = join.ends_sentence() {
                return Some((last + 1, Ends::Marked(mark)));
            }
            // The sentence goes on into the next piece that was said, once that has ended. The word after the join is
            // in it, or in the piece that hasn't ended, which every piece has once the recording has.
            let mut next = None;
            for (i, piece) in self.ended.iter().enumerate().skip(last + 1) {
                if piece.known_said(given)? {
                    next = Some(i);
                    break;
                }
            }
            let next = next?;
            length += self.ended[next].audio.len();
            if length > self.engine.longest_piece().0 {
                return Some((last + 1, Ends::Cut { marks: join.marks, next: next_word }));
            }
            last = next;
        }
    }

    fn join_after(&self, at: usize) -> Join {
        let after = self.ended.iter().skip(at + 1).flat_map(|piece| &piece.live).chain(&self.live);
        Join::of(&self.ended[at].live, after)
    }

    /// Heard whole as nothing, as the model hears some short phrases said quickly, it's what the live text heard.
    fn finish_sentence(&mut self, pieces: Vec<Ended>, ends: Ends) -> Result<(), DictationError> {
        let words = pieces.iter().flat_map(|piece| &piece.live).skip_while(|heard| is_mark(heard));
        let live: String = words.map(|heard| heard.text.as_str()).collect();
        let after = pieces.last().map_or(After::More, |piece| piece.after);
        let mut audio: Vec<f32> = pieces.into_iter().flat_map(|piece| piece.audio).collect();
        if after == After::Nothing {
            self.silence_after(&mut audio);
        }
        let heard = self.engine.transcribe(&audio, self.hints, self.language)?;
        let text = self.hints.spell(if joins::has_words(&heard) { &heard } else { &live });
        let carries_on = std::mem::take(&mut self.carries_on);
        if let Some((text, next_carries_on)) = joins::final_text(&text, carries_on, ends) {
            self.carries_on = next_carries_on;
            self.said = true;
            self.send(Update::Final(text));
        }
        Ok(())
    }

    /// The model often leaves out a last word with nothing after it, as a recording stopped as that word ends has. So
    /// the audio gets as much silence after it as a piece cut in a pause has, or as much as the longest piece the
    /// engine takes leaves room for.
    fn silence_after(&self, audio: &mut Vec<f32>) {
        let length = (audio.len() + INTO_PAUSE.0).min(self.engine.longest_piece().0);
        audio.resize(length.max(audio.len()), 0.0);
    }

    /// Marks before its first word join it to what's final already, which has its own marks.
    fn show(&mut self) {
        let pieces = self.ended.iter().flat_map(|piece| &piece.live);
        let words = pieces.chain(&self.live).skip_while(|heard| is_mark(heard));
        let live: String = words.map(|heard| heard.text.as_str()).collect();
        let live = self.hints.spell(live.trim_start());
        if live != self.shown {
            self.shown = live;
            self.send(Update::Hearing(self.shown.clone()));
        }
    }

    fn send(&self, update: Update) {
        self.cancelled.send_unless_set(self.updates, update);
    }
}
