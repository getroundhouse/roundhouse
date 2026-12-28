//! What a followed chat's worker reports, as news for the chats following it.

use protocol::capability::approvals::{Access, Asks};
use protocol::capability::calls::Call;
use protocol::capability::turns::OwnTurn;
use protocol::computer::Asked;
use protocol::event::{AgentTask, EventBody, ExitReason, TaskKind, TurnOutcome};
use protocol::model::{ApprovalId, ChatFailure, ChatNews, EndedWait, FailureKind, Seq, SessionId, StoppedBy};
use protocol::worker::reads::MOST_FAILURE_CHARS;
use protocol::worker::sessions::{PromptFailure, TurnEnd, WorkerEvent};
use rusqlite::{Transaction, params};

use super::super::{Judged, OneValue, StoreError};
use super::chats::{inform_on, preview};
use super::follow_rows::follow_by_call;
use crate::scheduling::SessionControl;

/// Tells the chat's followers of `event`, whose entry in its log is `seq`. `before` is whether the chat could start
/// work until then, and `tasks` is what its agent has in the background.
///
/// An exit or an `ExecutionChanged` is news only when it cut work short, which the caller knows.
pub(in crate::store) fn reported_on(
    tx: &Transaction<'_>,
    chat: &SessionId,
    at_ms: i64,
    before: &SessionControl,
    event: &WorkerEvent,
    seq: Seq,
    tasks: &[AgentTask],
) -> Result<Judged, StoreError> {
    let after = seq.next();
    let stopping = match before {
        SessionControl::Stopping { by, .. } => Some(by.clone()),
        SessionControl::Active | SessionControl::Failed { .. } | SessionControl::Stopped => None,
    };
    let chat_stopping = stopping.is_some();
    let stopped = || {
        let stopped_by = stopping.unwrap_or(StoppedBy::Unknown);
        Ok(ChatNews::TurnStopped { get_transcript_before: after, stopped_by })
    };
    match event {
        WorkerEvent::TurnEnded { end, .. } if end.outcome == TurnOutcome::Cancelled => {
            inform_on(tx, chat, at_ms, stopped)
        }
        WorkerEvent::TurnEnded { end, .. } if end.outcome == TurnOutcome::Error => inform_on(tx, chat, at_ms, || {
            Ok(ChatNews::Failed { get_transcript_before: Some(after), failure: turn_failure(tx, chat, end)? })
        }),
        WorkerEvent::TurnEnded { end, .. } => inform_on(tx, chat, at_ms, || {
            Ok(ChatNews::TurnEnded {
                get_transcript_before: (!end.only_compacted).then_some(after),
                background: tasks.iter().map(|task| task.kind).collect(),
            })
        }),
        WorkerEvent::RunExited { .. } | WorkerEvent::ExecutionChanged(_) if chat_stopping => {
            inform_on(tx, chat, at_ms, stopped)
        }
        WorkerEvent::RunExited { requested, exit, .. } => inform_on(tx, chat, at_ms, || {
            let reason = if *requested { ExitReason::Requested } else { ExitReason::Unexpected };
            Ok(failed(failure(reason.into(), None, exit.code, exit.signal)))
        }),
        WorkerEvent::ExecutionChanged(_) => {
            inform_on(tx, chat, at_ms, || Ok(failed(failure(FailureKind::WorkerLost, None, None, None))))
        }
        WorkerEvent::PromptFailed { failure: PromptFailure::Launch(cause), .. } if !chat_stopping => {
            inform_on(tx, chat, at_ms, || {
                let query = "SELECT needs_an_account FROM chat_execution WHERE chat_id = ?";
                let needs_an_account: bool = tx.query_row(query, [chat.as_str()], OneValue::read)?;
                let kind = if needs_an_account { FailureKind::NoAccount } else { FailureKind::StartFailed };
                Ok(failed(failure(kind, Some(cause), None, None)))
            })
        }
        WorkerEvent::PromptFailed { .. }
        | WorkerEvent::Said { .. }
        | WorkerEvent::Reported { .. }
        | WorkerEvent::ControlCompleted { .. }
        | WorkerEvent::PromptAccepted { .. }
        | WorkerEvent::PromptBlocked { .. }
        | WorkerEvent::Stopped
        | WorkerEvent::StopFailed { .. }
        | WorkerEvent::ConversationOpened { .. }
        | WorkerEvent::Outstanding { .. }
        | WorkerEvent::GoalChanged { .. }
        | WorkerEvent::OutputLost
        | WorkerEvent::EndRunCompleted { .. } => Ok(Judged::default()),
    }
}

