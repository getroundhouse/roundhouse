use protocol::capability::Capabilities;
use protocol::capability::approvals::{Decision, Request};
use protocol::client::{ApiError, ErrorCode};

/// Refuses a decision of a kind this build doesn't know, one that doesn't answer what was asked, as `Decision::answers`
/// says, or one the run that asked can't take. A run that has said no claims takes none.
pub(crate) fn refusal(request: &Request, decision: &Decision, claims: Option<&Capabilities>) -> Option<ApiError> {
    if *decision == Decision::Unknown {
        return Some(ApiError::new(ErrorCode::Unsupported, "this hub doesn't know that kind of decision"));
    }
    if !decision.answers(request) {
        return Some(ApiError::new(ErrorCode::InvalidRequest, "that doesn't answer what the agent asked"));
    }
    let takes = claims.is_some_and(|claims| decision.allowed(claims));
    (!takes).then(|| ApiError::new(ErrorCode::Unsupported, "the agent that asked can't take that decision"))
}
