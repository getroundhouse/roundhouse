use super::workspaces::RunningSetup;
use crate::model::{
    Branches, ChangeSummary, CommentDraft, DiffComment, Observed, OtherBuild, OwnPullRequestDetail, OwnPullRequestSaid,
    RepositoryUnseen, Rev, Terminal, Workspace, WorkspaceId,
};

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceDetail {
    #[n(1)]
    pub id: WorkspaceId,
    #[n(2)]
    pub path: Option<String>,
    #[n(3)]
    pub base_ref: Option<String>,
    #[n(4)]
    pub port_base: u16,
    #[n(5)]
    pub comment_draft: Option<CommentDraft>,
    /// The workspace revision for the saved draft. Each observation changes independently.
    #[n(6)]
    pub rev: Rev,
    #[n(7)]
    pub changes: Observed<ChangeSummary>,
    #[n(8)]
    pub branches: Observed<Branches>,
    #[n(9)]
    pub pull_request: Observed<OwnPullRequestDetail>,
    #[n(10)]
    pub unseen: Observed<Option<RepositoryUnseen>>,
    #[n(11)]
    pub build: Observed<OtherBuild>,
    /// Oldest first.
    #[n(12)]
    pub comments: Vec<DiffComment>,
    #[n(13)]
    pub summary: Observed<OwnPullRequestSaid>,
    /// Skipping changes independently of the workspace revision.
    #[n(14)]
    pub running_setup: Option<RunningSetup>,
    // Goes at client protocol 8. Early Client 7 hubs omit this and only offer the watched diff.
    #[n(15)]
    pub can_compare: Option<bool>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceTerminals {
    #[n(1)]
    pub id: WorkspaceId,
    /// In the order they opened.
    #[n(2)]
    pub terminals: Vec<Terminal>,
}

impl rrpc::Apply<Self> for WorkspaceTerminals {
    fn validate(&self, _: u64) -> rrpc::Result<()> {
        if self.terminals.iter().any(|v| v.workspace_id != self.id) {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, next: Self, through: u64) -> rrpc::Result<()> {
        if self.id != next.id {
            return Err(rrpc::Error::Malformed);
        }
        next.validate(through)?;
        *self = next;
        Ok(())
    }
}

/// A draft edit needn't send the changed files, or a checkout send all the comments again.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetailChange {
    #[n(1)]
    Saved {
        #[n(1)]
        path: Option<String>,
        #[n(2)]
        base_ref: Option<String>,
        #[n(3)]
        port_base: u16,
        #[n(4)]
        comment_draft: Option<CommentDraft>,
        #[n(5)]
        rev: Rev,
    },
    #[n(2)]
    Changes(#[n(1)] Observed<ChangeSummary>),
    #[n(3)]
    Branches(#[n(1)] Observed<Branches>),
    #[n(4)]
    PullRequest(#[n(1)] Box<Observed<OwnPullRequestDetail>>),
    #[n(5)]
    Unseen(#[n(1)] Observed<Option<RepositoryUnseen>>),
    #[n(6)]
    Build(#[n(1)] Observed<OtherBuild>),
    #[n(7)]
    Comments(#[n(1)] Vec<DiffComment>),
    #[n(8)]
    Summary(#[n(1)] Box<Observed<OwnPullRequestSaid>>),
    #[n(9)]
    Setup(#[n(1)] Option<RunningSetup>),
}

impl From<Workspace> for WorkspaceDetail {
    fn from(w: Workspace) -> Self {
        Self {
            id: w.id,
            path: w.path,
            base_ref: w.base_ref,
            port_base: w.port_base,
            rev: w.rev,
            comment_draft: w.comment_draft,
            changes: Observed::NotKnown,
            branches: Observed::NotKnown,
            pull_request: Observed::NotKnown,
            unseen: Observed::NotKnown,
            build: Observed::NotKnown,
            comments: Vec::new(),
            summary: Observed::NotKnown,
            running_setup: None,
            can_compare: None,
        }
    }
}

impl WorkspaceDetail {
    /// What to [`apply`](rrpc::Apply::apply) to make this `next`. A comment goes before the draft it was saved from.
    pub fn changes(&self, next: &Self) -> Vec<DetailChange> {
        fn changed<T: Clone + PartialEq>(before: &T, next: &T, of: fn(T) -> DetailChange) -> Option<DetailChange> {
            (before != next).then(|| of(next.clone()))
        }

        [
            changed(&self.comments, &next.comments, DetailChange::Comments),
            (self.rev != next.rev).then(|| DetailChange::Saved {
                path: next.path.clone(),
                base_ref: next.base_ref.clone(),
                port_base: next.port_base,
                comment_draft: next.comment_draft.clone(),
                rev: next.rev,
            }),
            changed(&self.running_setup, &next.running_setup, DetailChange::Setup),
            changed(&self.changes, &next.changes, DetailChange::Changes),
            changed(&self.branches, &next.branches, DetailChange::Branches),
            changed(&self.summary, &next.summary, |summary| DetailChange::Summary(Box::new(summary))),
            changed(&self.pull_request, &next.pull_request, |detail| DetailChange::PullRequest(Box::new(detail))),
            changed(&self.unseen, &next.unseen, DetailChange::Unseen),
            changed(&self.build, &next.build, DetailChange::Build),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

impl rrpc::Apply<DetailChange> for WorkspaceDetail {
    fn validate(&self, _: u64) -> rrpc::Result<()> {
        if self.comments.iter().any(|v| v.workspace_id != self.id) {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: DetailChange, through: u64) -> rrpc::Result<()> {
        match change {
            DetailChange::Saved { path, base_ref, port_base, comment_draft, rev } => {
                self.path = path;
                self.base_ref = base_ref;
                self.port_base = port_base;
                self.comment_draft = comment_draft;
                self.rev = rev;
            }
            DetailChange::Changes(value) => self.changes = value,
            DetailChange::Branches(value) => self.branches = value,
            DetailChange::PullRequest(value) => self.pull_request = *value,
            DetailChange::Unseen(value) => self.unseen = value,
            DetailChange::Build(value) => self.build = value,
            DetailChange::Comments(value) => self.comments = value,
            DetailChange::Summary(value) => self.summary = *value,
            DetailChange::Setup(value) => self.running_setup = value,
        }
        self.validate(through)
    }
}
