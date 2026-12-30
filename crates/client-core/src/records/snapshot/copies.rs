use std::collections::HashMap;
use std::sync::Arc;

use protocol::client::chat_lists::WorkspaceRow;
use protocol::client::chat_references::Reference;
use protocol::client::listed::ProposalListing;
use protocol::model::{
    Account, AccountId, ChatId, DiffComment, HubSettings, MessageId, ModelList, ModelListKey, NewWorkspaceDraft,
    OpenQuestion, Project, ProjectId, Proposal, ProposalId, Reach, Record, ReplyHeard, Repository, RepositoryId,
    Subagent, SubagentId, Terminal, ToolServer, WorkspaceId,
};

use super::super::Taken;
use super::super::workspaces::{Details, Directory, Terminals, WorkspaceErrors};
use super::by_chat::ChatsListed;
use super::github::GithubListed;
use super::observed::ObservationsListed;
use crate::Agents;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub(in super::super) records: Arc<Listed>,
    pub(in super::super) artwork: Arc<super::ServerArtwork>,
    pub(in super::super) observations: Arc<ObservationsListed>,
    pub(in super::super) subagents: Arc<ChatsListed<Subagent>>,
    pub(in super::super) proposals: Arc<ChatsListed<Proposal>>,
    pub(in super::super) replies_heard: Arc<ChatsListed<ReplyHeard>>,
    pub(in super::super) starts: Arc<HashMap<ChatId, Vec<protocol::client::related_records::Start>>>,
    pub(in super::super) chat_references: Arc<HashMap<ChatId, Arc<Reference>>>,
    pub(in super::super) directory: Option<Arc<Directory>>,
    pub(in super::super) details: Arc<Details>,
    pub(in crate::records) terminals: Arc<Terminals>,
    pub(in crate::records) workspace_errors: Arc<WorkspaceErrors>,
    pub(in super::super) agents: Arc<Agents>,
    pub(in super::super) open_questions: Arc<ChatsListed<OpenQuestion>>,
    pub(in super::super) proposal_listings: Arc<HashMap<ProposalId, Arc<ProposalListing>>>,
}

#[derive(Debug, Default)]
pub(in super::super) struct Listed {
    pub(super) providers: Vec<protocol::model::ConfiguredProvider>,
    pub(super) projects: Vec<Project>,
    pub(super) repositories: Vec<Repository>,
    pub(super) project_at: HashMap<ProjectId, usize>,
    pub(super) accounts: HashMap<AccountId, Account>,
    pub(super) model_lists: HashMap<ModelListKey, ModelList>,
    pub(super) hub_settings: Option<HubSettings>,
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
        for (record, _) in held {
            match record {
                Record::Provider(provider) => listed.providers.push(provider.clone()),
                Record::Project(project) => listed.projects.push(project.clone()),
                Record::Repository(repository) => listed.repositories.push(repository.clone()),
                Record::HubSettings(settings) => listed.hub_settings = Some(settings.clone()),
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
                Record::Workspace(_)
                | Record::Terminal(_)
                | Record::Comment(_)
                | Record::Subagent(_)
                | Record::Proposal(_)
                | Record::OpenQuestion(_)
                | Record::ReplyHeard(_) => {}
            }
        }
        listed
            .projects
            .sort_by(|a, b| a.archived_at_ms.is_some().cmp(&b.archived_at_ms.is_some()).then_with(|| a.by_name(b)));
        listed.providers.sort_by(|a, b| a.name.cmp(&b.name));
        listed.repositories.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        listed.tool_servers.sort_by(ToolServer::by_name);
        listed.project_at = listed.projects.iter().enumerate().map(|(at, project)| (project.id.clone(), at)).collect();
        listed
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

    /// Oldest first.
    pub fn comments(&self, workspace: &WorkspaceId) -> &[DiffComment] {
        self.workspace_detail(workspace).map_or(&[], |detail| &detail.comments)
    }

    pub fn terminals_loaded(&self, id: &WorkspaceId) -> bool {
        self.terminals.contains_key(id)
    }

