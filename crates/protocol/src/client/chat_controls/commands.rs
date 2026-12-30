use crate::capability::settings::{Effort, Speed};
use crate::capability::turns::GoalTarget;
use crate::client::chats::ChatRefusal;
use crate::model::{AgentKind, ChatId, ModelName, RunId};
use crate::model_scale::ScaleLevelId;
use crate::prompt::ModelSelection;

/// Send the model and effort the picker showed, even when choosing a level.
#[rrpc::message]
pub struct ModelPick {
    #[n(1)]
    pub agent: AgentKind,
    #[n(2)]
    pub model: ModelName,
    #[n(3)]
    pub effort: Effort,
    /// Without a speed, use the person's preference from the current offer.
    #[n(4)]
    pub speed: Option<Speed>,
    #[n(5)]
    pub level_id: Option<ScaleLevelId>,
}

impl ModelPick {
    pub fn new(selection: ModelSelection, level_id: Option<ScaleLevelId>) -> Self {
        let ModelSelection { agent, model, effort, speed } = selection;
        Self { agent, model, effort, speed: Some(speed), level_id }
    }
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestartRefusal {
    #[n(1)]
    Interrupts {
        #[n(1)]
        turn: bool,
        /// Background tasks other than waits.
        #[n(2)]
        background: u32,
    },
    #[n(2)]
    Refused(#[n(1)] ChatRefusal),
    #[n(3)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveRefusal {
    #[n(1)]
    Interrupts(#[n(1)] RunId),
    #[n(2)]
    Refused(#[n(1)] ChatRefusal),
    #[n(3)]
    Unknown,
}

#[rrpc::message]
pub struct Answer {
    #[n(1)]
    pub id: ChatId,
    #[n(2)]
    pub approval: crate::model::ApprovalId,
    #[n(3)]
    #[cbor(with = "crate::client::reader::agent")]
    pub decision: crate::capability::approvals::Decision,
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalChange {
    #[n(1)]
    Start {
        #[n(1)]
        objective: String,
        #[n(2)]
        budget_tokens: Option<u64>,
    },
    #[n(2)]
    Pause {
        #[n(1)]
        target: GoalTarget,
    },
    #[n(3)]
    Resume {
        #[n(1)]
        target: GoalTarget,
    },
    #[n(4)]
    Budget {
        #[n(1)]
        target: GoalTarget,
        #[n(2)]
        budget_tokens: Option<u64>,
    },
    #[n(5)]
    Clear {
        #[n(1)]
        target: GoalTarget,
    },
    #[n(6)]
    Unknown,
}
