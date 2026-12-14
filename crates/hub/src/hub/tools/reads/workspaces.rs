use std::collections::HashMap;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    CheckState, FollowOf, ProjectId, Session, SessionId, SetupStatus, StartedBy, Workspace, WorkspaceId,
    WorkspaceStatus,
};
use protocol::worker::reads::{
    CachedPullRequest, ChatStatus, ChecksRead, ListWorkspaces, ListedStatus, MOST_LISTED, ProposalAt, PullRequestRead,
    ReadWorkspace, WorkspaceRead, WorkspacesListed,
};

use super::chats::{status, summary};
use crate::hub::Hub;
use crate::store::{Store, StoreError};

fn absent(what: &str) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("This project has no such {what}."))
}

impl Hub {
    /// A worker that guesses an ID must learn nothing about another project, even from the RPC error.
    pub(in crate::hub) fn read_target_error(what: &'static str) -> impl FnOnce(ApiError) -> ApiError + Copy {
        move |e| if e.code == ErrorCode::NotFound { absent(what) } else { e }
    }

    pub(in crate::hub) async fn project_target(
        &self,
        caller: &WorkspaceId,
        target: &WorkspaceId,
    ) -> Result<Workspace, ApiError> {
        let project = self.workspace(caller).await?.project_id;
        let workspace = self.workspace(target).await.map_err(Self::read_target_error("workspace"))?;
        if workspace.project_id != project {
            return Err(absent("workspace"));
        }
        Ok(workspace)
    }

    pub(in crate::hub::tools) async fn target_chat(
        &self,
        caller: &Session,
        id: SessionId,
    ) -> Result<Session, ApiError> {
        let missing = Self::read_target_error("chat");
        let session = self.session_get(id).await.map_err(missing)?;
        self.project_target(&caller.workspace_id, &session.workspace_id).await.map_err(missing)?;
        Ok(session)
    }

    pub(in crate::hub::tools) async fn agent_workspaces(
        &self,
        caller: &Session,
        ask: ListWorkspaces,
    ) -> Result<WorkspacesListed, ApiError> {
        if ask.status.contains(&ListedStatus::Unknown) {
            return Err(ApiError::new(ErrorCode::Unsupported, "Unknown workspace filter."));
        }
        let project = self.workspace(&caller.workspace_id).await?.project_id;
        let chat = caller.id.clone();
        let mut page = self.blocking(move |store| list(store, &project, &chat, &ask)).await??;
        self.enrich(caller, &mut page.workspaces).await?;
        Ok(page.into())
    }

    pub(in crate::hub::tools) async fn agent_workspace(
        &self,
        caller: &Session,
        ask: ReadWorkspace,
    ) -> Result<WorkspaceRead, ApiError> {
        let workspace = self.project_target(&caller.workspace_id, &ask.workspace).await?;
        let mut pair = self
            .blocking(move |store| {
                let mut pending = store.pending_in_project(&workspace.project_id)?;
                let mut sessions = store.list_sessions(&workspace.id)?;
                sessions.sort_by_key(|s| s.closed_at_ms.is_some());
                read(store, workspace, &mut pending, &sessions)
            })
            .await?;
        self.enrich(caller, std::slice::from_mut(&mut pair)).await?;
        Ok(pair.1)
    }

    async fn enrich(&self, caller: &Session, rows: &mut [(Workspace, WorkspaceRead)]) -> Result<(), ApiError> {
        let Some((first, _)) = rows.first() else { return Ok(()) };
        let repos = self.project_repositories(&first.project_id).await?;
        let home = self.workspace(&caller.workspace_id).await?;
        let repository =
            |w: &Workspace| repos.iter().find(|r| Some(&r.id) == w.repository_id.as_ref()).or_else(|| repos.first());
        let home_repo = repository(&home).map(|r| &r.id);
        for (workspace, r) in rows {
            if repos.len() > 1 {
                r.repository = repository(workspace).map(|repo| repo.name.clone());
            }
            if let Some(branches) = self.branches_of(&workspace.id)
                && let Some(branch) = branches.checked_out()
            {
                r.branch = branch.name.clone();
            }
            r.pull_request = self.cached_for_read(workspace);
            for follow in caller.follows.iter().filter(|f| f.ended.is_none()) {
                let matches = match &follow.of {
                    FollowOf::Start { workspace: id } => id == &workspace.id,
                    FollowOf::PullRequests(pr) => {
                        let CachedPullRequest::Found { summary } = &r.pull_request else { continue };
                        let same_repo = repository(workspace).is_some_and(|r| Some(&r.id) == home_repo);
                        same_repo
                            && pr.watch.as_ref().map_or(pr.number == summary.number, |watch| {
                                watch.numbers().iter().any(|n| n.get() == summary.number)
                            })
                    }
                    FollowOf::Chat { .. } | FollowOf::Unknown => false,
                };
                if matches {
                    r.followed_by_you.push(follow.id.clone());
                }
            }
        }
        Ok(())
    }

