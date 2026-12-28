//! Only prompts and their settlements change where a recorded event appears.
use protocol::client::reader::{Delivery, Unconfirmed};
use protocol::event::EventBody;
use protocol::model::{Place, PromptFrom, Seq, Settlement};

#[derive(Clone, Copy)]
pub enum Fact {
    Prompt(Option<Place>),
    Settled(Seq, Settlement),
}

impl Fact {
    #[expect(clippy::wildcard_enum_match_arm, reason = "Only prompts and their settlements affect prompt placement")]
    pub fn of(body: &EventBody) -> Option<Self> {
        match body {
            EventBody::UserPrompt { from, .. } => {
                Some(Self::Prompt(if let PromptFrom::QuestionReply { asked_at, .. } = from {
                    Some(*asked_at)
                } else {
                    None
                }))
            }
            EventBody::PromptTaken { prompt } => Some(Self::Settled(*prompt, Settlement::Taken)),
            EventBody::PromptDropped { prompt } => Some(Self::Settled(*prompt, Settlement::Dropped)),
            EventBody::PromptUnconfirmed { prompt, withdrawn } => {
                Some(Self::Settled(*prompt, Settlement::Unconfirmed { withdrawn: *withdrawn }))
            }
            _ => None,
        }
    }
}

/// A prompt waits until its own settlement.
pub fn delivery(settled: Option<(Seq, Settlement)>) -> Delivery {
    match settled {
        Some((at, Settlement::Taken)) => Delivery::Taken(at),
        Some((at, Settlement::Dropped)) => Delivery::Dropped(at),
        Some((_, Settlement::Unconfirmed { .. } | Settlement::Unknown)) => Delivery::Unreported,
        None => Delivery::Waiting,
    }
}

pub fn unconfirmed(settled: Option<(Seq, Settlement)>) -> Option<Unconfirmed> {
    let Some((_, Settlement::Unconfirmed { withdrawn })) = settled else { return None };
    Some(Unconfirmed { withdrawn })
}
