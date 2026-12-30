use protocol::capability::approvals::Asks;
use protocol::capability::calls::Call;
use protocol::client::ApiError;
use protocol::computer::Asked;
use protocol::event::{EventBody, TaskKind, TurnOutcome};
use protocol::model::{ChatId, FollowOf, Proposal};
use protocol::worker::reads::{
    ApprovalRead, CallKind, ChatRead, ChatStanding, ChatStatus, ChatSummary, FailureKind, FailureRead, FollowRead,
    FollowTarget, MOST_CALL_CHARS, PendingRead, ProposalAt, QueuedRead, ReadChat, WaitKind,
};

use crate::hub::Hub;
use crate::store::scheduling::{Activity, Phase};
use crate::store::{AgentLog, Chat, Store, StoreError};

impl Hub {
    pub(in crate::hub::tools) async fn agent_chat(&self, ask: ReadChat) -> Result<ChatRead, ApiError> {
        let record = self.target_chat(ask.chat).await?;
        self.blocking(move |store| chat(store, record)).await
    }
}

fn chat(store: &Store, s: Chat) -> Result<ChatRead, StoreError> {
    let proposals: Vec<_> = store.pending_for_agent(&s.id)?.into_iter().map(pending).collect();
    let work = store.activity(&s.id)?;
    let waiting = approvals(store, &s, &work)?;
    let standing = standing(&s, &work);
    let failure = if standing.status == ChatStatus::Failed { Some(failed(store, &s, &work)?) } else { None };
    let queued = store
        .queued(&s.id)?
        .into_iter()
        .map(|q| QueuedRead {
            id: q.id,
            revision: q.revision,
            from: q.from,
            text: q.prompt.text,
            files: q.prompt.files.into_iter().map(|a| a.name).collect(),
            compaction: q.compaction.is_some(),
        })
        .collect();
    let follows = store
        .open_follows(&s.id)?
        .into_iter()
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
                FollowOf::Chat { chat } => FollowTarget::Chat { chat },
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

pub(super) fn status(s: &Chat, work: &Activity) -> ChatStatus {
    if !s.is_open() {
        return ChatStatus::Closed;
    }
    let phase = work.phase;
    if work.needs_account || matches!(phase, Phase::Idle | Phase::Background) && work.reply == Some(TurnOutcome::Error)
    {
        return ChatStatus::Failed;
    }
    match phase {
        Phase::Idle => ChatStatus::Idle,
        Phase::WaitingApproval => ChatStatus::Waiting,
        Phase::Background if work.background().iter().all(|kind| *kind == TaskKind::Wait) => ChatStatus::Idle,
        Phase::Background | Phase::Running => ChatStatus::Working,
        Phase::Interrupted => ChatStatus::Failed,
    }
}

impl Hub {
    pub(in crate::hub::tools) async fn tool_status(&self, id: ChatId) -> Result<ChatStatus, ApiError> {
        self.blocking(move |store| Ok(status(&store.chat(&id)?, &store.activity(&id)?))).await
    }
}

fn standing(s: &Chat, work: &Activity) -> ChatStanding {
    let status = status(s, work);
    ChatStanding {
        chat: s.id.clone(),
        title: s.title.clone(),
        agent: work.agent,
        status,
        closed_at_ms: s.closed_at_ms,
        queue_held: work.held(),
        resumes_on_tasks_end: work.phase == Phase::Background,
        cancelled: status == ChatStatus::Idle && work.reply == Some(TurnOutcome::Cancelled),
        background: work.background(),
    }
}

pub(super) fn summary(
    store: &Store,
    s: &Chat,
    work: &Activity,
    pending: Vec<ProposalAt>,
) -> Result<ChatSummary, StoreError> {
    let waits = approvals(store, s, work)?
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
    Ok(ChatSummary { standing: standing(s, work), waits, pending })
}

fn approvals(store: &Store, s: &Chat, work: &Activity) -> Result<Vec<ApprovalRead>, StoreError> {
    let mut waiting = Vec::new();
    for open in &work.approvals {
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
            waiting.push(ApprovalRead::ChatQuestions { id: group.question_id, questions: group.questions });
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

fn failed(store: &Store, s: &Chat, work: &Activity) -> Result<FailureRead, StoreError> {
    let mut f = FailureRead {
        kind: FailureKind::Unknown,
        message: None,
        exit_code: None,
        signal: None,
        interrupted: work.phase == Phase::Interrupted,
    };
    if work.needs_account {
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
