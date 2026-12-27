use protocol::capability::approvals::Asks;
use protocol::capability::calls::Call;
use protocol::client::ApiError;
use protocol::computer::Asked;
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::{FollowOf, Proposal, Session, SessionStatus};
use protocol::worker::reads::{
    ApprovalRead, CallKind, ChatRead, ChatStanding, ChatStatus, ChatSummary, FailureKind, FailureRead, FollowRead,
    FollowTarget, MOST_CALL_CHARS, PendingRead, ProposalAt, QueuedRead, ReadChat, WaitKind,
};

use crate::hub::Hub;
use crate::store::{AgentLog, Store, StoreError};

impl Hub {
    pub(in crate::hub::tools) async fn agent_chat(&self, ask: ReadChat) -> Result<ChatRead, ApiError> {
        let session = self.target_chat(ask.chat).await?;
        self.blocking(move |store| chat(store, session)).await
    }
}

fn chat(store: &Store, s: Session) -> Result<ChatRead, StoreError> {
    let proposals: Vec<_> = store.pending_for_agent(&s.id)?.into_iter().map(pending).collect();
    let waiting = approvals(store, &s)?;
    let standing = standing(&s);
    let failure = if standing.status == ChatStatus::Failed { Some(failed(store, &s)?) } else { None };
    let queued = s
        .queued
        .into_iter()
        .map(|q| QueuedRead {
            id: q.client_msg_id,
            from: q.from,
            text: q.prompt.text,
            files: q.prompt.files.into_iter().map(|a| a.name).collect(),
            compaction: q.compaction.is_some(),
        })
        .collect();
    let follows = s
        .follows
        .into_iter()
        .filter(|f| f.ended.is_none())
        .map(|f| {
            let target = match f.of {
                FollowOf::PullRequests(pr) => FollowTarget::PullRequests {
                    numbers: pr.watch.as_ref().map_or_else(
                        || vec![pr.number],
                        |w| w.numbers().into_iter().map(protocol::model::PullRequestNumber::get).collect(),
                    ),
                    until: pr.until,
                    deadline_ms: pr.watch.and_then(|w| w.deadline_at_ms),
                },
                FollowOf::Start { workspace } => FollowTarget::Start { workspace },
                FollowOf::Chat { session } => FollowTarget::Chat { session },
                FollowOf::Unknown => FollowTarget::Unknown,
            };
            FollowRead { follow: f.id, target }
        })
        .collect();
    Ok(ChatRead {
        workspace: s.workspace_id,
        standing,
        started_by: s.started_by,
        waiting,
        proposals,
        queued,
        follows,
        failure,
    })
}

fn pending(p: Proposal) -> PendingRead {
    let previous = p.revisions.into_iter().rev().find_map(|r| r.response.map(|response| (r.number, response)));
    PendingRead {
        at: ProposalAt { proposal: p.id, revision: p.current.number },
        proposed: p.current.proposed,
        changed: p.current.changed,
        previous,
    }
}

pub(in crate::hub::tools) fn status(s: &Session) -> ChatStatus {
    if !s.is_open() {
        ChatStatus::Closed
    } else if s.turn_failed() || s.needs_an_account {
        ChatStatus::Failed
    } else {
        match s.status {
            SessionStatus::Idle => ChatStatus::Idle,
            SessionStatus::WaitingApproval => ChatStatus::Waiting,
            SessionStatus::Background if s.status.only_waits(&s.background_tasks) => ChatStatus::Idle,
            SessionStatus::Background | SessionStatus::Running => ChatStatus::Working,
            SessionStatus::Interrupted => ChatStatus::Failed,
            SessionStatus::Unknown => ChatStatus::Unknown,
        }
    }
}

fn standing(s: &Session) -> ChatStanding {
    let status = status(s);
    ChatStanding {
        chat: s.id.clone(),
        title: s.title.clone(),
        agent: s.agent,
        status,
        closed_at_ms: s.closed_at_ms,
        queue_held: s.queue_held,
        resumes_on_tasks_end: s.status == SessionStatus::Background,
        cancelled: status == ChatStatus::Idle && s.reply_outcome == Some(TurnOutcome::Cancelled),
        background: s.background_tasks.iter().map(|t| t.kind).collect(),
    }
}

