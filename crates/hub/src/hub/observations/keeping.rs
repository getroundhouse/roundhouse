use tracing::warn;

use super::failing::Keeping;
use super::keepers::Keeper;
use super::kept::Change;
use super::kinds::Kind;
use crate::hub::Hub;
use crate::store::Store;

impl Hub {
    /// What was read before isn't current until the next read. Another that kept it stops, so it's as its kind says
    /// once unkept.
    pub(crate) async fn observation_kept_by<K: Kind>(&self, of: K::Of, keeper: Keeper) -> Keeping {
        self.change_observation::<K>(of, |_| Change::KeptBy { keeper, at_ms: self.now_ms() }).await
    }

    /// Has `keeper` stop keeping the observation, which is then as of `at_ms` for a kind that's as of then, so what one
    /// keeper lets go of together is as of one time. Changes nothing where another keeps it.
    pub(crate) async fn observation_no_longer_kept_by<K: Kind>(
        &self,
        of: K::Of,
        keeper: Keeper,
        at_ms: i64,
    ) -> Keeping {
        self.change_observation::<K>(of, |_| Change::NoLongerKeptBy { keeper, at_ms }).await
    }

    /// `wanted` is asked under the lock every change takes, so what `keeper` says as it goes is either kept before
    /// [`Hub::keeper_went`] lets go of it, or never kept.
    pub(crate) async fn observation_said_by_while<K: Kind>(
        &self,
        of: K::Of,
        keeper: Keeper,
        value: K::Value,
        read_at_ms: i64,
        wanted: impl FnOnce() -> bool,
    ) -> Keeping {
        let _changing = self.observations.changing.lock().await;
        if !wanted() {
            return Ok(()).into();
        }
        let kept =
            self.changed_observation_held::<K>(of.clone(), |_| Change::KeptBy { keeper, at_ms: self.now_ms() }).await;
        match kept {
            Ok(()) => self.changed_observation_held::<K>(of, |_| Change::Read { value, read_at_ms }).await.into(),
            Err(e) => Err(e).into(),
        }
    }

    pub(crate) fn observation_is_kept_current<K: Kind>(&self, of: &K::Of) -> bool {
        K::table(&mut self.observations.tables.lock()).kept_current(of)
    }

    /// One operation under one revision, so no kind is left out. A failure leaves each saying what it said, though
    /// nothing keeps it.
    pub(crate) async fn keeper_went(&self, keeper: Keeper) {
        let _changing = self.observations.changing.lock().await;
        let (observations, at_ms) = (&self.observations, self.now_ms());
        let changes = observations.tables.lock().change_as_it_goes(keeper, at_ms);
        let rev = if changes { self.blocking(Store::next_rev).await.map(Some) } else { Ok(None) };
        let rev = rev.unwrap_or_else(|e| {
            warn!(
                name: "observation.keeper_unsaid",
                ?keeper,
                error = e.message,
                "Couldn't say what's of what kept observations once it went"
            );
            None
        });
        for notice in observations.tables.lock().keeper_went(keeper, at_ms, rev, &observations.writer) {
            self.tell_of_observation(notice);
        }
    }

    /// Forgets what the cache file kept of observations that were only true of what kept them. It runs as the hub
    /// starts, once it has carried on with what an earlier hub left.
    pub(crate) async fn unkept_observations_gone(&self) {
        let _changing = self.observations.changing.lock().await;
        let observations = &self.observations;
        if !observations.tables.lock().keep_unkept() {
            return;
        }
        let rev = match self.blocking(Store::next_rev).await {
            Ok(rev) => rev,
            Err(e) => {
                return warn!(
                    name: "observation.unkept_unforgotten",
                    error = e.message,
                    "Couldn't forget what nothing keeps of what's only true while it's kept"
                );
            }
        };
        for notice in observations.tables.lock().forget_unkept(rev, &observations.writer) {
            self.tell_of_observation(notice);
        }
    }
}
