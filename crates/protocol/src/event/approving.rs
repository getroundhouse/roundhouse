use super::EventBody;
use crate::capability::approvals::Request;
use crate::model::ApprovalId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalChange<'a> {
    /// Waits on the person from then until it closes.
    Opens { approval_id: &'a ApprovalId, request: &'a Request },
    /// Whoever decided it, or nobody, when it was cancelled.
    Closes(&'a ApprovalId),
}

impl ApprovalChange<'_> {
    pub fn approval_id(&self) -> &ApprovalId {
        match self {
            ApprovalChange::Opens { approval_id, .. } | ApprovalChange::Closes(approval_id) => approval_id,
        }
    }
}

impl EventBody {
    /// The hub, a client and an agent's adapter all keep what's open by this.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only `ApprovalRequested` and `ApprovalResolved` open or close an approval"
    )]
    pub fn approval_change(&self) -> Option<ApprovalChange<'_>> {
        match self {
            EventBody::ApprovalRequested { approval_id, request, .. } => {
                Some(ApprovalChange::Opens { approval_id, request })
            }
            EventBody::ApprovalResolved { approval_id, .. } => Some(ApprovalChange::Closes(approval_id)),
            _ => None,
        }
    }
}
