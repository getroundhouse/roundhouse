use std::collections::HashSet;

use protocol::client::{ApiError, ObservationNotice};
use protocol::model::{GithubAccountId, GithubAppId, Rev, WorkspaceId};
use tracing::{debug, warn};

use super::failing::{self, Keeping};
use super::file::Write;
use super::kept::{Change, Changed, Said, Step, Table};
use super::kinds::{ChatKey, GoesWith, Kind};
use super::tables::Gone;
use crate::hub::Hub;
use crate::store::{Fact, Record, Store, WorkspaceFact};

/// Hold across a related record change so readers see both at the same boundary.
pub(crate) struct Changing<'a> {
    pub(in crate::hub) hub: &'a Hub,
    _guard: tokio::sync::MutexGuard<'a, ()>,
}

impl Changing<'_> {
    pub(in crate::hub) async fn read<K: Kind>(
        &self,
        of: K::Of,
        value: K::Value,
        read_at_ms: i64,
    ) -> Result<(), ApiError> {
        self.hub.changed_observation_held::<K>(of, |_| Change::Read { value, read_at_ms }).await
    }

    /// A retired source can be assigned again. Even if we can't tell old clients,
    /// a new list must never inherit its saved choices.
    pub(in crate::hub) async fn forget_catalogs(&self, gone: impl Fn(&protocol::model::ModelListKey) -> bool) {
        use super::kinds::ModelCatalog;

        let observations = &self.hub.observations;
        for of in observations.kept_of::<ModelCatalog>().into_iter().filter(gone) {
            if self.hub.changed_observation_held::<ModelCatalog>(of.clone(), |_| Change::Gone).await.is_err() {
                observations.tables.lock().model_catalog.forget(&of, &observations.writer);
            }
        }
    }
}

impl Hub {
    /// A read that finds what's kept tells clients nothing and moves no revision. One that began before the read kept,
    /// and lands after it, is dropped.
    pub(crate) async fn observation_read<K: Kind>(&self, of: K::Of, value: K::Value, read_at_ms: i64) -> Keeping {
        self.holding_observations().await.read::<K>(of, value, read_at_ms).await.into()
    }

    /// `wanted` is asked under the lock every change takes, so whatever stops wanting it and then forgets what's kept
    /// finds the read either kept by then, and forgets it, or never made.
    pub(crate) async fn observation_read_while<K: Kind>(
        &self,
        of: K::Of,
        value: K::Value,
        read_at_ms: i64,
        wanted: impl FnOnce() -> bool,
    ) -> Keeping {
        self.change_observation_while::<K>(of, wanted, |_| Change::Read { value, read_at_ms }).await
    }

    /// Merges a hearing into an observation, for a kind whose every hearing says only part of it. It's under the lock
    /// every change takes, so of two at once, each merges what the other left, and a hearing that lands late isn't
    /// dropped.
    pub(crate) async fn observation_updated<K: Kind>(
        &self,
        of: K::Of,
        heard_at_ms: i64,
        merge: impl FnOnce(Option<&K::Value>) -> K::Value,
    ) -> Keeping {
        let held = of.clone();
        self.change_observation::<K>(of, |table| Change::Merged { value: merge(table.value(&held)), heard_at_ms }).await
    }

    /// Unlike [`Hub::observation_read`], it drops nothing as a late read, since a value worked out from what's kept now
    /// is never older than one worked out before. So whatever works out a kind works each out in turn.
    pub(crate) async fn observation_worked_out<K: Kind>(&self, of: K::Of, value: K::Value, as_of_ms: i64) -> Keeping {
        self.change_observation::<K>(of, |_| Change::WorkedOut { value, as_of_ms }).await
    }

    /// Works the observation out again, under the lock every change takes, so a read that lands meanwhile isn't undone.
    pub(crate) async fn observation_worked_out_again<K: Kind>(
        &self,
        of: K::Of,
        again: impl FnOnce(&mut K::Value),
    ) -> Keeping {
        let _changing = self.observations.lock_changing().await;
        let kept = K::table(&mut self.observations.tables.lock()).said(&of).cloned();
        let Some(Said { mut value, read_at_ms, .. }) = kept else { return Ok(()).into() };
        again(&mut value);
        self.changed_observation_held::<K>(of, |_| Change::WorkedOut { value, as_of_ms: read_at_ms }).await.into()
    }

