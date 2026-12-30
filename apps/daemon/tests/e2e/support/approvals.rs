use client_core::Connection;
use protocol::capability::approvals::Decision;
use protocol::capability::asking::PlanContext;
use protocol::client::chat_controls::{Answer, ChatControlsClient};
use protocol::client::chats::ChatRefusal;
use protocol::event::{ChatEvent, EventBody};
use protocol::model::{ApprovalId, ChatId};

pub(crate) fn pending_approval(events: &[ChatEvent]) -> Option<ApprovalId> {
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

pub(crate) fn wait_for_approval(client: &Connection, chat_id: &ChatId) -> ApprovalId {
    waiting::thread::wait_ok(|| {
        test_hub::open_approvals(client, chat_id).into_iter().next().ok_or("waiting for an approval request")
    })
}

pub(crate) fn answer_approval(
    client: &Connection,
    chat: &ChatId,
    approval: &ApprovalId,
    decision: Decision,
) -> Result<(), ChatRefusal> {
    let answer = Answer { id: chat.clone(), approval: approval.clone(), decision };
    client.send(|api: ChatControlsClient| api.answer_approval(answer)).wait().unwrap()
}

pub(crate) fn approve_plan(client: &Connection, chat_id: &ChatId, approval: &ApprovalId) {
    let decision = Decision::ApprovePlan { context: PlanContext::Kept };
    answer_approval(client, chat_id, approval, decision).unwrap();
}
