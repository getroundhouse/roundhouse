//! A device keeps speaking when the person leaves the chat or its workspace.
use super::chats::ChatRefusal;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{ChatId, DeviceId, Ending, MessageId, SpokenThrough};

#[rrpc::service]
pub trait Voice {
    #[subscription]
    fn active() -> State<ActiveConversations, ActiveConversations>;

    /// Start here or take over from the device currently speaking.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn start(id: ChatId) -> Command<Result<(), ChatRefusal>>;

    /// Any device may end conversation mode. Report the last reply's ending first.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn end(id: ChatId) -> Command<Result<(), ChatRefusal>>;

    /// Only the device holding the conversation can report an ending. Its first report replaces a hub estimate.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn heard(id: ChatId, message: MessageId, ending: Ending) -> Command<Result<(), ChatRefusal>>;

    /// On disconnect the hub settles an unfinished reply at the furthest place the device reported.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn speaking(id: ChatId, through: SpokenThrough) -> Command<Result<(), ChatRefusal>>;
}

#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveConversations {
    #[n(1)]
    pub chats: Vec<VoiceChat>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceChat {
    #[n(1)]
    pub id: ChatId,
    #[n(2)]
    pub device: DeviceId,
    /// The speaking device ends the conversation after reporting how far it read.
    #[n(3)]
    pub closed: bool,
}

impl rrpc::Apply<Self> for ActiveConversations {
    fn apply(&mut self, next: Self, _: u64) -> rrpc::Result<()> {
        *self = next;
        Ok(())
    }
}