    /// `None` where it isn't known, which is never taken for "none".
    pub(crate) fn observation_value<K: Kind>(&self, of: &K::Of) -> Option<K::Value> {
        self.observations.value_of::<K>(of)
    }

    /// What was read before isn't current, so each stays as of when it was read until its next read.
    pub(crate) async fn observations_kept_current<K: Kind>(&self) {
        let _changing = self.observations.lock_changing().await;
        K::table(&mut self.observations.tables.lock()).all_kept_current = true;
    }

    pub(crate) async fn observations_no_longer_kept<K: Kind>(&self) {
        {
            let _changing = self.observations.lock_changing().await;
            K::table(&mut self.observations.tables.lock()).all_kept_current = false;
        }
        for of in self.observations.kept_of::<K>() {
            let at_ms = self.now_ms();
            self.change_observation::<K>(of, |_| Change::NoLongerKeptWithItsKind { at_ms }).await;
        }
    }

    pub(crate) async fn holding_observations(&self) -> Changing<'_> {
        Changing { hub: self, _guard: self.observations.lock_changing().await }
    }

    pub(crate) async fn observation_gone<K: Kind>(&self, of: K::Of) -> Keeping {
        self.change_observation::<K>(of, |_| Change::Gone).await
    }

    /// Checked under the lock every change takes, so a concurrent update can't be wiped out by a stale read.
    pub(crate) async fn observation_gone_if<K: Kind>(
        &self,
        of: K::Of,
        gone: impl FnOnce(&K::Value) -> bool,
    ) -> Keeping {
        let _changing = self.observations.lock_changing().await;
        if !self.observations.value_of::<K>(&of).as_ref().is_some_and(gone) {
            return Ok(()).into();
        }
        self.changed_observation_held::<K>(of, |_| Change::Gone).await.into()
    }

    /// Forgets the observations `gone` picks out, under the lock every change takes from before it picks them out, so a
    /// read kept while it was still wanted is forgotten, and one that asks after finds it isn't wanted.
    pub(crate) async fn observations_gone_where<K: Kind>(&self, gone: impl Fn(&K::Of) -> bool) -> Keeping {
        let _changing = self.observations.lock_changing().await;
        for of in self.observations.kept_of::<K>().into_iter().filter(|of| gone(of)) {
            if let Err(e) = self.changed_observation_held::<K>(of, |_| Change::Gone).await {
                return Err(e).into();
            }
        }
        Ok(()).into()
    }

    /// One operation, so no kind is left out. Called once the workspace's record is discarded, so a read that lands
    /// after is never kept.
    pub(crate) async fn workspace_observations_gone(&self, id: &WorkspaceId) {
        let _changing = self.observations.lock_changing().await;
        if let Err(e) = self.forget_observations_of(&|goes_with| goes_with.workspace() == Some(id)).await {
            warn!(
                name: "observation.workspace_unforgotten",
                workspace_id = %id,
                error = e.message,
                "Couldn't forget the observations of a workspace that's gone"
            );
        }
    }

    /// Called once its record says it's archived, so a read that lands after is never kept. What a failure leaves is
    /// forgotten as the hub next starts.
    pub(crate) async fn worktree_observations_gone(&self, id: &WorkspaceId) {
        let _changing = self.observations.lock_changing().await;
        if let Err(e) = self.forget_observations_of(&|goes_with| goes_with == GoesWith::Worktree(id)).await {
            warn!(
                name: "observation.worktree_unforgotten",
                workspace_id = %id,
                error = e.message,
                "Couldn't forget the observations of an archived workspace's worktree"
            );
        }
    }

    /// Called once the account's record is removed, so a read of its username that lands after is never kept.
    pub(crate) async fn github_account_observations_gone(&self, id: &GithubAccountId) {
        let _changing = self.observations.lock_changing().await;
        if let Err(e) = self.forget_observations_of(&|goes_with| goes_with == GoesWith::GithubAccount(id)).await {
            warn!(
                name: "observation.account_unforgotten",
                account = %id,
                error = e.message,
                "Couldn't forget the observations of a GitHub account that's gone"
            );
        }
    }

    pub(crate) async fn app_observations_gone(&self, id: GithubAppId) {
        let _changing = self.observations.lock_changing().await;
        if let Err(e) = self.forget_observations_of(&|goes_with| goes_with == GoesWith::App(&id)).await {
            warn!(
                name: "observation.app_unforgotten",
                app = %id,
                error = e.message,
                "Couldn't forget the observations of a GitHub App that's gone"
            );
        }
    }

    pub(crate) async fn observations_of_no_github_account_gone(&self) {
        let _changing = self.observations.lock_changing().await;
        let have = match self.blocking(Store::github_account_ids).await {
            Ok(have) => have,
            Err(e) => {
                return warn!(
                    name: "observation.accounts_unlisted",
                    error = e.message,
                    "Couldn't list GitHub accounts to forget the observations of those gone"
                );
            }
        };
        let gone = |goes_with: GoesWith<'_>| matches!(goes_with, GoesWith::GithubAccount(id) if !have.contains(id));
        if let Err(e) = self.forget_observations_of(&gone).await {
            warn!(
                name: "observation.accounts_unforgotten",
                error = e.message,
                "Couldn't forget the observations of GitHub accounts that are gone"
            );
        }
    }

    /// What a hub that stopped between removing a workspace and forgetting its observations left. The workspaces are
    /// listed under the lock every change takes, so none made since has one yet.
    pub(crate) async fn observations_of_no_workspace_gone(&self) {
        let _changing = self.observations.lock_changing().await;
        let workspaces = match self.workspace_list(true).await {
            Ok(workspaces) => workspaces,
            Err(e) => {
                return warn!(
                    name: "observation.workspaces_unlisted",
                    error = e.message,
                    "Couldn't list workspaces to forget the observations of those gone"
                );
            }
        };
        let have: HashSet<WorkspaceId> = workspaces.into_iter().map(|workspace| workspace.id).collect();
        let gone = |goes_with: GoesWith<'_>| goes_with.workspace().is_some_and(|id| !have.contains(id));
        if let Err(e) = self.forget_observations_of(&gone).await {
            warn!(
                name: "observation.workspaces_unforgotten",
                error = e.message,
                "Couldn't forget the observations of workspaces that are gone"
            );
        }
    }

    pub(crate) async fn chat_observations_gone(&self, key: &ChatKey) {
        let _changing = self.observations.lock_changing().await;
        if let Err(e) = self.forget_observations_of(&|goes_with| goes_with == GoesWith::Chat(key)).await {
            warn!(
                name: "observation.chat_unforgotten",
                chat_id = %key.chat_id,
                error = e.message,
                "Couldn't forget the observations of a chat that's gone"
            );
        }
    }

    /// Forgets the observations of `gone` under one revision, since a client compares a removal's revision only with
    /// what it holds of that observation and with its level's list. The caller holds the lock every change takes.
    async fn forget_observations_of(&self, gone: Gone<'_>) -> Result<(), ApiError> {
        let observations = &self.observations;
        if !observations.tables.lock().keep_of(gone) {
            // Nothing said to forget, nor tell of, but what keeps any goes with it all the same.
            observations.tables.lock().forget_of(gone, &observations.writer);
            return Ok(());
        }
        let rev = self.blocking(Store::next_rev).await?;
        for observation in observations.tables.lock().forget_of(gone, &observations.writer) {
            self.tell_of_observation(ObservationNotice::Removed { observation, rev });
        }
        Ok(())
    }

    pub(crate) async fn observations_written(&self) {
        self.observations.writer.written().await;
    }

    #[cfg(test)]
    pub(crate) fn pending_observation_writes(&self) -> usize {
        self.observations.writer.pending()
    }

    /// Changes an observation under the lock every change takes, from before it takes a revision until clients are
    /// told, so a list of records has every change its revision takes in. Its write to the file is queued under the
    /// lock, so the file is written in order, and made after, so no list waits on the file.
    pub(super) async fn change_observation<K: Kind>(
        &self,
        of: K::Of,
        change: impl FnOnce(&Table<K>) -> Change<K::Value>,
    ) -> Keeping {
        self.change_observation_while::<K>(of, || true, change).await
    }

    pub(super) async fn change_observation_while<K: Kind>(
        &self,
        of: K::Of,
        wanted: impl FnOnce() -> bool,
        change: impl FnOnce(&Table<K>) -> Change<K::Value>,
    ) -> Keeping {
        let _changing = self.observations.lock_changing().await;
        if !wanted() {
            return Ok(()).into();
        }
        self.changed_observation_held::<K>(of, change).await.into()
    }

    /// The caller holds the lock every change takes.
    pub(super) async fn changed_observation_held<K: Kind>(
        &self,
        of: K::Of,
        change: impl FnOnce(&Table<K>) -> Change<K::Value>,
    ) -> Result<(), ApiError> {
        let observations = &self.observations;
        let (step, doing) = {
            let mut tables = observations.tables.lock();
            let table = K::table(&mut tables);
            let change = change(table);
            let doing = change.doing();
            (table.step(&of, change), doing)
        };
        let changed = match step {
            Step::Same => return Ok(()),
            Step::Reread(said) => {
                observations.writer.write::<K>(of.clone(), Write::ReadAgain { read_at_ms: said.read_at_ms });
                K::table(&mut observations.tables.lock()).reread(&of, said);
                return Ok(());
            }
            Step::Reheard(said) => {
                let write = Write::Says { value: said.value.clone(), read_at_ms: said.read_at_ms };
                observations.writer.write::<K>(of.clone(), write);
                K::table(&mut observations.tables.lock()).reread(&of, said);
                return Ok(());
            }
            Step::Changed(changed) => changed,
        };
        let there = kept_only_with::<K>(&of, &changed);
        let rev = self.blocking(move |store| store.next_rev_while_there(there.as_ref())).await;
        let Some(rev) = rev.inspect_err(|e| failing::logged::<K>(&of, doing, e))? else {
            // A word about what's gone, as a read that lands after its workspace was removed or archived, of which
            // nothing is kept, not even what would keep it current.
            K::table(&mut observations.tables.lock()).keepers.remove(&of);
            debug!(name: "observation.of_nothing_there", table = K::FORM.table, "Kept nothing of a record that's gone");
            return Ok(());
        };
        self.keep_changed::<K>(&of, changed, rev);
        Ok(())
    }

    /// Keeps what changed under `rev`, in its table and the cache's file, and tells clients. The caller holds the lock
    /// every change takes.
    pub(super) fn keep_changed<K: Kind>(&self, of: &K::Of, changed: Changed<K::Value>, rev: Rev) {
        let observations = &self.observations;
        let notice = K::table(&mut observations.tables.lock()).change(of, changed, rev, &observations.writer);
        if let Some(super::subjects::GoesWith::Chat(chat)) = K::goes_with(of)
            && matches!(K::key(of), Some(protocol::model::ObservationKey::ChatCache { .. }))
        {
            self.chat_changed(chat, &[Fact::Expiration]);
        }
        if let Some(notice) = notice {
            self.tell_of_observation(notice);
        }
    }

    pub(super) fn tell_of_observation(&self, notice: ObservationNotice) {
        use protocol::model::ObservationKey::{WorkspaceLines, WorkspacePullRequest};

        if let WorkspaceLines { workspace_id } | WorkspacePullRequest { workspace_id } = notice.key() {
            self.store.workspace_changed(&workspace_id, WorkspaceFact::Observed);
        }
        self.notify(notice.into());
    }
}

/// What it says is kept only while the record it goes with is there, which the database says as it gives the change
/// its revision. Forgetting it needs no record.
pub(super) fn kept_only_with<K: Kind>(of: &K::Of, changed: &Changed<K::Value>) -> Option<Record> {
    match changed {
        Changed::Says(_) => K::goes_with(of).and_then(GoesWith::record),
        Changed::Gone => None,
    }
}
