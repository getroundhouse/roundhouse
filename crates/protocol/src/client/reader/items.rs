use super::{Body, ItemId, Order, Partial};
use crate::attachment::Attachment;
use crate::capability::approvals::{Asks, Decision};
use crate::capability::calls::CallOutput;
use crate::event::diagnostic::LoginExpiry;
use crate::event::{ContentBlock, Denied, TaskOutcome};
use crate::model::{AgentKind, Place, RunId, Seq, SubagentId, TaskId, ToolUseId};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    #[n(1)]
    pub order: Order,
    #[n(2)]
    pub recorded_at_ms: i64,
    #[n(3)]
    pub agent: Option<AgentKind>,
    #[n(4)]
    pub run: Option<RunId>,
    /// Original location, even after a prompt moves.
    #[n(5)]
    pub place: Place,
    #[n(6)]
    pub body: Body,
    #[n(7)]
    pub delivery: Delivery,
    #[n(8)]
    pub partials: Vec<Partial>,
    #[n(9)]
    pub reply: Option<Box<Reply>>,
    /// On a result drawn with its call, the call's stable ID.
    #[n(10)]
    pub paired: Option<ItemId>,
    #[n(11)]
    pub background: Option<Background>,
    #[n(12)]
    pub invocations: Vec<Invocation>,
    #[n(13)]
    pub dropped: Option<Seq>,
    #[n(14)]
    pub approval: Option<Box<Approval>>,
    #[n(15)]
    pub request: Option<Box<Request>>,
    #[n(16)]
    pub timing: Option<crate::event::EventTiming>,
    #[n(17)]
    pub interaction: crate::model::InteractionMode,
    /// The failed request whose card says this, so it isn't drawn itself, even outside the window.
    #[n(18)]
    pub said_in: Option<Seq>,
    /// For a failed request read with the chat's diagnostics, unless its run's events don't say.
    #[n(19)]
    pub login: Option<LoginExpiry>,
    /// On a prompt the agent may or may not have and on the question it answers.
    #[n(20)]
    pub unconfirmed: Option<Unconfirmed>,
}

impl Item {
    pub fn new(order: Order, place: Place, recorded_at_ms: i64, body: Body) -> Self {
        Self {
            order,
            place,
            recorded_at_ms,
            body,
            agent: None,
            run: None,
            delivery: Delivery::Unreported,
            partials: Vec::new(),
            reply: None,
            paired: None,
            background: None,
            invocations: Vec::new(),
            dropped: None,
            approval: None,
            request: None,
            timing: None,
            interaction: crate::model::InteractionMode::Typing,
            said_in: None,
            login: None,
            unconfirmed: None,
        }
    }
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// Delivery doesn't apply, or the prompt or its question has [unconfirmed delivery](Item::unconfirmed).
    /// A hub from before client protocol 8 can also say this of a prompt its agent took.
    #[n(1)]
    Unreported,
    /// The agent has yet to take or drop it.
    #[n(2)]
    Waiting,
    #[n(3)]
    Taken(#[n(1)] Seq),
    #[n(4)]
    Dropped(#[n(1)] Seq),
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unconfirmed {
    /// By Stop, while the prompt was on its way.
    #[n(1)]
    pub withdrawn: bool,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    #[n(1)]
    pub source: ItemId,
    #[n(2)]
    #[cbor(with = "super::agent")]
    pub output: CallOutput,
    #[n(3)]
    pub is_error: bool,
    #[n(4)]
    pub denied: Option<Denied>,
    #[n(5)]
    pub images: Vec<Attachment>,
}

impl Reply {
    pub fn block(&self, id: &ToolUseId) -> ContentBlock {
        ContentBlock::CallResult {
            tool_use_id: id.clone(),
            output: self.output.clone(),
            is_error: self.is_error,
            denied: self.denied.clone(),
            images: self.images.clone(),
        }
    }
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invocation {
    #[n(1)]
    pub child: SubagentId,
    #[n(2)]
    pub start: ItemId,
    #[n(3)]
    pub report: Option<String>,
    #[n(4)]
    pub outcome: Option<TaskOutcome>,
    #[n(5)]
    pub cause: bool,
    #[n(6)]
    pub end: Option<ItemId>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Background {
    #[n(1)]
    pub task: TaskId,
    #[n(2)]
    pub outcome: Option<TaskOutcome>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    #[n(1)]
    pub source: ItemId,
    #[n(2)]
    #[cbor(with = "super::agent")]
    pub decision: Option<Box<Decision>>,
    #[n(3)]
    pub by_setting: bool,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    #[n(1)]
    #[cbor(with = "super::agent")]
    pub asks: Asks,
    #[n(2)]
    pub asked_by: Option<SubagentId>,
    #[n(3)]
    pub denial_shown: bool,
}
