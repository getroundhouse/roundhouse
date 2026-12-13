use protocol::client::ObservationNotice;
use protocol::model::{Level, Observation, ObservationKey, Rev};

use super::file::{self, Row, Write};
use super::github_kinds::{
    GithubAppBot, GithubAppSaid, GithubOwnerPicture, GithubProfile, GithubRepository, GithubUsername, InstalledOn,
    RepositoryReach, RepositoryUnlinked,
};
use super::hub_kinds::{ProviderDeclared, ReleaseOffered};
use super::keepers::Keeper;
use super::kept::{Changed, Step, Table};
use super::kinds::{
    AccountIdentity, AccountLimits, Form, GoesWith, Kind, ModelCatalog, Referenced, SessionCache, SessionContext,
    SessionTodos, SessionToolServers, WaitRead, WorkspaceChanges, WorkspaceLines, WorkspacePullRequest,
    WorkspacePullRequestDetail, WorkspaceRepositoryUnseen,
};
use super::workspace_kinds::{ChildWorktreeBranches, WorkspaceBranches, WorkspaceWorkerBuild};
use super::writer::Writer;
use crate::cache_file::CacheFile;

#[derive(Default)]
pub(crate) struct Tables {
    pub(super) workspace_lines: Table<WorkspaceLines>,
    pub(super) workspace_changes: Table<WorkspaceChanges>,
    pub(super) referenced: Table<Referenced>,
    pub(super) workspace_pull_request: Table<WorkspacePullRequest>,
    pub(super) workspace_pull_request_detail: Table<WorkspacePullRequestDetail>,
    pub(super) workspace_repository_unseen: Table<WorkspaceRepositoryUnseen>,
    pub(super) workspace_branches: Table<WorkspaceBranches>,
    pub(super) workspace_worker_build: Table<WorkspaceWorkerBuild>,
    pub(super) repository_reach: Table<RepositoryReach>,
    pub(super) github_owner_picture: Table<GithubOwnerPicture>,
    pub(super) github_repository: Table<GithubRepository>,
    pub(super) repository_unlinked: Table<RepositoryUnlinked>,
    pub(super) github_username: Table<GithubUsername>,
    pub(super) github_app_said: Table<GithubAppSaid>,
    pub(super) github_app_bot: Table<GithubAppBot>,
    pub(super) installed_on: Table<InstalledOn>,
    pub(super) model_catalog: Table<ModelCatalog>,
    pub(super) account_identity: Table<AccountIdentity>,
    pub(super) account_limits: Table<AccountLimits>,
    pub(super) session_context: Table<SessionContext>,
    pub(super) session_todos: Table<SessionTodos>,
    pub(super) session_tool_servers: Table<SessionToolServers>,
    pub(super) session_cache: Table<SessionCache>,
    pub(super) wait_read: Table<WaitRead>,
    pub(super) provider_declared: Table<ProviderDeclared>,
    pub(super) release_offered: Table<ReleaseOffered>,
    pub(super) child_worktree_branches: Table<ChildWorktreeBranches>,
    pub(super) github_profile: Table<GithubProfile>,
}

