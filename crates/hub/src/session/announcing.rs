use std::sync::Arc;

use protocol::client::HubNotice;
use protocol::event::EventBody;
use protocol::model::{RecordKey, SubagentId};
use tracing::error;

use super::LiveSession;
use crate::hub::Hub;
use crate::store::{Appended, QuestionChange};

impl LiveSession {
    /// Tells clients of the session as `appended` left it, when it `changed` its status or more, of when the person
    /// was last active in its workspace, and of the accounts it used.
    pub(super) async fn announce_recorded(&self, hub: &Arc<Hub>, appended: &[&Appended], changed: bool) {
        let by_the_person = appended.iter().any(|appended| appended.by_the_person);
        // A prompt sent while the agent works changes no status, but it does change when the person was last active.
        // The feed leaves out a copy whose revision didn't move, so one that took none costs only the read.
        if (changed || by_the_person || changed_beside_status(appended))
            && let Err(e) = self.announce(hub).await
        {
            error!(
                name: "session.status_untold",
                session_id = %self.id,
                error = %e,
                "Couldn't announce a change of status"
            );
        }
        if by_the_person {
            hub.announce_workspace(&self.workspace_id).await;
        }
        for item in appended {
            if let Some(account) = &item.account {
                hub.notify(HubNotice::Account(account.clone()));
            }
            if let Some(change) = &item.question {
                hub.notify(match change {
                    QuestionChange::Opened(open) => HubNotice::OpenQuestion(*open.clone()),
                    QuestionChange::Answered { question_id, rev } => {
                        let record =
                            RecordKey::OpenQuestion { session_id: self.id.clone(), question_id: question_id.clone() };
                        HubNotice::Removed { record, rev: *rev }
                    }
                });
            }
        }
    }

    pub(super) async fn tell_subagents(&self, hub: &Hub, appended: &[&Appended]) {
        let subagents: Vec<SubagentId> = appended.iter().flat_map(|appended| appended.subagents.clone()).collect();
        if !subagents.is_empty()
            && let Err(e) = hub.announce_subagents(self.id.clone(), subagents).await
        {
            error!(
                name: "session.subagent_untold",
                session_id = %self.id,
                error = %e,
                "Couldn't announce a change to a subagent"
            );
        }
    }
}

/// A question answered while another is open changes no status, but it takes any answer being typed to it. What the
/// agent waits on and has yet to take are on the record too, and a run's exit takes its claims off the record whatever
/// else it changes.
fn changed_beside_status(appended: &[&Appended]) -> bool {
    appended.iter().any(|appended| {
        matches!(appended.event.body, EventBody::ApprovalResolved { .. })
            || appended.untaken.is_some()
            || appended.approvals.is_some()
            || appended.dequeued
            || appended.claims_taken_off.is_some()
    })
}
