use protocol::capability::turns::OwnTurn;
use protocol::client::reader::{Approval, Background, Body, Delivery, Invocation, Item, Reply, Request};
use protocol::event::{ContentBlock, EventBody, TaskChange, TaskOutcome};
use protocol::model::{PromptFrom, SentQuestionReply, TaskId};

use super::{Link, command};
use crate::{Role, placement};

#[expect(clippy::wildcard_enum_match_arm, reason = "only these two events can report an outcome")]
pub fn outcome(event: &EventBody, member: usize, task: &TaskId) -> Option<TaskOutcome> {
    match event {
        EventBody::TaskChanged { task: id, change: TaskChange::Ended, outcome, .. } if member == 0 && id == task => {
            *outcome
        }
        EventBody::OwnTurn(OwnTurn::TaskEnded { ended }) => {
            ended.get(member).filter(|end| &end.task.id == task).map(|end| end.outcome)
        }
        _ => None,
    }
}

/// Apply resolved links in source order, before clipping any text.
pub fn apply(item: &mut Item, links: &[Link<'_>]) {
    for link in links {
        match link.role {
            Role::Answer => answer(item, link),
            Role::Command => command::apply(item, link),
            Role::SaidIn => said_in(item, link),
            Role::Goal => {
                if let (Body::GoalBlocked { resolution, .. }, EventBody::GoalResolved { blocked, resolution: resolved }) =
                    (&mut item.body, link.event)
                    && *blocked == item.order.id.seq
                {
                    *resolution = Some(*resolved);
                }
            }
            Role::Resolution => resolution(item, link),
            Role::Request => request(item, link),
            Role::Denial => {
                if let Some(request) = &mut item.request {
                    request.denial_shown = true;
                }
            }
            Role::Dropped => {
                if let (Some(ContentBlock::Call { id, .. }), EventBody::ToolCallDropped { tool_use_id }) =
                    (item.block(), link.event)
                    && id == tool_use_id
                {
                    item.dropped = Some(link.source.seq);
                }
            }
            Role::Result => result(item, link),
            Role::Task | Role::Outcome => background(item, link),
            Role::Launch | Role::Restart | Role::Cause => start(item, link),
            Role::Report => end(item, link),
        }
    }
    // Only the latest invocation has a report passage. Copy its text once all restarts are known.
    if let Some(latest) = item.invocations.last_mut()
        && let Some(end) = latest.end
        && let Some(link) = links.iter().rev().find(|link| link.source == end && link.role == Role::Report)
        && let EventBody::SubagentEnded { report, .. } = link.event
    {
        latest.report.clone_from(report);
    }
}

fn said_in(item: &mut Item, link: &Link<'_>) {
    let EventBody::RequestFailed { again, failure: next, .. } = link.event else { return };
    let seq = item.order.id.seq;
    let said = if let Body::RequestFailed { failure, .. } = &item.body {
        again.is_some_and(|again| again.previous == seq) && failure == next
    } else {
        matches!(item.body, Body::OwnTurn(_) | Body::TurnEnded { .. })
    };
    if said {
        item.said_in = Some(link.source.seq);
    }
}

fn result(item: &mut Item, link: &Link<'_>) {
    let Some(ContentBlock::Call { id, .. }) = item.block() else { return };
    let (EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. }) = link.event else { return };
    let Ok(member) = usize::try_from(link.source.member) else { return };
    let Some(ContentBlock::CallResult { tool_use_id, output, is_error, denied, images }) = blocks.get(member) else {
        return;
    };
    if id == tool_use_id && link.source > item.order.id {
        item.reply = Some(Box::new(Reply {
            source: link.source,
            output: output.clone(),
            is_error: *is_error,
            denied: denied.clone(),
            images: images.clone(),
        }));
    }
}

fn background(item: &mut Item, link: &Link<'_>) {
    let Some(task) = link.task else { return };
    let background = item.background.get_or_insert_with(|| Background { task: task.clone(), outcome: None });
    if link.role == Role::Outcome
        && background.task == *task
        && let Ok(member) = usize::try_from(link.source.member)
    {
        background.outcome = outcome(link.event, member, task);
    }
}

fn start(item: &mut Item, link: &Link<'_>) {
    let Some(child) = link.event.subagent_started() else { return };
    if link.child.is_some_and(|id| *id != child) {
        return;
    }
    if let Some(previous) = item.invocations.last_mut() {
        previous.report = None;
    }
    item.invocations.push(Invocation {
        child,
        start: link.source,
        end: None,
        report: None,
        outcome: None,
        cause: link.role == Role::Cause,
    });
}

fn end(item: &mut Item, link: &Link<'_>) {
    let EventBody::SubagentEnded { subagent, outcome, .. } = link.event else { return };
    if let Some(invocation) = item.invocations.iter_mut().rev().find(|turn| turn.child == *subagent) {
        invocation.end = Some(link.source);
        invocation.outcome = Some(*outcome);
    }
}

fn resolution(item: &mut Item, link: &Link<'_>) {
    let Body::ApprovalRequested { approval_id, .. } = &item.body else { return };
    if let EventBody::ApprovalResolved { approval_id: id, decision, by_setting } = link.event
        && id == approval_id
    {
        item.approval =
            Some(Box::new(Approval { source: link.source, decision: decision.clone(), by_setting: *by_setting }));
    }
}

fn request(item: &mut Item, link: &Link<'_>) {
    let Body::ApprovalResolved { approval_id, .. } = &item.body else { return };
    if let EventBody::ApprovalRequested { approval_id: id, request, asked_by, .. } = link.event
        && id == approval_id
    {
        item.request =
            Some(Box::new(Request { asks: request.asks.clone(), asked_by: asked_by.clone(), denial_shown: false }));
    }
}

fn answer(item: &mut Item, link: &Link<'_>) {
    let Body::QuestionAsked { question_id, reply, withdrawn, .. } = &mut item.body else { return };
    if let EventBody::QuestionWithdrawn { question_id: id, asked, why } = link.event
        && id == question_id
        && *asked == item.order.id.seq
    {
        *withdrawn = Some(why.clone());
        *reply = None;
        item.delivery = Delivery::Unreported;
        item.unconfirmed = None;
    }
    if let EventBody::UserPrompt { from: PromptFrom::QuestionReply { asked, question_id: id, reply: sent, .. }, .. } =
        link.event
        && id == question_id
        && *asked == item.order.id.seq
    {
        *withdrawn = None;
        item.delivery = placement::delivery(link.settled);
        item.unconfirmed = placement::unconfirmed(link.settled);
        *reply = (!matches!(item.delivery, Delivery::Dropped(_)))
            .then(|| Box::new(SentQuestionReply { prompt: link.source.seq, reply: *sent.clone() }));
    }
}
