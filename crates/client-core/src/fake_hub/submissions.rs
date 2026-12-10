//! Replies to client submissions when [`World::accept_submissions`] is set, so UI tests of what the window sends
//! don't need a real hub.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::client::comments::CommentAdd;
use protocol::client::conversation::{SessionConversationEnd, SessionConversationStart};
use protocol::client::drafts::{NewWorkspaceDraftKeep, SessionDecisionDraft, SessionDraft, WorkspaceCommentDraft};
use protocol::client::new_workspace::{NewWorkspaceCreate, NewWorkspaceMade};
use protocol::client::proposals::ProposalAnswer;
use protocol::client::queue::SessionQueue;
use protocol::client::sessions::SessionCreate;
use protocol::client::{ApiError, ClientResponse, ErrorCode};
use protocol::model::{
    ClientDevice, DiffComment, DiffSide, Draft, InstanceId, Interaction, NewWorkspaceDraft, Proposal, QueuedPrompt,
    Rev, Seq, Session, SessionId, Workspace, WorkspaceId,
};
use protocol::prompt::{Prompt, PromptFrom};

use super::following::not_found;
use super::serve::{Answer, Outcome, read_only};
use super::world::{NOW_MS, World};

#[derive(Default)]
pub(super) struct Submissions {
    next_change: AtomicU64,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    workspaces: HashMap<WorkspaceId, Workspace>,
    sessions: HashMap<SessionId, Session>,
    new_workspace_draft: Option<NewWorkspaceDraft>,
}

impl Submissions {
    fn next(&self) -> u64 {
        self.next_change.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(super) fn session(&self, id: &SessionId) -> Option<Session> {
        self.state.lock().sessions.get(id).cloned()
    }

    pub(super) fn workspace(&self, id: &WorkspaceId) -> Option<Workspace> {
        self.state.lock().workspaces.get(id).cloned()
    }

    pub(super) fn sessions_of(&self, workspace: &WorkspaceId) -> Vec<Session> {
        self.state.lock().sessions.values().filter(|s| &s.workspace_id == workspace).cloned().collect()
    }
}

impl World {
    pub(super) fn next_rev(&self) -> Rev {
        Rev::new(self.listed_at.get() + self.submissions.next())
    }

    pub(super) fn has_workspace(&self, id: &WorkspaceId) -> bool {
        self.workspaces.iter().any(|w| &w.id == id) || self.submissions.workspace(id).is_some()
    }

