use std::sync::Arc;

use rrpc::minicbor::{Decoder, Encode, Encoder, decode as input, encode as output};

use super::Expiration;
use crate::model::{
    BranchName, LineCounts, Observed, Phase, ProjectId, ProviderName, PullRequestLink, PullRequestLinked,
    PullRequestNumber, RepositoryId, Rev, SetupStatus, Title, TitleSource, Workspace, WorkspaceId, WorkspaceStatus,
};

#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceIndex {
    /// All workspaces, including archived ones, in workspace ID order. Snapshots share unchanged rows.
    #[n(1)]
    #[cbor(encode_with = "encode_rows", decode_with = "decode_rows")]
    pub workspaces: Vec<Arc<WorkspaceRow>>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceChange {
    #[n(1)]
    Put(
        #[n(1)]
        #[cbor(encode_with = "WorkspaceRow::encode", decode_with = "decode_row")]
        Arc<WorkspaceRow>,
    ),
    #[n(2)]
    Remove(#[n(1)] WorkspaceId),
    #[n(3)]
    Activity {
        #[n(1)]
        id: WorkspaceId,
        #[n(2)]
        activity: WorkspaceActivity,
    },
    #[n(4)]
    Revision {
        #[n(1)]
        id: WorkspaceId,
        #[n(2)]
        rev: Rev,
    },
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListedPullRequest {
    #[n(1)]
    pub number: PullRequestNumber,
    #[n(2)]
    pub phase: Phase,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceRow {
    #[n(1)]
    pub id: WorkspaceId,
    #[n(2)]
    pub project_id: ProjectId,
    #[n(3)]
    pub repository_id: Option<RepositoryId>,
    #[n(4)]
    pub name: String,
    #[n(5)]
    pub branch: BranchName,
    #[n(6)]
    pub status: WorkspaceStatus,
    #[n(7)]
    pub provider: ProviderName,
    #[n(8)]
    pub created_at_ms: i64,
    #[n(9)]
    pub archived_at_ms: Option<i64>,
    #[n(10)]
    pub user_active_at_ms: Option<i64>,
    #[n(11)]
    pub setup: SetupStatus,
    /// Revision of the workspace record. Activity and observations can change independently.
    #[n(12)]
    pub rev: Rev,
    #[n(13)]
    #[cbor(decode_with = "Title::decode_optional")]
    pub title: Option<Title>,
    #[n(14)]
    pub title_source: TitleSource,
    #[n(15)]
    pub pull_request_link: Option<PullRequestLinked>,
    #[n(16)]
    pub activity: WorkspaceActivity,
    #[n(17)]
    pub lines: Observed<LineCounts>,
    #[n(18)]
    pub pull_request: Option<ListedPullRequest>,
}

impl From<&Workspace> for WorkspaceRow {
    /// A newly created workspace, before its first chat or observation.
    fn from(w: &Workspace) -> Self {
        Self {
            id: w.id.clone(),
            project_id: w.project_id.clone(),
            repository_id: w.repository_id.clone(),
            name: w.name.clone(),
            branch: w.branch.clone(),
            status: w.status,
            provider: w.provider.clone(),
            created_at_ms: w.created_at_ms,
            archived_at_ms: w.archived_at_ms,
            user_active_at_ms: w.user_active_at_ms,
            setup: w.setup,
            rev: w.rev,
            title: w.title.clone(),
            title_source: w.title_source,
            pull_request_link: w.pull_request_link.clone(),
            activity: WorkspaceActivity::default(),
            lines: Observed::NotKnown,
            pull_request: None,
        }
    }
}

impl WorkspaceRow {
    pub fn pull_request_linked(&self) -> Option<&PullRequestLink> {
        self.pull_request_link.as_ref().and_then(|linked| linked.link.as_ref())
    }

    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }

    pub fn last_active_at_ms(&self) -> i64 {
        self.user_active_at_ms.map_or(self.created_at_ms, |at| at.max(self.created_at_ms))
    }

    pub fn oldest_first(&self, other: &Self) -> std::cmp::Ordering {
        (self.created_at_ms, &self.id).cmp(&(other.created_at_ms, &other.id))
    }
}

fn encode_rows<C, W: output::Write>(
    rows: &[Arc<WorkspaceRow>],
    e: &mut Encoder<W>,
    ctx: &mut C,
) -> Result<(), output::Error<W::Error>> {
    e.array(u64::try_from(rows.len()).map_err(output::Error::custom)?)?;
    for row in rows {
        row.encode(e, ctx)?;
    }
    Ok(())
}

fn decode_rows<C>(d: &mut Decoder<'_>, ctx: &mut C) -> Result<Vec<Arc<WorkspaceRow>>, input::Error> {
    d.array_iter_with::<C, WorkspaceRow>(ctx)?.map(|row| row.map(Arc::new)).collect()
}

fn decode_row<C>(d: &mut Decoder<'_>, ctx: &mut C) -> Result<Arc<WorkspaceRow>, input::Error> {
    d.decode_with(ctx).map(Arc::new)
}

/// Only open chats contribute, except to `running` and `has_chats`.
#[rrpc::message]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceActivity {
    /// Counting lets a local read of one chat leave a second unread chat visible.
    #[n(1)]
    pub unread: u32,
    #[n(3)]
    pub drafted: bool,
    /// Absolute times let the next clock take over when the first expires without another hub read.
    #[n(5)]
    pub expirations: Vec<Expiration>,
    /// Includes chats waiting for approval and background tasks other than waits.
    #[n(6)]
    pub running: u32,
    #[n(7)]
    pub has_chats: bool,
    /// Chats marked `Work::Working`, including those with a subagent still at work.
    #[n(8)]
    pub working: u32,
    #[n(9)]
    pub background: u32,
    #[n(10)]
    pub stopped_short: u32,
    #[n(11)]
    pub waiting_for_approval: u32,
    /// Cards awaiting a reply. A chat can have several while its agent keeps working.
    #[n(12)]
    pub open_questions: u32,
}

impl WorkspaceIndex {
    fn position(&self, id: &WorkspaceId) -> Result<usize, usize> {
        self.workspaces.binary_search_by(|row| row.id.cmp(id))
    }

    pub fn get(&self, id: &WorkspaceId) -> Option<&WorkspaceRow> {
        self.shared(id).map(Arc::as_ref)
    }

    pub fn shared(&self, id: &WorkspaceId) -> Option<&Arc<WorkspaceRow>> {
        self.position(id).ok().map(|i| &self.workspaces[i])
    }
}

impl rrpc::Apply<WorkspaceChange> for WorkspaceIndex {
    fn validate(&self, _: u64) -> rrpc::Result<()> {
        if self.workspaces.windows(2).any(|pair| pair[0].id >= pair[1].id) {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: WorkspaceChange, _: u64) -> rrpc::Result<()> {
        match change {
            WorkspaceChange::Put(row) => match self.position(&row.id) {
                Ok(i) => self.workspaces[i] = row,
                Err(i) => self.workspaces.insert(i, row),
            },
            WorkspaceChange::Activity { id, activity } => {
                let i = self.position(&id).map_err(|_| rrpc::Error::Malformed)?;
                Arc::make_mut(&mut self.workspaces[i]).activity = activity;
            }
            WorkspaceChange::Revision { id, rev } => {
                let i = self.position(&id).map_err(|_| rrpc::Error::Malformed)?;
                Arc::make_mut(&mut self.workspaces[i]).rev = rev;
            }
            WorkspaceChange::Remove(id) => {
                if let Ok(i) = self.position(&id) {
                    self.workspaces.remove(i);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rrpc::Apply;

    use super::{WorkspaceChange, WorkspaceIndex};
    use crate::fixtures::workspace_row;

    #[test]
    fn changing_a_single_workspace_keeps_the_index_ordered_and_unique() {
        let mut index = WorkspaceIndex::default();
        for id in ["z", "a", "m", "a"] {
            index.apply(WorkspaceChange::Put(workspace_row(id).into()), 1).unwrap();
        }
        let mut changed = workspace_row("m");
        changed.activity.unread = 2;
        let before = index.clone();
        let update = WorkspaceChange::Activity { id: changed.id.clone(), activity: changed.activity.clone() };
        index.apply(update.clone(), 2).unwrap();
        assert_eq!(before.get(&changed.id).unwrap().activity.unread, 0);
        assert!(std::sync::Arc::ptr_eq(&before.workspaces[0], &index.workspaces[0]));
        assert_eq!(WorkspaceIndex::default().apply(update, 2), Err(rrpc::Error::Malformed));
        assert_eq!(index.get(&"m".into()), Some(&changed));
        index.apply(WorkspaceChange::Remove("a".into()), 3).unwrap();
        assert_eq!(index.workspaces, [changed.into(), workspace_row("z").into()]);
        index.validate(3).unwrap();
        index.workspaces.reverse();
        assert_eq!(index.validate(3), Err(rrpc::Error::Malformed));
    }
}