pub(super) type Gone<'a> = &'a (dyn Fn(GoesWith<'_>) -> bool + Sync);

pub(super) trait AnyTable {
    fn form(&self) -> Option<Form>;
    fn listed(&self, level: &Level) -> Vec<Observation>;
    fn load(&mut self, file: &CacheFile, rev: Rev) -> rusqlite::Result<()>;
    fn keeps_of(&self, gone: Gone<'_>) -> bool;
    fn forget_of(&mut self, gone: Gone<'_>, writer: &Writer) -> Vec<ObservationKey>;
    fn changes_as_it_goes(&self, keeper: Keeper, at_ms: i64) -> bool;
    /// With no `rev`, as where the database gives none, it only lets go of them, and each says what it said.
    fn keeper_went(&mut self, keeper: Keeper, at_ms: i64, rev: Option<Rev>, writer: &Writer) -> Vec<ObservationNotice>;
    fn keeps_unkept(&self) -> bool;
    fn forget_unkept(&mut self, rev: Rev, writer: &Writer) -> Vec<ObservationNotice>;
}

impl<K: Kind> AnyTable for Table<K> {
    fn form(&self) -> Option<Form> {
        (!K::IN_MEMORY_ALONE).then_some(K::FORM)
    }

    fn listed(&self, level: &Level) -> Vec<Observation> {
        let at_level =
            self.kept.iter().filter(|(of, _)| K::key(of).and_then(|key| key.level()).as_ref() == Some(level));
        at_level.filter_map(|(of, kept)| K::observation(of, kept.said.observed(), kept.rev)).collect()
    }

    fn load(&mut self, file: &CacheFile, rev: Rev) -> rusqlite::Result<()> {
        if K::IN_MEMORY_ALONE {
            return Ok(());
        }
        for Row { of, value, read_at_ms } in file::load::<K>(file)? {
            self.keep_loaded(of, value, read_at_ms, rev);
        }
        Ok(())
    }

    fn keeps_of(&self, gone: Gone<'_>) -> bool {
        self.kept.keys().any(|of| K::goes_with(of).is_some_and(gone))
    }

    fn forget_of(&mut self, gone: Gone<'_>, writer: &Writer) -> Vec<ObservationKey> {
        self.keepers.retain(|of, _| !K::goes_with(of).is_some_and(gone));
        let forgotten: Vec<K::Of> = self.kept.keys().filter(|of| K::goes_with(of).is_some_and(gone)).cloned().collect();
        for of in &forgotten {
            self.kept.remove(of);
            writer.write::<K>(of.clone(), Write::Gone);
        }
        forgotten.iter().filter_map(K::key).collect()
    }

    fn changes_as_it_goes(&self, keeper: Keeper, at_ms: i64) -> bool {
        let unkept = |of: &K::Of| self.unkept(of, K::UNKEPT.at(at_ms));
        self.kept_by_keeper(keeper).iter().any(|of| matches!(unkept(of), Step::Changed(_)))
    }

    fn keeper_went(&mut self, keeper: Keeper, at_ms: i64, rev: Option<Rev>, writer: &Writer) -> Vec<ObservationNotice> {
        let mut notices = Vec::new();
        for of in self.kept_by_keeper(keeper) {
            self.keepers.remove(&of);
            if let (Some(rev), Step::Changed(changed)) = (rev, self.unkept(&of, K::UNKEPT.at(at_ms))) {
                notices.extend(self.change(&of, changed, rev, writer));
            }
        }
        notices
    }

    fn keeps_unkept(&self) -> bool {
        !self.unkept_of_a_kind_gone_once_unkept().is_empty()
    }

    fn forget_unkept(&mut self, rev: Rev, writer: &Writer) -> Vec<ObservationNotice> {
        let unkept = self.unkept_of_a_kind_gone_once_unkept();
        unkept.iter().filter_map(|of| self.change(of, Changed::Gone, rev, writer)).collect()
    }
}

impl Tables {
    /// Each kind's table, the one list of every kind the store keeps.
    pub(super) fn each(&mut self) -> [&mut dyn AnyTable; 28] {
        let Tables {
            workspace_lines,
            workspace_changes,
            referenced,
            workspace_pull_request,
            workspace_pull_request_detail,
            workspace_repository_unseen,
            workspace_branches,
            workspace_worker_build,
            repository_reach,
            github_owner_picture,
            github_repository,
            repository_unlinked,
            github_username,
            github_app_said,
            github_app_bot,
            installed_on,
            model_catalog,
            account_identity,
            account_limits,
            session_context,
            session_todos,
            session_tool_servers,
            session_cache,
            wait_read,
            provider_declared,
            release_offered,
            child_worktree_branches,
            github_profile,
        } = self;
        [
            workspace_lines,
            workspace_changes,
            referenced,
            workspace_pull_request,
            workspace_pull_request_detail,
            workspace_repository_unseen,
            workspace_branches,
            workspace_worker_build,
            repository_reach,
            github_owner_picture,
            github_repository,
            repository_unlinked,
            github_username,
            github_app_said,
            github_app_bot,
            installed_on,
            model_catalog,
            account_identity,
            account_limits,
            session_context,
            session_todos,
            session_tool_servers,
            session_cache,
            wait_read,
            provider_declared,
            release_offered,
            child_worktree_branches,
            github_profile,
        ]
    }

    pub(super) fn listed(&mut self, level: &Level) -> Vec<Observation> {
        self.each().iter().flat_map(|table| table.listed(level)).collect()
    }

    pub(super) fn keep_of(&mut self, gone: Gone<'_>) -> bool {
        self.each().iter().any(|table| table.keeps_of(gone))
    }

    pub(super) fn forget_of(&mut self, gone: Gone<'_>, writer: &Writer) -> Vec<ObservationKey> {
        self.each().into_iter().flat_map(|table| table.forget_of(gone, writer)).collect()
    }

    pub(super) fn change_as_it_goes(&mut self, keeper: Keeper, at_ms: i64) -> bool {
        self.each().iter().any(|table| table.changes_as_it_goes(keeper, at_ms))
    }

    pub(super) fn keeper_went(
        &mut self,
        keeper: Keeper,
        at_ms: i64,
        rev: Option<Rev>,
        writer: &Writer,
    ) -> Vec<ObservationNotice> {
        self.each().into_iter().flat_map(|table| table.keeper_went(keeper, at_ms, rev, writer)).collect()
    }

    pub(super) fn keep_unkept(&mut self) -> bool {
        self.each().iter().any(|table| table.keeps_unkept())
    }

    pub(super) fn forget_unkept(&mut self, rev: Rev, writer: &Writer) -> Vec<ObservationNotice> {
        self.each().into_iter().flat_map(|table| table.forget_unkept(rev, writer)).collect()
    }

    pub(super) fn forms() -> Vec<Form> {
        Tables::default().each().iter().filter_map(|table| table.form()).collect()
    }
}