    pub(super) fn workspace_by_id(&self, id: &WorkspaceId) -> Result<Workspace, ApiError> {
        if let Some(workspace) = self.submissions.workspace(id) {
            return Ok(workspace);
        }
        self.workspaces.iter().find(|w| &w.id == id).cloned().ok_or_else(|| not_found("workspace"))
    }
}

fn accepted(world: &World) -> Result<(), ApiError> {
    world.accept_submissions.then_some(()).ok_or_else(|| read_only("change anything"))
}

pub(super) fn prompt_recorded(world: &World) -> Answer {
    accepted(world)?;
    Ok(Outcome::reply(ClientResponse::PromptRecorded(protocol::client::agent::PromptRecorded {
        seq: Seq::new(1),
        duplicate: false,
    })))
}

pub(super) fn prompt_sent(world: &World) -> Answer {
    accepted(world)?;
    Ok(Outcome::reply(ClientResponse::PromptSent(protocol::client::agent::PromptSent::Recorded {
        seq: Seq::new(1),
        duplicate: false,
    })))
}

pub(super) fn ok(world: &World) -> Answer {
    accepted(world)?;
    Ok(Outcome::reply(ClientResponse::Ok))
}

pub(super) fn session_create(world: &World, asked: SessionCreate) -> Answer {
    accepted(world)?;
    if !world.has_workspace(&asked.workspace_id) {
        return Err(not_found("workspace"));
    }
    let n = world.submissions.next();
    let rev = Rev::new(world.listed_at.get() + n);
    let id = SessionId::from(format!("chat-new-{n}"));
    let now = NOW_MS + i64::try_from(n).unwrap();
    let mut session = Session {
        workspace_id: asked.workspace_id,
        agent: asked.agent,
        created_at_ms: now,
        updated_at_ms: now,
        rev,
        ..protocol::fixtures::session(id.as_str())
    };
    if let Some(model) = asked.settings.model {
        session.model = model;
    }
    if let Some(mode) = asked.settings.mode {
        session.mode = mode;
    }
    if let Some(effort) = asked.settings.effort {
        session.effort = effort;
    }
    world.submissions.state.lock().sessions.insert(id, session.clone());
    Ok(Outcome::reply(ClientResponse::Session(session)))
}

pub(super) fn session_draft(world: &World, asked: SessionDraft) -> Answer {
    let mut session = world.session(&asked.id)?;
    if world.accept_submissions {
        let draft = Draft { text: asked.draft.text, files: Vec::new() };
        if session.draft != draft {
            session.draft = draft;
            session.rev = world.next_rev();
            world.submissions.state.lock().sessions.insert(session.id.clone(), session.clone());
        }
    }
    Ok(Outcome::reply(ClientResponse::Session(session)))
}

pub(super) fn session_decision_draft(world: &World, asked: SessionDecisionDraft) -> Answer {
    let mut session = world.session(&asked.id)?;
    if world.accept_submissions && session.decision_draft != asked.draft {
        session.decision_draft = asked.draft;
        session.rev = world.next_rev();
        world.submissions.state.lock().sessions.insert(session.id.clone(), session.clone());
    }
    Ok(Outcome::reply(ClientResponse::Session(session)))
}

pub(super) fn workspace_comment_draft(world: &World, asked: WorkspaceCommentDraft) -> Answer {
    if !world.accept_submissions {
        return Ok(Outcome::Never);
    }
    let mut workspace = world.workspace_by_id(&asked.id)?;
    if workspace.comment_draft != asked.draft {
        workspace.comment_draft = asked.draft;
        workspace.rev = world.next_rev();
        world.submissions.state.lock().workspaces.insert(workspace.id.clone(), workspace.clone());
    }
    Ok(Outcome::reply(ClientResponse::Workspace(workspace)))
}

pub(super) fn new_workspace_draft_keep(world: &World, asked: NewWorkspaceDraftKeep) -> Answer {
    accepted(world)?;
    let d = asked.draft;
    let mut state = world.submissions.state.lock();
    let current = state.new_workspace_draft.clone().or_else(|| world.new_workspace_draft.clone()).unwrap_or_default();
    let unchanged = current.agent == d.agent
        && current.repo_id == d.repo_id
        && current.text == d.text
        && current.model == d.model
        && current.effort == d.effort
        && current.mode == d.mode;
    let kept = if unchanged {
        current
    } else {
        let draft = NewWorkspaceDraft {
            agent: d.agent,
            repo_id: d.repo_id,
            text: d.text,
            files: Vec::new(),
            model: d.model,
            effort: d.effort,
            mode: d.mode,
            rev: world.next_rev(),
        };
        state.new_workspace_draft = Some(draft.clone());
        draft
    };
    Ok(Outcome::reply(ClientResponse::NewWorkspaceDraft(kept)))
}

pub(super) fn session_queue(world: &World, asked: SessionQueue) -> Answer {
    accepted(world)?;
    let mut session = world.session(&asked.id)?;
    let prompt = Prompt { text: asked.prompt.text, files: Vec::new(), spoken: asked.prompt.spoken };
    session.queued.push(QueuedPrompt {
        client_msg_id: asked.client_msg_id,
        prompt,
        from: PromptFrom::Person,
        compaction: None,
    });
    session.rev = world.next_rev();
    world.submissions.state.lock().sessions.insert(session.id.clone(), session.clone());
    Ok(Outcome::reply(ClientResponse::Session(session)))
}

pub(super) fn comment_add(world: &World, asked: CommentAdd) -> Answer {
    accepted(world)?;
    if asked.text.trim().is_empty() {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "a comment can't be empty"));
    }
    if asked.side == DiffSide::Unknown {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "this hub doesn't know that side of a diff"));
    }
    if !world.has_workspace(&asked.workspace_id) {
        return Err(not_found("workspace"));
    }
    let n = world.submissions.next();
    let comment = DiffComment {
        id: format!("comment-new-{n}").into(),
        workspace_id: asked.workspace_id,
        path: asked.path,
        side: asked.side,
        line: asked.line,
        text: asked.text,
        created_at_ms: NOW_MS,
        rev: Rev::new(world.listed_at.get() + n),
    };
    Ok(Outcome::reply(ClientResponse::Comment(comment)))
}

