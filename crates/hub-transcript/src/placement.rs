//! Only prompts and their settlements change where a recorded event appears.
use protocol::client::reader::Delivery;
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

/// A prompt waits until something says it was taken or dropped.
pub fn delivery(settled: Option<(Seq, bool)>) -> Delivery {
    match settled {
        Some((at, true)) => Delivery::Taken(at),
        Some((at, false)) => Delivery::Dropped(at),
        None => Delivery::Waiting,
    }
}
