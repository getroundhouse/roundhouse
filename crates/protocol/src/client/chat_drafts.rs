use super::chats::ChatRefusal;
use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{ApprovalId, ChatId, ClientRequestId, DecisionDraft, Draft, DraftToKeep, Rev};
/// Retry a draft save with the same request ID within [`crate::rpc::RETRY_WINDOW`]. The reply gives the current
/// draft and its chat revision so the editor can tell whether another device has replaced the edit.
#[rrpc::service]
pub trait ChatDrafts {
    #[subscription]
    fn composer(id: ChatId) -> State<KeptDraft, KeptDraft>;

    #[subscription]
    fn decision(id: ChatId, approval: ApprovalId) -> State<KeptDecision, KeptDecision>;

    /// An empty draft clears the composer. The hub keeps the last edit by device time, capped at the hub's clock.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn save_composer(
        id: ChatId,
        request: ClientRequestId,
        draft: DraftToKeep,
        typed_at_ms: i64,
    ) -> Command<Result<KeptDraft, ChatRefusal>>;

    /// `None` clears the answer. The hub leaves out secrets and ignores edits for a resolved request.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn save_decision(
        id: ChatId,
        request: ClientRequestId,
        approval: ApprovalId,
        draft: Option<DecisionDraft>,
    ) -> Command<Result<KeptDecision, ChatRefusal>>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptDraft {
    #[n(3)]
    pub id: ChatId,
    #[n(1)]
    pub rev: Rev,
    #[n(2)]
    pub draft: Draft,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptDecision {
    /// The editor can restore the draft only while this request still awaits an answer.
    #[n(5)]
    pub open: bool,
    #[n(3)]
    pub id: ChatId,
    #[n(4)]
    pub approval: ApprovalId,
    #[n(1)]
    pub rev: Rev,
    #[n(2)]
    pub draft: Option<DecisionDraft>,
}

impl rrpc::Apply<Self> for KeptDraft {
    fn apply(&mut self, next: Self, _: u64) -> rrpc::Result<()> {
        if next.id != self.id || next.rev < self.rev {
            return Err(rrpc::Error::Malformed);
        }
        *self = next;
        Ok(())
    }
}
impl rrpc::Apply<Self> for KeptDecision {
    fn validate(&self, _: u64) -> rrpc::Result<()> {
        if self.draft.as_ref().is_some_and(|draft| draft.approval_id != self.approval) {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, next: Self, through: u64) -> rrpc::Result<()> {
        next.validate(through)?;
        if next.id != self.id || next.approval != self.approval || next.rev < self.rev {
            return Err(rrpc::Error::Malformed);
        }
        *self = next;
        Ok(())
    }
}
