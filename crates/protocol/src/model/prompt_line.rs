use super::{Place, PromptFrom, Seq};
use crate::event::{EventBody, SessionEvent};
use crate::short_text::one_line;

/// A recorded prompt as one line, for finding it in a long chat. Reading one from a hub tidies its text too, so a line
/// from a hub that tidies differently still reads as one line.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptLine {
    #[n(1)]
    seq: Seq,
    #[n(2)]
    place: Place,
    #[n(3)]
    #[cbor(decode_with = "label")]
    text: String,
    #[n(4)]
    files: u32,
    #[n(5)]
    settled: Option<SettledAt>,
    #[n(6)]
    from: PromptFrom,
}

/// The last event that says what came of a prompt, at its place in the log.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettledAt {
    #[n(1)]
    pub seq: Seq,
    #[n(2)]
    pub place: Place,
    /// `None` reads as one this build doesn't know, which a client works out from what's loaded after the prompt.
    #[n(3)]
    pub how: Option<Settlement>,
}

#[rrpc::message(open)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settlement {
    #[n(1)]
    Taken,
    #[n(2)]
    Dropped,
    #[n(3)]
    Unknown,
    /// The agent may have it.
    #[n(4)]
    Unconfirmed {
        #[n(1)]
        withdrawn: bool,
    },
}

impl SettledAt {
    pub fn of(event: &SessionEvent) -> Option<(Seq, Self)> {
        let (prompt, how) = if let EventBody::PromptTaken { prompt } = event.body {
            (prompt, Settlement::Taken)
        } else if let EventBody::PromptDropped { prompt } = event.body {
            (prompt, Settlement::Dropped)
        } else if let EventBody::PromptUnconfirmed { prompt, withdrawn } = event.body {
            (prompt, Settlement::Unconfirmed { withdrawn })
        } else {
            return None;
        };
        Some((prompt, Self { seq: event.seq, place: event.place, how: Some(how) }))
    }
}

fn label<C>(decoder: &mut rrpc::minicbor::Decoder<'_>, _: &mut C) -> Result<String, rrpc::minicbor::decode::Error> {
    Ok(one_line(decoder.str()?, PromptLine::MOST_CHARS))
}

impl PromptLine {
    /// Far more than a line in a list shows, and short enough that a chat with hundreds of prompts, some of them pasted
    /// logs, lists them in a small reply.
    pub const MOST_CHARS: usize = 200;

    /// A line with no place until [`PromptLine::placed`] gives it one.
    pub fn new(seq: Seq, text: &str, files: u32) -> Self {
        let text = one_line(text, Self::MOST_CHARS);
        Self { seq, place: Place::default(), text, files, settled: None, from: PromptFrom::Person }
    }

    #[must_use]
    pub fn placed(self, place: Place) -> Self {
        Self { place, ..self }
    }

    #[must_use]
    pub fn written_by(self, from: PromptFrom) -> Self {
        Self { from, ..self }
    }

    pub fn settle(&mut self, at: SettledAt) {
        self.settled = Some(at);
    }

    #[must_use]
    pub fn settled_at(mut self, at: SettledAt) -> Self {
        self.settle(at);
        self
    }

    #[must_use]
    pub fn unsettled(self) -> Self {
        Self { settled: None, ..self }
    }

    pub fn of(event: &SessionEvent) -> Option<Self> {
        let EventBody::UserPrompt { prompt, from, .. } = &event.body else { return None };
        let files = u32::try_from(prompt.files.len()).unwrap_or(u32::MAX);
        Some(Self::new(event.seq, &prompt.text, files).placed(event.place).written_by(from.clone()))
    }

    pub fn seq(&self) -> Seq {
        self.seq
    }

    pub fn place(&self) -> Place {
        self.place
    }

