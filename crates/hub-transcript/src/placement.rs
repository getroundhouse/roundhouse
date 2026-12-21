//! Only prompts and their settlements change where a recorded event appears.
use protocol::event::EventBody;
use protocol::model::{Place, PromptFrom, Seq};

#[derive(Clone, Copy)]
pub enum Fact {
    Prompt(Option<Place>),
    Taken(Seq),
    Dropped(Seq),
}

impl Fact {
    #[expect(clippy::wildcard_enum_match_arm, reason = "Only prompts, takes and drops affect prompt placement")]
    pub fn of(body: &EventBody) -> Option<Self> {
        match body {
            EventBody::UserPrompt { from, .. } => {
                Some(Self::Prompt(if let PromptFrom::QuestionReply { asked_at, .. } = from {
                    Some(*asked_at)
                } else {
                    None
                }))
            }
            EventBody::PromptTaken { prompt } => Some(Self::Taken(*prompt)),
            EventBody::PromptDropped { prompt } => Some(Self::Dropped(*prompt)),
            _ => None,
        }
    }
}

// With no settlement evidence, even the newest prompt stays at its recorded place.
// The first settlement sends later prompts to the tail. Subsequent advances restore
// the prompts skipped since the previous high point to their recorded places.
pub enum Reclassify {
    WaitAfter(Seq),
    RestoreBetween(Seq, Seq),
    None,
}

pub fn reclassify(newest: Option<Seq>, target: Seq) -> Reclassify {
    match newest {
        None => Reclassify::WaitAfter(target),
        Some(old) if target > old => Reclassify::RestoreBetween(old, target),
        Some(_) => Reclassify::None,
    }
}

/// A question answer stays with the question even while it waits for delivery.
/// An absent position sorts after every recorded place.
pub fn position(own: Place, asked: Option<Place>, newest: Option<Seq>) -> Option<Place> {
    asked.or_else(|| newest.is_none().then_some(own))
}

pub fn delivery(seq: Seq, settled: Option<(Seq, bool)>, newest: Option<Seq>) -> crate::reader::Delivery {
    use crate::reader::Delivery;
    match settled {
        Some((at, true)) => Delivery::Taken(at),
        Some((at, false)) => Delivery::Dropped(at),
        None if newest.is_some_and(|id| seq > id) => Delivery::Waiting,
        None => Delivery::Unreported,
    }
}
