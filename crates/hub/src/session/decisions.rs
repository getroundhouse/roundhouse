use protocol::capability::Capabilities;
use protocol::capability::approvals::{Decision, Request};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::ApprovalId;

use super::LiveSession;

impl LiveSession {
    pub(super) async fn approval_request(&self, approval: &ApprovalId) -> Result<Request, ApiError> {
        let (id, asked) = (self.id.clone(), approval.clone());
        self.hub()?.blocking(move |store| store.approval_request(&id, &asked)).await?.ok_or_else(|| {
            ApiError::new(ErrorCode::Conflict, format!("no approval {approval} was asked for in this chat"))
        })
    }
}

/// Refuses a decision of a kind this build doesn't know, one that doesn't answer what was asked, as `Decision::answers`
/// says, or one the run that asked can't take. A run that has said no claims takes none.
pub(super) fn refusal(request: &Request, decision: &Decision, claims: Option<&Capabilities>) -> Option<ApiError> {
    if *decision == Decision::Unknown {
        return Some(ApiError::new(ErrorCode::Unsupported, "this hub doesn't know that kind of decision"));
    }
    if !decision.answers(request) {
        return Some(ApiError::new(ErrorCode::InvalidRequest, "that doesn't answer what the agent asked"));
    }
    let takes = claims.is_some_and(|claims| decision.allowed(claims));
    (!takes).then(|| ApiError::new(ErrorCode::Unsupported, "the agent that asked can't take that decision"))
}

impl LiveSession {
    /// Only the hub has this sender. Worker events and the agent's access mode cannot approve a project write.
    pub(crate) async fn approve_project(&self, id: ApprovalId, request: Request) -> Result<(), ApiError> {
        use protocol::event::{About, EventBody};
        let (send, answer) = tokio::sync::oneshot::channel();
        let asked = EventBody::ApprovalRequested {
            approval_id: id.clone(),
            request: Box::new(request),
            about: About::Itself,
            asked_by: None,
        };
        {
            let _order = self.recording.lock().await;
            self.record_in_order(super::Origin::Hub, asked, None, |state| {
                if state.agent.is_none() || !state.progress.status.in_turn() {
                    return Err(ApiError::new(ErrorCode::Conflict, "The agent is no longer working in this chat."));
                }
                Ok(super::record::Admitted::default())
            })
            .await?;
            self.state.lock().project_changes.insert(id.clone(), send);
        }
        let answer = tokio::time::timeout(protocol::worker::PROJECT_REVIEW, answer).await;
        if self.state.lock().project_changes.remove(&id).is_some() {
            self.record_or_log(super::Origin::Hub, crate::store::cancelled_approval(id)).await;
        }
        match answer {
            Ok(Ok(true)) => Ok(()),
            Ok(Ok(false)) => {
                Err(ApiError::new(ErrorCode::Conflict, "The person declined the change. Do not retry it."))
            }
            _ => Err(ApiError::new(
                ErrorCode::Conflict,
                "The request expired or was cancelled. The script was not saved.",
            )),
        }
    }

    pub(super) async fn decide_project(&self, id: ApprovalId, decision: Decision) -> Result<(), ApiError> {
        use protocol::capability::approvals::Remember;
        let allow = match decision {
            Decision::Allow { remember: Remember::Once } => true,
            Decision::Deny { keep: None, .. } => false,
            Decision::Allow { .. }
            | Decision::Deny { .. }
            | Decision::Answer { .. }
            | Decision::ApprovePlan { .. }
            | Decision::KeepPlanning { .. }
            | Decision::Grant { .. }
            | Decision::Respond(_)
            | Decision::Unknown => return Err(ApiError::new(ErrorCode::InvalidRequest, "Decide this change once.")),
        };
        let _order = self.recording.lock().await;
        let resolved = protocol::event::EventBody::ApprovalResolved {
            approval_id: id.clone(),
            decision: Some(Box::new(decision)),
            by_setting: false,
        };
        self.record_in_order(super::Origin::Hub, resolved, None, |state| {
            if state.agent.is_none()
                || !state.progress.approvals.contains_key(&id)
                || !state.project_changes.contains_key(&id)
            {
                return Err(ApiError::new(ErrorCode::Conflict, "This project change is no longer waiting."));
            }
            Ok(super::record::Admitted::default())
        })
        .await?;
        if let Some(answer) = self.state.lock().project_changes.remove(&id) {
            let _ = answer.send(allow);
        }
        Ok(())
    }
}
