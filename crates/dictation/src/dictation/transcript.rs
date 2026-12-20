//! A final sentence and the live text left after it belong to a single update.

use super::finishing::Finished;
use super::joins::{self, is_mark};
use super::recording::{Ending, Update};
use crate::{Heard, Hints};

pub(super) struct Transcript<'e> {
    hints: &'e Hints,
    shown: String,
    said: bool,
    /// The previous sentence was cut short and the next word continues it in lower case.
    carries_on: bool,
}

impl<'e> Transcript<'e> {
    pub(super) fn new(hints: &'e Hints) -> Self {
        Self { hints, shown: String::new(), said: false, carries_on: false }
    }

    pub(super) fn update<'h>(
        &mut self,
        finished: Option<Finished>,
        words: impl Iterator<Item = &'h Heard>,
    ) -> Option<Update> {
        let final_text = finished.and_then(|finished| self.final_text(finished));
        // Leading marks join these words to what's final already, which has its own marks.
        let live: String = words.skip_while(|heard| is_mark(heard)).map(|heard| heard.text.as_str()).collect();
        let live = self.hints.spell(live.trim_start());
        if final_text.is_none() && live == self.shown {
            return None;
        }
        self.shown.clone_from(&live);
        Some(Update::Transcript { final_text, live })
    }

    fn final_text(&mut self, Finished { live, ends, heard }: Finished) -> Option<String> {
        // The model can miss a short phrase heard whole. Keep the words it heard live in that case.
        let text = if joins::has_words(&heard) {
            heard
        } else {
            live.into_iter().skip_while(is_mark).map(|heard| heard.text).collect()
        };
        let text = self.hints.spell(&text);
        let carries_on = std::mem::take(&mut self.carries_on);
        let (text, next_carries_on) = joins::final_text(&text, carries_on, ends)?;
        self.carries_on = next_carries_on;
        self.said = true;
        Some(text)
    }

    pub(super) fn ending(&self) -> Ending {
        if self.said { Ending::Heard } else { Ending::NothingHeard }
    }
}
