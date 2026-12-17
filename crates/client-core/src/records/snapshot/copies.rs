use std::collections::HashMap;
use std::sync::Arc;

use protocol::client::listed::ProposalListing;
use protocol::model::{
    Account, AccountId, DiffComment, HubSettings, HubUpdate, MessageId, ModelList, ModelListKey, NewWorkspaceDraft,
    OpenQuestion, Project, ProjectId, Proposal, ProposalId, Reach, Record, ReplyHeard, Repository, RepositoryId,
    Session, SessionId, StartedBy, Subagent, SubagentId, Terminal, ToolServer, ToolUseId, Workspace, WorkspaceId,
};

use super::super::Taken;
use super::by_session::SessionsListed;
use super::github::GithubListed;
use super::observed::ObservationsListed;
use crate::Agents;
use crate::follows::Subject;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub(in super::super) records: Arc<Listed>,
    pub(in super::super) observations: Arc<ObservationsListed>,
    pub(in super::super) subagents: Arc<SessionsListed<Subagent>>,
    pub(in super::super) proposals: Arc<SessionsListed<Proposal>>,
    pub(in super::super) replies_heard: Arc<SessionsListed<ReplyHeard>>,
    pub(in super::super) agents: Arc<Agents>,
    pub(in super::super) open_questions: Arc<SessionsListed<OpenQuestion>>,
    pub(in super::super) proposal_listings: Arc<HashMap<ProposalId, Arc<ProposalListing>>>,
}

#[derive(Debug, Default)]
pub(in super::super) struct Listed {
    pub(super) providers: Vec<protocol::model::ConfiguredProvider>,
    pub(super) projects: Vec<Project>,
    pub(super) repositories: Vec<Repository>,
    pub(super) project_at: HashMap<ProjectId, usize>,
    pub(super) workspaces: Vec<Workspace>,
    pub(super) starts: HashMap<SessionId, HashMap<ToolUseId, Subject>>,
    pub(super) workspace_at: HashMap<WorkspaceId, (usize, Taken)>,
    pub(super) sessions: HashMap<WorkspaceId, Group<Session>>,
    pub(super) session_at: HashMap<SessionId, (WorkspaceId, usize)>,
    pub(super) comments: HashMap<WorkspaceId, Group<DiffComment>>,
    pub(super) terminals: HashMap<WorkspaceId, Group<Terminal>>,
    pub(super) accounts: HashMap<AccountId, Account>,
    pub(super) model_lists: HashMap<ModelListKey, ModelList>,
    pub(super) hub_settings: Option<HubSettings>,
    pub(super) hub_update: Option<HubUpdate>,
    pub(super) new_workspace_draft: Option<NewWorkspaceDraft>,
    pub(super) github: GithubListed,
    pub(super) tool_servers: Vec<ToolServer>,
}

#[derive(Debug)]
pub(super) struct Group<T> {
    pub(super) items: Vec<T>,
    pub(super) copies: Copies,
}

/// Tells two of a group's copies apart without comparing records. Each copy taken in is newer than every one before
/// it, so two groups with as many records and the same newest hold the same ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Copies {
    pub(super) count: usize,
    pub(super) newest: Taken,
}

impl<T> Group<T> {
    pub(super) fn of(mut kept: Vec<(T, Taken)>, order: impl Fn(&T, &T) -> std::cmp::Ordering) -> Self {
        kept.sort_by(|(a, _), (b, _)| order(a, b));
        let newest = kept.iter().map(|(_, taken)| *taken).max().unwrap_or_default();
        let copies = Copies { count: kept.len(), newest };
        Group { items: kept.into_iter().map(|(item, _)| item).collect(), copies }
    }
}