    /// In the order they opened.
    pub fn terminals(&self, workspace: &WorkspaceId) -> &[Terminal] {
        self.terminals.get(workspace).map_or(&[], |list| &list.terminals)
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

    /// `None` until it's arrived.
    pub fn new_workspace_draft(&self) -> Option<&NewWorkspaceDraft> {
        self.records.new_workspace_draft.as_ref()
    }

    /// In the order they started, or last started again, once a followed chat's subscription has listed them.
    pub fn subagents(&self, chat: &ChatId) -> &[Arc<Subagent>] {
        self.subagents.of_chat(chat)
    }

    pub fn subagent(&self, chat: &ChatId, subagent: &SubagentId) -> Option<&Arc<Subagent>> {
        self.subagents.find(chat, subagent)
    }

    /// In the order they were made, once a followed chat's subscription has listed them.
    pub fn proposals(&self, chat: &ChatId) -> &[Arc<Proposal>] {
        self.proposals.of_chat(chat)
    }

    pub fn proposal(&self, chat: &ChatId, proposal: &ProposalId) -> Option<&Arc<Proposal>> {
        self.proposals.find(chat, proposal)
    }

    /// How `message`'s reply ended for the person hearing it, once a followed chat's subscription has listed them.
    /// `None` for a reply that wasn't read out, or hasn't ended.
    pub fn reply_heard(&self, chat: &ChatId, message: &MessageId) -> Option<&Arc<ReplyHeard>> {
        self.replies_heard.find(chat, message)
    }

    pub fn open_questions(&self, chat: &ChatId) -> &[Arc<OpenQuestion>] {
        self.open_questions.of_chat(chat)
    }

    pub fn replies_heard(&self, chat: &ChatId) -> &[Arc<ReplyHeard>] {
        self.replies_heard.of_chat(chat)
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
            || !Arc::ptr_eq(&self.now.starts, &self.then.starts)
            || !Arc::ptr_eq(&self.now.chat_references, &self.then.chat_references)
            || !Arc::ptr_eq(&self.now.terminals, &self.then.terminals)
            || self.workspaces()
            || !Arc::ptr_eq(&self.now.details, &self.then.details)
            || !Arc::ptr_eq(&self.now.workspace_errors, &self.then.workspace_errors)
            || self.agents()
    }

    /// Only a new connection changes it.
    pub fn agents(&self) -> bool {
        !Arc::ptr_eq(&self.now.agents, &self.then.agents)
    }

    pub fn workspace(&self, id: &WorkspaceId) -> bool {
        self.now.workspace(id) != self.then.workspace(id)
            || self.now.workspace_detail(id).map(|d| d.rev) != self.then.workspace_detail(id).map(|d| d.rev)
            || self.now.workspace_missing(id) != self.then.workspace_missing(id)
            || self.now.workspace_detail_error(id) != self.then.workspace_detail_error(id)
    }

    pub fn workspaces(&self) -> bool {
        self.now.directory.as_ref().map(Arc::as_ptr) != self.then.directory.as_ref().map(Arc::as_ptr)
    }

    pub(super) fn detail_changed(&self, id: &WorkspaceId) -> bool {
        self.now.details.get(id).and_then(Option::as_ref).map(Arc::as_ptr)
            != self.then.details.get(id).and_then(Option::as_ref).map(Arc::as_ptr)
    }

    pub fn comments(&self, workspace: &WorkspaceId) -> bool {
        self.detail_changed(workspace) && self.now.comments(workspace) != self.then.comments(workspace)
    }

    pub fn terminals(&self, workspace: &WorkspaceId) -> bool {
        self.now.terminals.get(workspace) != self.then.terminals.get(workspace)
            || self.now.terminals_error(workspace) != self.then.terminals_error(workspace)
    }

    pub fn subagents(&self, chat: &ChatId) -> bool {
        self.now.subagents.copies(chat) != self.then.subagents.copies(chat)
    }

    pub fn proposals(&self, chat: &ChatId) -> bool {
        self.now.proposals.copies(chat) != self.then.proposals.copies(chat)
    }

    pub fn open_questions(&self, chat: &ChatId) -> bool {
        self.now.open_questions.copies(chat) != self.then.open_questions.copies(chat)
    }

    pub fn replies_heard(&self, chat: &ChatId) -> bool {
        self.now.replies_heard.copies(chat) != self.then.replies_heard.copies(chat)
    }
}

#[derive(Clone, Debug)]
pub struct InWorkspace {
    pub(super) all: Snapshot,
    row: Arc<WorkspaceRow>,
}

impl Snapshot {
    /// A hidden view keeps its own records without pinning the entire workspace list at every visit.
    pub fn release_directory(&mut self) {
        self.directory = None;
    }

    pub fn in_workspace(&self, id: &WorkspaceId) -> Option<InWorkspace> {
        Some(self.showing_workspace(self.directory.as_ref()?.row(id)?.clone()))
    }

    /// The creation reply can open a pane before its row arrives. Only the list changes the directory.
    pub fn showing_workspace(&self, row: Arc<WorkspaceRow>) -> InWorkspace {
        InWorkspace { all: self.clone(), row }
    }
}

impl InWorkspace {
    pub fn release_directory(&mut self) {
        self.all.release_directory();
    }

    pub fn workspace(&self) -> &WorkspaceRow {
        &self.row
    }

    /// The project's permissions only predict pushes on workers that use its login.
    pub fn github_reach(&self, providers: Option<&protocol::client::providers::Configurations>) -> Option<&Reach> {
        let workspace = self.workspace();
        let managed = if workspace.provider.is_local() {
            self.all.hub_settings()?.local_project_github
        } else {
            providers?.display.get(&workspace.provider)?.project_github
        };
        if managed != Some(true) {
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
