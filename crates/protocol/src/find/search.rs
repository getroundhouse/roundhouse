use std::ops::Range;

use loose::{Loose, Written};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::loose;
use crate::event::{ContentBlock, EventBody};
use crate::model::Place;

/// A character matches one that's the same once both are in lower case, so `É` finds `é`. One whose lower case is more
/// than one character, such as `İ`, matches only all of them, so a match always starts and ends between characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Needle {
    pub(super) query: String,
    pub(super) folded: Vec<char>,
    pub(super) loose: Loose,
    /// Which byte of an ASCII query is rarest in English, so a scan for it stops least often.
    rarest: usize,
}

/// Commonest first. Any other byte counts as rarer than all of them.
const BY_FREQUENCY: &[u8] = b" etaoinshrdlcumwfgypbvkjxqz";

/// What Markdown marks text with that renders as nothing in the right places: emphasis, code, strikethrough and
/// escapes.
pub const MARKS: [char; 5] = ['*', '_', '`', '~', '\\'];

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NeedleError {
    #[error("there's nothing to look for")]
    #[n(1)]
    Empty,
    #[error("that's longer than can be looked for")]
    #[n(2)]
    TooLong,
}

/// Places are among the events of the agent or subagent [`crate::client::log::SessionFind`] asked of.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Oldest first. It's more than a chat shows, so a client finds where each matches in what it draws.
    pub places: Vec<Place>,
    /// The newest event looked at. Events after it hadn't been recorded, so a client looks for the needle in those
    /// itself, as the log brings them.
    pub through: Place,
}

impl Needle {
    /// Far longer than anything typed in a find bar, and short enough that a hub isn't asked to compare a pasted page
    /// against every event in a chat.
    pub const MOST_CHARS: usize = 1000;

    pub fn new(query: &str) -> Result<Self, NeedleError> {
        if query.is_empty() {
            return Err(NeedleError::Empty);
        }
        if query.chars().count() > Self::MOST_CHARS {
            return Err(NeedleError::TooLong);
        }
        let folded = query.chars().flat_map(char::to_lowercase).collect();
        let rarity = |byte: u8| BY_FREQUENCY.iter().position(|b| *b == byte.to_ascii_lowercase());
        let rarest = query.bytes().enumerate().max_by_key(|(_, byte)| rarity(*byte).unwrap_or(BY_FREQUENCY.len()));
        Ok(Self { query: query.to_string(), folded, loose: Loose::of(query), rarest: rarest.map_or(0, |(at, _)| at) })
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// The byte ranges where the needle is in `text`. Matches don't overlap, as a find bar steps through them.
    pub fn ranges<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let ascii = text.is_ascii() && self.query.is_ascii();
        let mut from = 0;
        std::iter::from_fn(move || {
            let found = if ascii { self.next_ascii(text.as_bytes(), from) } else { self.next(text, from) }?;
            from = found.end;
            Some(found)
        })
    }

    pub fn is_in(&self, text: &str) -> bool {
        self.ranges(text).next().is_some()
    }

    /// Whether `text` may show the needle once it's rendered as Markdown. A needle that's nothing but marks is looked
    /// for as it is.
    pub fn may_be_in_markdown(&self, text: &str) -> bool {
        if self.loose.is_empty() {
            return self.is_in(text);
        }
        self.loose.is_in(text, Written::Plain)
    }

    /// Looks in everything a chat shows of the event, and more, so a client that finds where it shows can start from
    /// these.
    pub fn is_in_event(&self, body: &EventBody) -> bool {
        any_text(body, &mut |text| self.may_be_in_markdown(text))
    }

    /// False only when `json`, an event's body as `serde_json` writes it, certainly doesn't hold the needle anywhere
    /// [`Needle::is_in_event`] looks, so a hub can pass over most events without reading them.
    ///
    /// Escapes are read both as written, as a call's input shown as JSON has them, and as what they stand for. That
    /// JSON has spaces and lines between its parts, which `serde_json` leaves out, so a needle with any of those parts,
    /// or a space at either end, is never passed over.
    pub fn may_be_in_json(&self, json: &str) -> bool {
        let between = |c: char| matches!(c, '{' | '}' | '[' | ']' | ':' | ',') || c.is_control();
        if self.query.chars().any(between) || self.loose.has_space_at_an_end() {
            return true;
        }
        if self.loose.is_empty() {
            return self.is_in(json);
        }
        self.loose.is_in(json, Written::Plain) || self.loose.is_in(json, Written::Json)
    }

    pub(super) fn next_ascii(&self, text: &[u8], from: usize) -> Option<Range<usize>> {
        let query = self.query.as_bytes();
        let last = text.len().checked_sub(query.len())?;
        // Each place the rarest byte could sit in a match that starts at or after `from`.
        let byte = *query.get(self.rarest)?;
        let window = text.get(from + self.rarest..=last + self.rarest)?;
        let whole = |at: usize| {
            let range = from + at..from + at + query.len();
            text[range.clone()].eq_ignore_ascii_case(query).then_some(range)
        };
        if byte.is_ascii_alphabetic() {
            memchr::memchr2_iter(byte.to_ascii_lowercase(), byte.to_ascii_uppercase(), window).find_map(whole)
        } else {
            memchr::memchr_iter(byte, window).find_map(whole)
        }
    }