impl Listed {
    pub(in super::super) fn of<'a>(held: impl Iterator<Item = (&'a Record, Taken)>) -> Self {
        let mut listed = Listed::default();
        let (mut workspaces, mut sessions, mut comments, mut terminals) =
            (Vec::new(), HashMap::new(), HashMap::new(), HashMap::new());
        for (record, taken) in held {
            match record {
                Record::Provider(provider) => listed.providers.push(provider.clone()),
                Record::Project(project) => listed.projects.push(project.clone()),
                Record::Repository(repository) => listed.repositories.push(repository.clone()),
                Record::Workspace(workspace) => workspaces.push((workspace.clone(), taken)),
                Record::Session(session) => {
                    listed.index_start(&session.started_by, || Subject::Chat(session.id.clone()));
                    let its: &mut Vec<_> = sessions.entry(session.workspace_id.clone()).or_default();
                    its.push((session.clone(), taken));
                }
                Record::Comment(comment) => {
                    let its: &mut Vec<_> = comments.entry(comment.workspace_id.clone()).or_default();
                    its.push((comment.clone(), taken));
                }
                Record::HubSettings(settings) => listed.hub_settings = Some(settings.clone()),
                Record::HubUpdate(update) => listed.hub_update = Some(update.clone()),
                Record::Account(account) => {
                    listed.accounts.insert(account.id.clone(), account.clone());
                }
                Record::NewWorkspaceDraft(draft) => listed.new_workspace_draft = Some(draft.clone()),
                Record::ModelList(list) => {
                    listed.model_lists.insert(list.key.clone(), list.clone());
                }
                Record::GithubAccount(account) => listed.github.account(account),
                Record::GithubSignIn(sign_in) => listed.github.sign_in(sign_in),
                Record::GithubApp(app) => listed.github.app(app),
                Record::ToolServer(server) => listed.tool_servers.push(server.clone()),
                Record::Terminal(terminal) => {
                    let its: &mut Vec<_> = terminals.entry(terminal.workspace_id.clone()).or_default();
                    its.push((terminal.clone(), taken));
                }
                Record::Subagent(_) | Record::Proposal(_) | Record::OpenQuestion(_) | Record::ReplyHeard(_) => {}
            }
        }
        listed
            .projects
            .sort_by(|a, b| a.archived_at_ms.is_some().cmp(&b.archived_at_ms.is_some()).then_with(|| a.by_name(b)));
        listed.providers.sort_by(|a, b| a.name.cmp(&b.name));
        listed.repositories.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        listed.tool_servers.sort_by(ToolServer::by_name);
        listed.project_at = listed.projects.iter().enumerate().map(|(at, project)| (project.id.clone(), at)).collect();
        listed.list_workspaces(workspaces);
        listed.sessions = sessions.into_iter().map(|(id, its)| (id, Group::of(its, Session::oldest_first))).collect();
        for (workspace, its) in &listed.sessions {
            let at = its.items.iter().enumerate().map(|(at, session)| (session.id.clone(), (workspace.clone(), at)));
            listed.session_at.extend(at);
        }
        listed.comments =
            comments.into_iter().map(|(id, its)| (id, Group::of(its, DiffComment::oldest_first))).collect();
        let first_opened_first = |a: &Terminal, b: &Terminal| (a.opened_at_ms, &a.id).cmp(&(b.opened_at_ms, &b.id));
        listed.terminals = terminals.into_iter().map(|(id, its)| (id, Group::of(its, first_opened_first))).collect();
        listed
    }

    fn index_start(&mut self, by: &StartedBy, subject: impl FnOnce() -> Subject) {
        if let StartedBy::Session { session_id, call: Some(call) } = by {
            self.starts.entry(session_id.clone()).or_default().insert(call.clone(), subject());
        }
    }

    fn list_workspaces(&mut self, mut workspaces: Vec<(Workspace, Taken)>) {
        workspaces.sort_by(|(a, _), (b, _)| a.oldest_first(b));
        for (at, (workspace, taken)) in workspaces.into_iter().enumerate() {
            // Its first chat can report the same call. Index workspaces last so that call opens the workspace.
            self.index_start(&workspace.started_by, || Subject::Workspace(workspace.id.clone()));
            self.workspace_at.insert(workspace.id.clone(), (at, taken));
            self.workspaces.push(workspace);
        }
    }
}

impl Snapshot {
    /// None until the hub has answered. The listing itself says whether the proposal exists.
    pub fn proposal_listing(&self, id: &ProposalId) -> Option<&ProposalListing> {
        self.proposal_listings.get(id).map(AsRef::as_ref)
    }

    /// Empty until the hub has said.
    pub fn agents(&self) -> &Agents {
        &self.agents
    }

    /// By name.
    pub fn projects(&self) -> &[Project] {
        let projects = &self.records.projects;
        &projects[..projects.partition_point(|p| p.archived_at_ms.is_none())]
    }

    pub fn archived_projects(&self) -> &[Project] {
        &self.records.projects[self.projects().len()..]
    }