/// Puts the hub's record of each wait on the turn that says it ended, in place of what the agent said of it, since the
/// agent heard only the tool's answer.
pub(in crate::store) fn waits_on(
    tx: &Transaction<'_>,
    chat: &SessionId,
    body: &mut EventBody,
) -> Result<(), StoreError> {
    let EventBody::OwnTurn(OwnTurn::TaskEnded { ended }) = body else { return Ok(()) };
    for ended in ended {
        let call = ended.task.call.as_ref().filter(|_| ended.task.kind == TaskKind::Wait);
        let follow = call.map(|call| follow_by_call(tx, chat, call)).transpose()?.flatten();
        ended.wait = follow.as_ref().map(EndedWait::from);
    }
    Ok(())
}

/// Tells the chat's followers that its agent waits for an answer, if that's what `body` says.
pub(in crate::store) fn asked_on(
    tx: &Transaction<'_>,
    chat: &SessionId,
    at_ms: i64,
    body: &EventBody,
) -> Result<Judged, StoreError> {
    if let EventBody::QuestionAsked { question_id, questions, .. } = body
        && let [first, ..] = questions.as_slice()
    {
        return inform_on(tx, chat, at_ms, || Ok(question_news(question_id, questions.len(), &first.question.text)));
    }
    if let EventBody::ApprovalRequested { approval_id, request, .. } = body {
        return inform_on(tx, chat, at_ms, || Ok(asked(approval_id, &request.asks)));
    }
    Ok(Judged::default())
}

fn failed(failure: ChatFailure) -> ChatNews {
    ChatNews::Failed { get_transcript_before: None, failure }
}

fn turn_failure(tx: &Transaction<'_>, chat: &SessionId, end: &TurnEnd) -> Result<ChatFailure, StoreError> {
    if !end.request_failed {
        let error = end.errors.iter().find(|error| !error.trim().is_empty());
        return Ok(failure(FailureKind::TurnError, error, None, None));
    }
    // The turn that ended had this one, since only a turn whose request failed says so.
    let message: Option<String> =
        tx.prepare_cached(REQUEST_ERROR)?.query_row(params![chat.as_str()], OneValue::read)?;
    Ok(failure(FailureKind::RequestFailed, message.as_ref(), None, None))
}

const REQUEST_ERROR: &str = "SELECT (SELECT json_extract(body, '$.failure.message') FROM events
    WHERE session_id = ?1 AND kind = 'request_failed' AND subagent IS NULL ORDER BY seq DESC LIMIT 1)";

fn failure(kind: FailureKind, message: Option<&String>, exit_code: Option<i32>, signal: Option<i32>) -> ChatFailure {
    let message = message.map(|s| s.trim()).filter(|s| !s.is_empty());
    let omitted_chars = message.and_then(|s| s.chars().count().checked_sub(MOST_FAILURE_CHARS)).filter(|n| *n > 0);
    let message = message.map(|s| s.chars().take(MOST_FAILURE_CHARS).collect());
    ChatFailure { kind, message, omitted_chars, exit_code, signal }
}

fn question_news(id: &ApprovalId, question_count: usize, first: &str) -> ChatNews {
    let (first_question, omitted_chars) = preview(first);
    ChatNews::Asked { question_id: id.clone(), question_count, first_question, omitted_chars }
}

fn asked(id: &ApprovalId, asks: &Asks) -> ChatNews {
    let what = match asks {
        Asks::Questions { questions } if !questions.is_empty() => {
            return question_news(id, questions.len(), &questions[0].text);
        }
        Asks::Plan { plan, .. } => {
            let title = plan
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .and_then(|line| line.strip_prefix("# "))
                .map(str::trim)
                .filter(|heading| !heading.is_empty())
                .map(|heading| preview(heading).0);
            return ChatNews::PlanWaiting { title };
        }
        Asks::Network { host, .. } => format!("to let it reach {host}"),
        Asks::Server(r) => format!("to answer {}: {}", r.server, r.message),
        Asks::Access { access } => match access.as_slice() {
            [Access::Read { path }] => format!("to let it read {path}"),
            [Access::Write { path }] => format!("to let it write to {path}"),
            [Access::Network] => "to allow network access".into(),
            _ => "to approve access".into(),
        },
        Asks::Call { call } => permission(call),
        Asks::Computer { request } => match &request.asked {
            Asked::Run { on, command, .. } => format!("to run `{command}` on {}", on.name),
            Asked::Unknown => "to answer a request".into(),
        },
        Asks::Unknown | Asks::Questions { .. } => "to answer a request".into(),
    };
    let (what, omitted_chars) = preview(&what);
    ChatNews::PermissionRequested { what, omitted_chars }
}

fn permission(call: &Call) -> String {
    #[expect(clippy::wildcard_enum_match_arm, reason = "Only these calls have a short public description")]
    match call {
        Call::Command(c) => format!("to run {}", c.command),
        Call::Write(w) => format!("to let it write to {}", w.path),
        Call::Edit(e) => format!("to let it edit {}", e.path),
        Call::Fetch(f) => format!("to let it reach {}", f.url),
        Call::Mcp { tool, .. } | Call::Other { tool, .. } => format!("to run {tool}"),
        _ => "to approve a tool call".into(),
    }
}
