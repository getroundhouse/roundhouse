//! Hearing one recording. It's cut into pieces at its pauses, which can come anywhere, and a piece heard whole on its
//! own comes back as a sentence, with a capital and a full stop. So pieces are heard whole together, a
//! sentence at a time, and a sentence ends where the live text ends one.

use std::collections::VecDeque;

use super::joins::{Ends, Join, is_mark};
use crate::pauses::{Cut, INTO_PAUSE, Pauses};
use crate::{Heard, Samples};

pub(super) struct Sentence {
    pub audio: Vec<f32>,
    pub live: Vec<Heard>,
    pub ends: Ends,
}

pub(super) struct Sentences {
    longest: Samples,
    given: Given,
    pauses: Pauses,
    /// In order. A piece with no speech by its level stays until the live text has been given past its end, in case it
    /// finds words in it.
    ended: VecDeque<Ended>,
    audio: Vec<f32>,
    start: Samples,
    live: Vec<Heard>,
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

impl Sentences {
    pub(super) fn new(longest: Samples) -> Self {
        Self {
            longest,
            given: Given::Through(Samples(0)),
            pauses: Pauses::new(longest),
            ended: VecDeque::new(),
            audio: Vec::new(),
            start: Samples(0),
            live: Vec::new(),
        }
    }

    pub(super) fn audio(&mut self, audio: &[f32], heard: Vec<Heard>, through: Samples) {
        self.given = Given::Through(through);
        self.take(heard);
        self.audio.extend_from_slice(audio);
        for cut in self.pauses.hear(audio) {
            self.end_piece(cut, After::More);
        }
    }

    pub(super) fn stop(&mut self, held: Vec<Heard>) {
        self.given = Given::All;
        self.take(held);
        let end = self.start + Samples(self.audio.len());
        self.end_piece(Cut { at: end, speech: self.pauses.speech() }, After::Nothing);
        // Text given as said at the very end, or past it, is the last piece's, since nothing follows it.
        let past_the_end = std::mem::take(&mut self.live);
        if let Some(last) = self.ended.back_mut() {
            last.live.extend(past_the_end);
        }
    }

    pub(super) fn live(&self) -> impl Iterator<Item = &Heard> {
        self.ended.iter().flat_map(|piece| &piece.live).chain(&self.live)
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

    /// A sentence with its audio prepared for a second pass. A quiet piece can still gain words until
    /// live recognition has reported everything through its end.
    pub(super) fn next(&mut self) -> Option<Sentence> {
        let given = self.given;
        while self.ended.front().is_some_and(|piece| piece.known_said(given) == Some(false)) {
            self.ended.pop_front();
        }
        // Behind a sentence that hasn't ended, a pause can go on as long as the person thinks, so its audio goes
        // now.
        for piece in self.ended.iter_mut().filter(|piece| piece.known_said(given) == Some(false)) {
            piece.audio = Vec::new();
        }
        let (pieces, ends) = self.next_sentence(given)?;
        let after = self.ended[pieces - 1].after;
        let mut live = Vec::new();
        let mut audio = Vec::new();
        for piece in self.ended.drain(..pieces) {
            live.extend(piece.live);
            audio.extend(piece.audio);
        }
        if after == After::Nothing {
            self.silence_after(&mut audio);
        }
        Some(Sentence { audio, live, ends })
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
            if length > self.longest.0 {
                return Some((last + 1, Ends::Cut { marks: join.marks, next: next_word }));
            }
            last = next;
        }
    }

    fn join_after(&self, at: usize) -> Join {
        let after = self.ended.iter().skip(at + 1).flat_map(|piece| &piece.live).chain(&self.live);
        Join::of(&self.ended[at].live, after)
    }

    /// The model often leaves out a last word with nothing after it, as a recording stopped as that word ends has. So
    /// the audio gets as much silence after it as a piece cut in a pause has, or as much as the longest piece the
    /// engine takes leaves room for.
    fn silence_after(&self, audio: &mut Vec<f32>) {
        let length = (audio.len() + INTO_PAUSE.0).min(self.longest.0);
        audio.resize(length.max(audio.len()), 0.0);
    }
}