    pub fn all_repositories(&self) -> &[Repository] {
        &self.records.repositories
    }

    pub fn repositories(&self, project: &ProjectId) -> impl Iterator<Item = &Repository> {
        self.records.repositories.iter().filter(move |repo| !repo.detached && &repo.project_id == project)
    }

    pub fn repository(&self, id: &RepositoryId) -> Option<&Repository> {
        self.records.repositories.iter().find(|repo| &repo.id == id)
    }

    pub fn project(&self, id: &ProjectId) -> Option<&Project> {
        self.records.project_at.get(id).map(|&at| &self.records.projects[at])
    }

    /// Oldest first, archived ones included.
    pub fn workspaces(&self) -> &[Workspace] {
        &self.records.workspaces
    }

    pub fn workspace(&self, id: &WorkspaceId) -> Option<&Workspace> {
        self.records.workspace_at.get(id).map(|&(at, _)| &self.records.workspaces[at])
    }

    /// Oldest first, closed ones included.
    pub fn sessions(&self, workspace: &WorkspaceId) -> &[Session] {
        self.records.sessions.get(workspace).map_or(&[], |its| &its.items)
    }

    pub fn session(&self, id: &SessionId) -> Option<&Session> {
        let (workspace, at) = self.records.session_at.get(id)?;
        self.records.sessions.get(workspace).map(|its| &its.items[*at])
    }

    /// In no order.
    pub fn every_session(&self) -> impl Iterator<Item = &Session> {
        self.records.sessions.values().flat_map(|its| &its.items)
    }

    /// Oldest first.
    pub fn comments(&self, workspace: &WorkspaceId) -> &[DiffComment] {
        self.records.comments.get(workspace).map_or(&[], |its| &its.items)
    }

    /// In the order they opened.
    pub fn terminals(&self, workspace: &WorkspaceId) -> &[Terminal] {
        self.records.terminals.get(workspace).map_or(&[], |its| &its.items)
    }

    /// `None` until it's arrived.
    pub fn account(&self, id: &AccountId) -> Option<&Account> {
        self.records.accounts.get(id)
    }

    /// In no order. Empty until they've arrived.
    pub fn accounts(&self) -> impl Iterator<Item = &Account> {
        self.records.accounts.values()
    }

    /// `None` until they've arrived.
    pub fn hub_settings(&self) -> Option<&HubSettings> {
        self.records.hub_settings.as_ref()
    }

    /// `None` until it's arrived, and for good from a hub that doesn't read the update feed.
    pub fn hub_update(&self) -> Option<&HubUpdate> {
        self.records.hub_update.as_ref()
    }

    /// `None` until it's arrived.
    pub fn new_workspace_draft(&self) -> Option<&NewWorkspaceDraft> {
        self.records.new_workspace_draft.as_ref()
    }

    /// In the order they started, or last started again, once a followed session's subscription has listed them.
    pub fn subagents(&self, session: &SessionId) -> &[Arc<Subagent>] {
        self.subagents.of_session(session)
    }

    pub fn subagent(&self, session: &SessionId, subagent: &SubagentId) -> Option<&Arc<Subagent>> {
        self.subagents.find(session, subagent)
    }

    /// In the order they were made, once a followed session's subscription has listed them.
    pub fn proposals(&self, session: &SessionId) -> &[Arc<Proposal>] {
        self.proposals.of_session(session)
    }

    pub fn proposal(&self, session: &SessionId, proposal: &ProposalId) -> Option<&Arc<Proposal>> {
        self.proposals.find(session, proposal)
    }

    /// How `message`'s reply ended for the person hearing it, once a followed session's subscription has listed them.
    /// `None` for a reply that wasn't read out, or hasn't ended.
    pub fn reply_heard(&self, session: &SessionId, message: &MessageId) -> Option<&Arc<ReplyHeard>> {
        self.replies_heard.find(session, message)
    }

    pub fn open_questions(&self, session: &SessionId) -> &[Arc<OpenQuestion>] {
        self.open_questions.of_session(session)
    }

    pub fn replies_heard(&self, session: &SessionId) -> &[Arc<ReplyHeard>] {
        self.replies_heard.of_session(session)
    }

    pub fn changes_since<'a>(&'a self, earlier: &'a Snapshot) -> Changes<'a> {
        Changes { now: self, then: earlier }
    }
}