    /// Tidied as a title is: each run of whitespace is one space, and characters that show as nothing or reorder what
    /// follows are gone. Empty for a prompt that only carries files.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn files(&self) -> u32 {
        self.files
    }

    pub fn author(&self) -> &PromptFrom {
        &self.from
    }

    /// Where a settled prompt goes unless it answers a question. An unconfirmed prompt stays where it was recorded.
    pub fn settled_place(&self) -> Option<Place> {
        let at = self.settled?;
        Some(if matches!(at.how, Some(Settlement::Unconfirmed { .. })) { self.place } else { at.place })
    }

    /// `None` until delivery has an outcome, and for a line made from the prompt's event.
    pub fn settled(&self) -> Option<SettledAt> {
        self.settled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt::Prompt;

    fn line(text: &str) -> String {
        PromptLine::new(Seq::new(4), text, 0).text
    }

    #[test]
    fn whitespace_of_any_kind_becomes_one_space() {
        assert_eq!(line("  Fix this:\n\n\tcargo  test\r\n"), "Fix this: cargo test");
    }

    #[test]
    fn what_shows_as_nothing_or_reorders_the_line_is_left_out() {
        assert_eq!(line("\u{1b}[31merror\u{1b}[0m"), "[31merror[0m", "a terminal's colour codes keep only their text");
        assert_eq!(line("abc\u{202E}def"), "abcdef", "nothing turns the rest of the row backwards");
    }

    #[test]
    fn a_long_prompt_stops_at_the_limit_on_a_whole_character() {
        let long = "é".repeat(PromptLine::MOST_CHARS + 50);

        assert_eq!(line(&long).chars().count(), PromptLine::MOST_CHARS);
    }

    #[test]
    fn a_space_at_the_limit_is_left_off() {
        let text = format!("{} next", "a".repeat(PromptLine::MOST_CHARS - 1));

        assert_eq!(line(&text), "a".repeat(PromptLine::MOST_CHARS - 1));
    }

    #[test]
    fn a_prompt_has_a_line_at_its_place_and_nothing_else_does() {
        let event = |seq, place, body| SessionEvent { place: Place::new(place), ..crate::fixtures::event(seq, body) };
        let body =
            EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("Fix\nit"), from: PromptFrom::Person };

        assert_eq!(
            PromptLine::of(&event(Seq::new(4), 3, body)),
            Some(PromptLine::new(Seq::new(4), "Fix it", 0).placed(Place::new(3)))
        );
        assert_eq!(PromptLine::of(&event(Seq::new(2), 2, EventBody::PromptTaken { prompt: Seq::new(1) })), None);
    }

    #[test]
    fn a_prompt_moves_to_where_it_was_taken_but_stays_put_when_nobody_answered_for_it() {
        let sent = PromptLine::new(Seq::new(1), "Fix it", 0).placed(Place::new(1));
        let place = |how| {
            let settled = sent.clone().settled_at(SettledAt { seq: Seq::new(9), place: Place::new(8), how: Some(how) });
            assert_eq!(settled.settled().unwrap().place, Place::new(8));
            settled.settled_place().unwrap()
        };

        assert_eq!(place(Settlement::Taken), Place::new(8));
        assert_eq!(place(Settlement::Unconfirmed { withdrawn: false }), Place::new(1));
    }

    #[test]
    fn a_line_read_from_a_hub_is_tidied_and_cut() {
        let long = "x".repeat(PromptLine::MOST_CHARS + 1);
        let mut sent = PromptLine::new(Seq::new(7), "", 2).placed(Place::new(3));
        sent.text = format!("Fix\u{202E}\n{long}");

        let line: PromptLine = rrpc::decode(&rrpc::encode(sent).unwrap()).unwrap();

        assert_eq!(line, PromptLine::new(Seq::new(7), &format!("Fix {long}"), 2).placed(Place::new(3)));
        assert!(line.text().starts_with("Fix x"), "{line:?}");
        assert_eq!(line.text().chars().count(), PromptLine::MOST_CHARS);
    }
}