pub(super) fn summary(store: &Store, s: &Session, pending: Vec<ProposalAt>) -> Result<ChatSummary, StoreError> {
    let waits = approvals(store, s)?
        .into_iter()
        .map(|a| match a {
            ApprovalRead::ChatQuestions { .. } | ApprovalRead::Questions { .. } => WaitKind::Questions,
            ApprovalRead::Plan { .. } => WaitKind::Plan,
            ApprovalRead::Call { call, .. } => WaitKind::Call { call },
            ApprovalRead::Network { .. } => WaitKind::Network,
            ApprovalRead::Access { .. } => WaitKind::Access,
            ApprovalRead::Server { .. } => WaitKind::Server,
            ApprovalRead::Unknown => WaitKind::Unknown,
        })
        .collect();
    Ok(ChatSummary { standing: standing(s), waits, pending })
}

fn approvals(store: &Store, s: &Session) -> Result<Vec<ApprovalRead>, StoreError> {
    let mut waiting = Vec::new();
    for open in &s.open_approvals {
        let event = store.read_events(&s.id, open.seq, 1, u64::MAX, false)?.pop();
        let Some(EventBody::ApprovalRequested { approval_id, request, .. }) =
            event.filter(|e| e.seq == open.seq).map(|e| e.body)
        else {
            waiting.push(ApprovalRead::Unknown);
            continue;
        };
        if approval_id != open.approval_id {
            waiting.push(ApprovalRead::Unknown);
            continue;
        }
        waiting.push(match request.asks {
            Asks::Questions { questions } => ApprovalRead::Questions { id: approval_id, questions },
            Asks::Plan { plan, file } => ApprovalRead::Plan { plan, file },
            Asks::Network { host, .. } => ApprovalRead::Network { host },
            Asks::Access { access } => ApprovalRead::Access { access },
            Asks::Server(r) => ApprovalRead::Server { server: r.server.to_string(), message: r.message },
            Asks::Call { call } => description(&call),
            Asks::Computer { request } => match &request.asked {
                Asked::Run { command, .. } => ApprovalRead::Call {
                    call: CallKind::Command,
                    what: command.chars().take(MOST_CALL_CHARS).collect(),
                },
                Asked::Unknown => ApprovalRead::Unknown,
            },
            Asks::Unknown => ApprovalRead::Unknown,
        });
    }
    if s.is_open() {
        for group in store.open_questions(&s.id)? {
            if group.queued_reply(&s.queued).is_none() {
                waiting.push(ApprovalRead::ChatQuestions { id: group.question_id, questions: group.questions });
            }
        }
    }
    Ok(waiting)
}

fn description(call: &Call) -> ApprovalRead {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only explicitly recognized calls can disclose any part of their input"
    )]
    let (call, what) = match call {
        Call::Command(c) => (CallKind::Command, c.command.as_str()),
        Call::Write(w) => (CallKind::Change, w.path.as_str()),
        Call::Edit(e) => (CallKind::Change, e.path.as_str()),
        Call::Patch(_) | Call::NotebookEdit(_) => (CallKind::Change, "Change files"),
        Call::Fetch(f) => (CallKind::Fetch, f.url.as_str()),
        Call::Mcp { tool, .. } => (CallKind::Tool, tool.as_str()),
        Call::Other { tool, .. } => (CallKind::Other, tool.as_str()),
        Call::Unknown => (CallKind::Unknown, "Unknown request"),
        _ => (CallKind::Other, "Run a tool"),
    };
    ApprovalRead::Call { call, what: what.chars().take(MOST_CALL_CHARS).collect() }
}

fn failed(store: &Store, s: &Session) -> Result<FailureRead, StoreError> {
    let mut f = FailureRead {
        kind: FailureKind::Unknown,
        message: None,
        exit_code: None,
        signal: None,
        interrupted: s.status == SessionStatus::Interrupted,
    };
    if s.needs_an_account {
        f.kind = FailureKind::NoAccount;
        return Ok(f);
    }
    let mut request = false;
    store.visit_agent_log(&s.id, AgentLog::Failure, |e| {
        #[expect(clippy::wildcard_enum_match_arm, reason = "only these events can explain a failure")]
        match e.body {
            EventBody::AgentExited { reason, code, signal, stderr_tail } if f.interrupted => {
                f.kind = FailureKind::from(reason);
                f.exit_code = code;
                f.signal = signal;
                f.message = stderr_tail.into_iter().rev().find(|s| !s.trim().is_empty());
            }
            EventBody::TurnEnded { errors, request_failed, .. } => {
                if request || f.interrupted {
                    return false;
                }
                f.message = errors.into_iter().next();
                if request_failed {
                    request = true;
                    f.kind = FailureKind::RequestFailed;
                    return true;
                }
                f.kind = FailureKind::TurnError;
            }
            EventBody::RequestFailed { subagent: None, failure, .. } if request => {
                f.message = Some(failure.message);
            }
            _ => return true,
        }
        false
    })?;
    Ok(f)
}
