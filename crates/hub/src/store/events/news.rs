//! Only a newly recorded event can wake followers. An approval recorded with its answer
//! never goes through this path.
use protocol::capability::approvals::{Access, Asks};
use protocol::capability::calls::Call;
use protocol::computer::Asked;
use protocol::event::{EventBody, ExitReason, TurnOutcome};
use protocol::model::{ChatFailure, ChatNews, FailureKind, SessionStatus, StoppedBy};
use protocol::worker::reads::MOST_FAILURE_CHARS;
use rusqlite::Connection;

use super::super::follows::chats::{inform_on, preview};
use super::super::sessions::session_on;
use super::super::{Appended, StoreError};
use super::{SessionChange, TurnEdge};

#[derive(Default)]
pub(super) struct Change {
    turn: TurnEdge,
    interrupted: bool,
    stopped_by: Option<StoppedBy>,
    request_error: Option<String>,
}

impl Change {
    pub(super) fn of(change: Option<&SessionChange>) -> Self {
        let Some(change) = change else { return Self::default() };
        let Some(status) = &change.status else { return Self::default() };
        Self {
            turn: status.turn,
            interrupted: status.status == SessionStatus::Interrupted,
            stopped_by: change.stopped_by.clone(),
            request_error: change.request_error.clone(),
        }
    }

    fn turn_failure(&self, request_failed: bool, errors: &[String]) -> ChatFailure {
        let (kind, message) = if request_failed {
            (FailureKind::RequestFailed, self.request_error.as_ref())
        } else {
            (FailureKind::TurnError, errors.iter().find(|s| !s.trim().is_empty()))
        };
        failure(kind, message, None, None)
    }

    pub(super) fn tell(self, tx: &Connection, appended: &mut Appended) -> Result<(), StoreError> {
        let event = &appended.event;
        let id = &event.session_id;
        let before = event.seq.next();
        let ended = matches!(self.turn, TurnEdge::Ends(_));
        #[expect(
            clippy::wildcard_enum_match_arm,
            reason = "Only open requests, failed launches, interruptions and turn boundaries send news"
        )]
        let told = match &event.body {
            EventBody::QuestionAsked { question_id, questions, .. } => {
                inform_on(tx, id, || Ok(question_news(question_id, questions.len(), &questions[0].question.text)))?
            }
            EventBody::ApprovalRequested { approval_id, request, .. } if appended.approvals.is_some() => {
                inform_on(tx, id, || Ok(asked(approval_id, &request.asks)))?
            }
            EventBody::AgentExited { reason, code, signal, stderr_tail }
                if self.interrupted || *reason == ExitReason::StartFailed =>
            {
                inform_on(tx, id, || {
                    let kind = if *reason == ExitReason::StartFailed && session_on(tx, id)?.session.needs_an_account {
                        FailureKind::NoAccount
                    } else {
                        FailureKind::from(*reason)
                    };
                    let message = if *reason == ExitReason::StartFailed { stderr_tail.first() } else { None };
                    Ok(ChatNews::Failed {
                        get_transcript_before: None,
                        failure: failure(kind, message, *code, *signal),
                    })
                })?
            }
            _ if self.turn == TurnEdge::Ends(Some(TurnOutcome::Cancelled)) => inform_on(tx, id, || {
                Ok(ChatNews::TurnStopped {
                    get_transcript_before: before,
                    stopped_by: self.stopped_by.unwrap_or(StoppedBy::Unknown),
                })
            })?,
            EventBody::TurnEnded { outcome: TurnOutcome::Error, errors, request_failed, .. } if ended => {
                inform_on(tx, id, || {
                    Ok(ChatNews::Failed {
                        get_transcript_before: Some(before),
                        failure: self.turn_failure(*request_failed, errors),
                    })
                })?
            }
            body if ended => inform_on(tx, id, || {
                let recorded = matches!(body, EventBody::TurnEnded { only_compacted: false, .. });
                let tasks = session_on(tx, id)?.session.background_tasks;
                Ok(ChatNews::TurnEnded {
                    get_transcript_before: recorded.then_some(before),
                    background: tasks.into_iter().map(|t| t.kind).collect(),
                })
            })?,
            _ => return Ok(()),
        };
        appended.told.extend(told);
        Ok(())
    }
}

fn failure(kind: FailureKind, message: Option<&String>, exit_code: Option<i32>, signal: Option<i32>) -> ChatFailure {
    let message = message.map(|s| s.trim()).filter(|s| !s.is_empty());
    let omitted_chars = message.and_then(|s| s.chars().count().checked_sub(MOST_FAILURE_CHARS)).filter(|n| *n > 0);
    let message = message.map(|s| s.chars().take(MOST_FAILURE_CHARS).collect());
    ChatFailure { kind, message, omitted_chars, exit_code, signal }
}

fn question_news(id: &protocol::model::ApprovalId, question_count: usize, first: &str) -> ChatNews {
    let (first_question, omitted_chars) = preview(first);
    ChatNews::Asked { question_id: id.clone(), question_count, first_question, omitted_chars }
}

fn asked(id: &protocol::model::ApprovalId, asks: &Asks) -> ChatNews {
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
