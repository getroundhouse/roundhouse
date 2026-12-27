use super::ItemId;
use crate::event::CommandEnd;
use crate::model::{ApprovalId, ClientDevice, CommandId};

/// A command an agent runs on a connected computer. This one item says all of it, so drawing it needs no other.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    #[n(1)]
    pub id: CommandId,
    #[n(2)]
    pub on: ClientDevice,
    #[n(3)]
    pub command: String,
    /// `None` until its computer says.
    #[n(4)]
    pub folder: Option<String>,
    #[n(5)]
    pub state: CommandState,
}

#[rrpc::message(open)]
#[derive(Clone, Debug, PartialEq)]
pub enum CommandState {
    /// Its computer hasn't said that it runs.
    #[n(1)]
    Starting,
    /// The chat's open approvals say whether the person has answered, and whether another comes first.
    #[n(2)]
    Asked {
        #[n(1)]
        approval: ApprovalId,
    },
    #[n(3)]
    Running,
    #[n(4)]
    Ended(#[n(1)] Box<Ended>),
    #[n(5)]
    Unknown,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    /// What said so, which versions the output.
    #[n(1)]
    pub source: ItemId,
    #[n(2)]
    pub end: CommandEnd,
    /// The part of the output that its line quotes.
    #[n(3)]
    pub quoted: Option<String>,
    #[n(4)]
    pub output: String,
    /// Only the end of the output was kept.
    #[n(5)]
    pub truncated: bool,
}
