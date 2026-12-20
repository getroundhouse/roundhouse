use client_core::Connection;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{ApprovalId, SessionId};

use super::test_daemon::{read_all, wait_until};

pub(crate) fn pending_approval(events: &[SessionEvent]) -> Option<ApprovalId> {
    let mut open = None;
    for event in events {
        match &event.body {
            EventBody::ApprovalRequested { approval_id, .. } => open = Some(approval_id.clone()),
            EventBody::ApprovalResolved { approval_id, .. } if open.as_ref() == Some(approval_id) => open = None,
            _ => {}
        }
    }
    open
}

pub(crate) fn wait_for_approval(client: &Connection, session_id: &SessionId) -> ApprovalId {
    let mut found = None;
    wait_until("an approval request", || {
        found = pending_approval(&read_all(client, session_id));
        found.is_some()
    });
    found.unwrap()
}

pub(crate) fn approve_plan(client: &Connection, session_id: &SessionId, approval: &ApprovalId) {
    let session = test_hub::listed_session(client, session_id);
    let asked = client.waiting_request(&session, approval).unwrap().expect("the plan waits");
    let approved = client_core::Approval::of(&asked.body).unwrap().approve();
    client.session_decide(session_id, approval, approved.expect("a plan takes a yes")).unwrap();
}