pub(super) fn proposal_answer(world: &World, asked: ProposalAnswer) -> Answer {
    accepted(world)?;
    let mut proposal: Proposal =
        world.proposals.values().flatten().find(|p| p.id == asked.id).cloned().ok_or_else(|| not_found("proposal"))?;
    proposal.current.response = Some(protocol::model::Response::Chose(protocol::model::Choice {
        chosen: asked.chosen,
        note: asked.note,
        at_ms: NOW_MS,
    }));
    proposal.rev = world.next_rev();
    Ok(Outcome::reply(ClientResponse::Proposal(proposal)))
}

pub(super) fn new_workspace_create(world: &World, asked: NewWorkspaceCreate) -> Answer {
    if !world.accept_submissions {
        return Ok(Outcome::Never);
    }
    let repo_id =
        asked.made_of.repo_id.ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "no repository chosen"))?;
    if !world.repos.iter().any(|repo| repo.id == repo_id) {
        return Err(not_found("repository"));
    }
    let n = world.submissions.next();
    let rev = Rev::new(world.listed_at.get() + n);
    let workspace_id = WorkspaceId::from(format!("ws-new-{n}"));
    let session_id = SessionId::from(format!("chat-new-{n}"));
    let workspace = Workspace {
        repo_id,
        name: format!("new-{n}"),
        branch: format!("new-{n}").into(),
        base_ref: Some("origin/main".to_string()),
        path: Some(format!("/workspaces/new-{n}")),
        instance_id: InstanceId::from("local"),
        created_at_ms: NOW_MS + i64::try_from(n).unwrap(),
        user_active_at_ms: Some(NOW_MS + i64::try_from(n).unwrap()),
        rev,
        ..protocol::fixtures::workspace(workspace_id.as_str())
    };
    let session = Session {
        workspace_id: workspace_id.clone(),
        created_at_ms: NOW_MS + i64::try_from(n).unwrap(),
        updated_at_ms: NOW_MS + i64::try_from(n).unwrap(),
        rev,
        ..protocol::fixtures::session(session_id.as_str())
    };
    let mut state = world.submissions.state.lock();
    state.workspaces.insert(workspace_id, workspace.clone());
    state.sessions.insert(session_id, session.clone());
    drop(state);
    Ok(Outcome::reply(ClientResponse::NewWorkspaceMade(Box::new(NewWorkspaceMade {
        workspace,
        session,
        unchosen: None,
        unsent: None,
    }))))
}

pub(super) fn conversation_start(
    world: &World,
    device: Option<&ClientDevice>,
    asked: &SessionConversationStart,
) -> Answer {
    accepted(world)?;
    let device = device.ok_or_else(|| {
        ApiError::new(ErrorCode::InvalidRequest, "this client didn't say in its hello which device it's on")
    })?;
    let mut session = world.session(&asked.id)?;
    session.interaction = Interaction::Conversation { device: Box::new(device.clone()) };
    session.rev = world.next_rev();
    world.submissions.state.lock().sessions.insert(session.id.clone(), session.clone());
    Ok(Outcome::reply(ClientResponse::Session(session)))
}

pub(super) fn conversation_end(world: &World, asked: &SessionConversationEnd) -> Answer {
    accepted(world)?;
    let mut session = world.session(&asked.id)?;
    session.interaction = Interaction::Typing;
    session.rev = world.next_rev();
    world.submissions.state.lock().sessions.insert(session.id.clone(), session.clone());
    Ok(Outcome::reply(ClientResponse::Session(session)))
}