/// Asking costs the same however many records there are.
pub struct Changes<'a> {
    pub(super) now: &'a Snapshot,
    pub(super) then: &'a Snapshot,
}

impl Changes<'_> {
    pub fn any(&self) -> bool {
        !Arc::ptr_eq(&self.now.records, &self.then.records)
            || !Arc::ptr_eq(&self.now.observations, &self.then.observations)
            || !Arc::ptr_eq(&self.now.subagents, &self.then.subagents)
            || !Arc::ptr_eq(&self.now.proposals, &self.then.proposals)
            || !Arc::ptr_eq(&self.now.proposal_listings, &self.then.proposal_listings)
            || !Arc::ptr_eq(&self.now.open_questions, &self.then.open_questions)
            || !Arc::ptr_eq(&self.now.replies_heard, &self.then.replies_heard)
            || self.agents()
    }

    /// Only a new connection changes it.
    pub fn agents(&self) -> bool {
        !Arc::ptr_eq(&self.now.agents, &self.then.agents)
    }

    pub fn workspace(&self, id: &WorkspaceId) -> bool {
        let taken = |snapshot: &Snapshot| snapshot.records.workspace_at.get(id).map(|&(_, taken)| taken);
        taken(self.now) != taken(self.then)
    }

    pub fn sessions(&self, workspace: &WorkspaceId) -> bool {
        let copies = |snapshot: &Snapshot| snapshot.records.sessions.get(workspace).map(|its| its.copies);
        copies(self.now) != copies(self.then)
    }

    pub fn comments(&self, workspace: &WorkspaceId) -> bool {
        let copies = |snapshot: &Snapshot| snapshot.records.comments.get(workspace).map(|its| its.copies);
        copies(self.now) != copies(self.then)
    }

    pub fn terminals(&self, workspace: &WorkspaceId) -> bool {
        let copies = |snapshot: &Snapshot| snapshot.records.terminals.get(workspace).map(|its| its.copies);
        copies(self.now) != copies(self.then)
    }

    pub fn subagents(&self, session: &SessionId) -> bool {
        self.now.subagents.copies(session) != self.then.subagents.copies(session)
    }

    pub fn proposals(&self, session: &SessionId) -> bool {
        self.now.proposals.copies(session) != self.then.proposals.copies(session)
    }

    pub fn open_questions(&self, session: &SessionId) -> bool {
        self.now.open_questions.copies(session) != self.then.open_questions.copies(session)
    }

    pub fn replies_heard(&self, session: &SessionId) -> bool {
        self.now.replies_heard.copies(session) != self.then.replies_heard.copies(session)
    }
}

/// It's only made for a workspace the snapshot has, so it always has its record.
#[derive(Clone, Debug)]
pub struct InWorkspace {
    pub(super) all: Snapshot,
    pub(super) at: usize,
}

impl Snapshot {
    pub fn in_workspace(&self, id: &WorkspaceId) -> Option<InWorkspace> {
        let &(at, _) = self.records.workspace_at.get(id)?;
        Some(InWorkspace { all: self.clone(), at })
    }
}

impl InWorkspace {
    pub fn workspace(&self) -> &Workspace {
        &self.all.records.workspaces[self.at]
    }

    pub fn sessions(&self) -> &[Session] {
        self.all.sessions(&self.workspace().id)
    }

    pub fn session(&self, id: &SessionId) -> Option<&Session> {
        self.all.session(id).filter(|session| session.workspace_id == self.workspace().id)
    }

    /// The project's permissions only predict pushes on workers that use its login.
    pub fn github_reach(&self) -> Option<&Reach> {
        use protocol::model::Observed;
        let workspace = self.workspace();
        let managed = match self.all.provider_declaration(&workspace.provider) {
            Observed::Current { value } | Observed::AsOf { value, .. } => {
                value.capabilities.has(protocol::provider::Feature::ProjectGithub)
            }
            Observed::Unknown | Observed::NotKnown => false,
        };
        if !managed {
            return None;
        }
        self.all.github_reach(workspace.repository_id.as_ref()?)
    }

    pub fn comments(&self) -> &[DiffComment] {
        self.all.comments(&self.workspace().id)
    }

    pub fn terminals(&self) -> &[Terminal] {
        self.all.terminals(&self.workspace().id)
    }

    pub fn all(&self) -> &Snapshot {
        &self.all
    }
}