    fn cached_for_read(&self, w: &Workspace) -> CachedPullRequest {
        let Some(found) = self.known_of(w) else { return CachedPullRequest::Unknown };
        let Some(own) = found.pull_request else { return CachedPullRequest::Absent };
        let pr = own.pull_request;
        let summary = pr.summary.said;
        let checks = pr.checks.map(|read| {
            let mut result = ChecksRead {
                revision: read.said.revision,
                observed_at_ms: read.read_at_ms,
                requirements_known: read.said.requirements_known,
                passed: 0,
                pending: 0,
                unknown: 0,
                failed: Vec::new(),
            };
            for check in read.said.checks {
                match check.state {
                    CheckState::Passed => result.passed += 1,
                    CheckState::Failed => result.failed.push(check.name),
                    CheckState::Pending => result.pending += 1,
                    CheckState::Unknown => result.unknown += 1,
                }
            }
            result
        });
        CachedPullRequest::Found {
            summary: Box::new(PullRequestRead {
                number: pr.number.get(),
                state: summary.state,
                draft: summary.is_draft,
                queued: summary.queue.is_some_and(protocol::model::QueueState::holds),
                merge_state: summary.merge_state,
                review: summary.review,
                observed_at_ms: pr.summary.read_at_ms,
                checks,
            }),
        }
    }
}

struct Page {
    total: usize,
    matched: usize,
    remaining: usize,
    workspaces: Vec<(Workspace, WorkspaceRead)>,
}

impl From<Page> for WorkspacesListed {
    fn from(p: Page) -> Self {
        Self {
            total: p.total,
            matched: p.matched,
            remaining: p.remaining,
            workspaces: p.workspaces.into_iter().map(|(_, r)| r).collect(),
        }
    }
}

fn list(
    store: &Store,
    project: &ProjectId,
    caller: &SessionId,
    ask: &ListWorkspaces,
) -> Result<Result<Page, ApiError>, StoreError> {
    let rows = store.project_workspaces(project)?;
    let first = if let Some(id) = &ask.before {
        let Some(i) = rows.iter().position(|w| w.id == *id) else { return Ok(Err(absent("workspace"))) };
        i + 1
    } else {
        0
    };
    let mut pending = store.pending_in_project(project)?;
    let mut page = Page { total: 0, matched: 0, remaining: 0, workspaces: Vec::new() };
    for (i, w) in rows.into_iter().enumerate() {
        if !ask.archived && w.status == WorkspaceStatus::Archived {
            continue;
        }
        page.total += 1;
        if ask.started_by_me && !matches!(&w.started_by,StartedBy::Session{session_id,..} if session_id==caller) {
            continue;
        }
        let include = i >= first && page.workspaces.len() < MOST_LISTED;
        let setting_up = ask.status.contains(&ListedStatus::SettingUp)
            && (w.status == WorkspaceStatus::Creating || w.setup == SetupStatus::Running);
        let filter_chats = !ask.status.is_empty() && !setting_up;
        let mut sessions = if w.status != WorkspaceStatus::Archived && (include || filter_chats) {
            store.list_sessions(&w.id)?
        } else {
            Vec::new()
        };
        sessions.retain(Session::is_open);
        if filter_chats && !sessions.iter().any(|s| matches_filter(s, &ask.status, pending.contains_key(&s.id))) {
            continue;
        }
        page.matched += 1;
        if include {
            page.workspaces.push(read(store, w, &mut pending, &sessions)?);
        } else if i >= first {
            page.remaining += 1;
        }
    }
    Ok(Ok(page))
}

fn matches_filter(s: &Session, filters: &[ListedStatus], pending: bool) -> bool {
    let status = status(s);
    filters.iter().any(|filter| match filter {
        ListedStatus::Working => status == ChatStatus::Working,
        ListedStatus::Idle => status == ChatStatus::Idle,
        ListedStatus::Failed => status == ChatStatus::Failed,
        ListedStatus::Waiting => status == ChatStatus::Waiting || !s.open_approvals.is_empty() || pending,
        ListedStatus::SettingUp | ListedStatus::Unknown => false,
    })
}

fn read(
    store: &Store,
    w: Workspace,
    pending: &mut HashMap<SessionId, Vec<ProposalAt>>,
    sessions: &[Session],
) -> Result<(Workspace, WorkspaceRead), StoreError> {
    let chats = sessions
        .iter()
        .map(|s| summary(store, s, pending.remove(&s.id).unwrap_or_default()))
        .collect::<Result<_, _>>()?;
    let r = WorkspaceRead {
        workspace: w.id.clone(),
        name: w.name.clone(),
        title: w.title.clone(),
        branch: w.branch.clone(),
        base: w.base_ref.clone(),
        repository: None,
        started_by: w.started_by.clone(),
        state: w.status,
        archived_at_ms: w.archived_at_ms,
        setup: w.setup,
        chats,
        followed_by_you: Vec::new(),
        pull_request: CachedPullRequest::Unknown,
    };
    Ok((w, r))
}
