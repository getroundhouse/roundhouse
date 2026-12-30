use std::collections::HashMap;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ChatId, CheckState, FollowOf, SetupStatus, StartedBy, Workspace, WorkspaceId, WorkspaceStatus};
use protocol::worker::reads::{
    CachedPullRequest, ChatStatus, ChecksRead, ListWorkspaces, ListedChats, ListedStatus, MOST_LISTED, ProposalAt,
    PullRequestRead, ReadWorkspace, WorkspaceRead, WorkspacesListed,
};

use super::chats::{status, summary};
use crate::hub::{ChatKey, Hub};
use crate::store::scheduling::Activity;
use crate::store::{Chat, Store, StoreError};

fn absent(what: &str) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("This hub has no such {what}."))
}

impl Hub {
    pub(in crate::hub::tools) async fn target_chat(&self, id: ChatId) -> Result<Chat, ApiError> {
        self.blocking(move |store| store.chat(&id))
            .await
            .map_err(|e| if e.code == ErrorCode::NotFound { absent("chat") } else { e })
    }

    pub(in crate::hub::tools) async fn target_workspace(&self, target: &WorkspaceId) -> Result<Workspace, ApiError> {
        self.workspace(target).await.map_err(|e| if e.code == ErrorCode::NotFound { absent("workspace") } else { e })
    }

    pub(in crate::hub::tools) async fn agent_workspaces(
        &self,
        caller: &ChatKey,
        ask: ListWorkspaces,
    ) -> Result<WorkspacesListed, ApiError> {
        if ask.status.contains(&ListedStatus::Unknown) || ask.chats == ListedChats::Unknown {
            return Err(ApiError::new(ErrorCode::Unsupported, "Unknown workspace filter."));
        }
        let chat = caller.chat_id.clone();
        let mut page = self.blocking(move |store| list(store, &chat, &ask)).await??;
        self.enrich(caller, &mut page.workspaces).await?;
        Ok(page.into())
    }

    pub(in crate::hub::tools) async fn agent_workspace(
        &self,
        caller: &ChatKey,
        ask: ReadWorkspace,
    ) -> Result<WorkspaceRead, ApiError> {
        let workspace = self.target_workspace(&ask.workspace).await?;
        let mut pair = self
            .blocking(move |store| {
                let mut pending = store.pending_proposals(Some(&workspace.project_id))?;
                let activities = store.chat_activities(&workspace.id)?;
                read(store, workspace, &mut pending, &activities, ListedChats::All)
            })
            .await?;
        self.enrich(caller, std::slice::from_mut(&mut pair)).await?;
        Ok(pair.1)
    }

    async fn enrich(&self, caller: &ChatKey, rows: &mut [(Workspace, WorkspaceRead)]) -> Result<(), ApiError> {
        if rows.is_empty() {
            return Ok(());
        }
        let home = self.workspace(&caller.workspace_id).await?;
        let chat = caller.chat_id.clone();
        let (names, follows) =
            self.blocking(move |store| Ok((store.project_names()?, store.open_follows(&chat)?))).await?;
        let projects: HashMap<_, _> = names.iter().map(|entry| (&entry.project.id, entry)).collect();
        for (workspace, r) in rows {
            if let Some(entry) = projects.get(&workspace.project_id) {
                r.project = Some(entry.project.clone());
                r.repository = entry
                    .repositories
                    .iter()
                    .find(|(id, _)| workspace.repository_id.as_ref().is_none_or(|chosen| chosen == id))
                    .map(|(_, name)| name.clone());
            }
            if let Some(branches) = self.branches_of(&workspace.id)
                && let Some(branch) = branches.checked_out()
            {
                r.branch = branch.name.clone();
            }
            r.pull_request = self.cached_for_read(workspace);
            for follow in &follows {
                let matches = match &follow.of {
                    FollowOf::Start { workspace: id } => id == &workspace.id,
                    FollowOf::PullRequests(pr) => {
                        let CachedPullRequest::Found { summary } = &r.pull_request else { continue };
                        let same_repo = home.repository_id.is_some() && workspace.repository_id == home.repository_id;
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

fn list(store: &Store, caller: &ChatId, ask: &ListWorkspaces) -> Result<Result<Page, ApiError>, StoreError> {
    let rows = store.newest_workspaces(ask.project_id.as_ref())?;
    let first = if let Some(id) = &ask.before {
        let Some(i) = rows.iter().position(|w| w.id == *id) else { return Ok(Err(absent("workspace"))) };
        i + 1
    } else {
        0
    };
    let mut pending = store.pending_proposals(ask.project_id.as_ref())?;
    let mut page = Page { total: 0, matched: 0, remaining: 0, workspaces: Vec::new() };
    for (i, w) in rows.into_iter().enumerate() {
        if !ask.archived && w.status == WorkspaceStatus::Archived {
            continue;
        }
        page.total += 1;
        if ask.started_by_me && !matches!(&w.started_by,StartedBy::Chat{chat_id,..} if chat_id==caller) {
            continue;
        }
        let include = i >= first && page.workspaces.len() < MOST_LISTED;
        let setting_up = ask.status.contains(&ListedStatus::SettingUp)
            && (w.status == WorkspaceStatus::Creating || w.setup == SetupStatus::Running);
        let filter_chats = !ask.status.is_empty() && !setting_up;
        let activities = if include || filter_chats { store.chat_activities(&w.id)? } else { Vec::new() };
        let mut open = activities.iter().filter(|(s, _)| s.is_open());
        if filter_chats && !open.any(|(s, work)| matches_filter(s, work, &ask.status, pending.contains_key(&s.id))) {
            continue;
        }
        page.matched += 1;
        if include {
            page.workspaces.push(read(store, w, &mut pending, &activities, ask.chats)?);
        } else if i >= first {
            page.remaining += 1;
        }
    }
    Ok(Ok(page))
}

fn read(
    store: &Store,
    w: Workspace,
    pending: &mut HashMap<ChatId, Vec<ProposalAt>>,
    activities: &[(Chat, Activity)],
    show: ListedChats,
) -> Result<(Workspace, WorkspaceRead), StoreError> {
    let mut chats = activities
        .iter()
        .filter(|(s, _)| match show {
            ListedChats::Open => s.is_open(),
            ListedChats::All => true,
            ListedChats::Unknown => false,
        })
        .map(|(s, work)| summary(store, s, work, pending.remove(&s.id).unwrap_or_default()))
        .collect::<Result<Vec<_>, _>>()?;
    if show == ListedChats::All {
        chats.sort_by_key(|chat| chat.standing.closed_at_ms.is_some());
    }
    let r = WorkspaceRead {
        project: None,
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

fn matches_filter(s: &Chat, work: &Activity, filters: &[ListedStatus], pending: bool) -> bool {
    let status = status(s, work);
    filters.iter().any(|filter| match filter {
        ListedStatus::Working => status == ChatStatus::Working,
        ListedStatus::Idle => status == ChatStatus::Idle,
        ListedStatus::Failed => status == ChatStatus::Failed,
        ListedStatus::Waiting => status == ChatStatus::Waiting || !work.approvals.is_empty() || pending,
        ListedStatus::SettingUp | ListedStatus::Unknown => false,
    })
}