    /// `from` is between characters.
    pub(super) fn next(&self, text: &str, from: usize) -> Option<Range<usize>> {
        text[from..].char_indices().find_map(|(at, _)| {
            let start = from + at;
            self.matches_at(&text[start..]).map(|len| start..start + len)
        })
    }

    pub(super) fn matches_at(&self, text: &str) -> Option<usize> {
        let mut wanted = self.folded.iter();
        for (at, c) in text.char_indices() {
            if !c.to_lowercase().all(|lower| wanted.next() == Some(&lower)) {
                return None;
            }
            if wanted.as_slice().is_empty() {
                return Some(at + c.len_utf8());
            }
        }
        None
    }
}

fn any_text(body: &EventBody, found: &mut impl FnMut(&str) -> bool) -> bool {
    match body {
        // The transcript draws answers and news separately. Their JSON is only for the agent.
        EventBody::UserPrompt { prompt, from, .. } => from.is_written() && found(&prompt.text),
        EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. } => {
            blocks.iter().any(|block| any_text_in_block(block, found))
        }
        EventBody::ApprovalRequested { request, .. } => {
            serde_json::to_value(&request.asks).is_ok_and(|asks| any_text_in_input(&asks, found))
                || request.why.as_deref().is_some_and(&mut *found)
        }
        EventBody::QuestionAsked { questions, .. } => questions.iter().any(|q| found(&q.question.text) || q.context.as_deref().is_some_and(&mut *found)),
        EventBody::GoalBlocked { goal, .. } => found(&goal.objective),
        EventBody::GoalMet(goal) => found(&goal.objective),
        EventBody::Notice { message, .. } => found(message),
        EventBody::RequestFailed { failure, .. } => found(&failure.message),
        EventBody::SubagentStarted { kind, description, prompt, .. } => {
            [kind, description, prompt].into_iter().flatten().any(|text| found(text))
        }
        EventBody::SubagentEnded { report, .. } => report.as_deref().is_some_and(&mut *found),
        EventBody::AgentExited { stderr_tail, .. } => stderr_tail.iter().any(|line| found(line)),
        EventBody::TurnEnded { result, errors, .. } => {
            result.as_deref().is_some_and(&mut *found) || errors.iter().any(|error| found(error))
        }
        EventBody::QuestionWithdrawn { .. }
        | EventBody::GoalResolved { .. }
        | EventBody::PromptTaken { .. }
        | EventBody::PromptDropped { .. }
        | EventBody::AgentStarted { .. }
        | EventBody::AgentInit { .. }
        | EventBody::AgentState { .. }
        | EventBody::AgentTasks { .. }
        | EventBody::AgentLimits { .. }
        | EventBody::SubagentContext { .. }
        | EventBody::ToolCallDropped { .. }
        | EventBody::ApprovalResolved { .. }
        | EventBody::AgentMode { .. }
        | EventBody::TaskChanged { .. }
        | EventBody::AgentOther { .. }
        // A compaction isn't found in, as `docs/spec/chats.md` says.
        | EventBody::CompactionAsked { .. }
        | EventBody::AgentCompacting { .. }
        | EventBody::AgentCompacted { .. }
        // Nor is a cache that expired, which says only how long and how much.
        | EventBody::ModelRerouted(_)
        | EventBody::CacheExpired { .. }
        | EventBody::AgentChanged { .. }
        | EventBody::ConversationStarted { .. }
        // Nor is what a turn the agent started by itself took in, whose words are found where each task started.
        | EventBody::OwnTurn(_)
        | EventBody::Diagnostic { .. }
        | EventBody::Unknown => false,
    }
}

fn any_text_in_block(block: &ContentBlock, found: &mut impl FnMut(&str) -> bool) -> bool {
    match block {
        ContentBlock::Text { text, .. } | ContentBlock::Thinking { text } => found(text),
        ContentBlock::Call { call, .. } => {
            serde_json::to_value(call).is_ok_and(|input| any_text_in_input(&input, found))
        }
        ContentBlock::CallResult { output, .. } => {
            serde_json::to_value(output).is_ok_and(|input| any_text_in_input(&input, found))
        }
        ContentBlock::Image { .. } | ContentBlock::Unknown => false,
    }
}

/// Each string as it is, and all of it as the JSON a chat shows, which has its keys and numbers too.
fn any_text_in_input(input: &Value, found: &mut impl FnMut(&str) -> bool) -> bool {
    fn strings(value: &Value, found: &mut impl FnMut(&str) -> bool) -> bool {
        match value {
            Value::String(text) => found(text),
            Value::Array(values) => values.iter().any(|value| strings(value, found)),
            Value::Object(fields) => fields.values().any(|value| strings(value, found)),
            Value::Null | Value::Bool(_) | Value::Number(_) => false,
        }
    }
    strings(input, found) || serde_json::to_string_pretty(input).is_ok_and(|json| found(&json))
}
