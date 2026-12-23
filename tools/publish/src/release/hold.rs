//! A qualification run holds full packages while the source channel keeps publishing.
//! A hold affects retention only. Activating a feed still requires signed builds and selections.

use std::collections::BTreeMap;

use anyhow::{Context as _, ensure};
use distributions::Target;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use update_feed::Channel;

use super::candidate::SourceFeed;
use super::feed::version_of;
use super::promote::Job;
use crate::store::{Folder, Store};

#[derive(Serialize, Deserialize)]
pub(super) struct Hold {
    from: Channel,
    version: String,
    steps: BTreeMap<String, Vec<String>>,
    ready: bool,
}

fn name(to: Channel) -> String {
    format!("staging/qualification/{}.json", to.name())
}

fn versions(assets: &[Value]) -> anyhow::Result<Vec<String>> {
    assets.iter().map(|asset| Ok(version_of(asset)?.to_owned())).collect()
}

impl Hold {
    pub(super) fn read(store: &dyn Store, to: Channel) -> anyhow::Result<Option<Self>> {
        store.get(&name(to))?.map(|bytes| serde_json::from_slice(&bytes)).transpose().map_err(Into::into)
    }

    pub(super) fn release(&self, store: &dyn Store, to: Channel, version: &str) -> anyhow::Result<()> {
        if self.version == version {
            store.delete(&name(to))?;
        }
        Ok(())
    }

    pub(super) fn protects(&self, target: Target, version: &str) -> bool {
        self.steps.get(target.name()).is_some_and(|steps| steps.iter().any(|v| v == version))
    }

    pub(super) fn covers(
        &self,
        from: Channel,
        version: &str,
        target: Target,
        assets: &[Value],
    ) -> anyhow::Result<bool> {
        Ok(self.ready
            && self.from == from
            && self.version == version
            && self.steps.get(target.name()) == Some(&versions(assets)?))
    }
}

impl Job<'_> {
    /// Write the hold before checking the live source again. A prune that missed the
    /// hold has already replaced its feed, so we would see the candidate disappear.
    pub(crate) fn hold(&self, store: &dyn Store, from: Channel, version: &str) -> anyhow::Result<()> {
        let inputs = Folder(self.work.join("feed"));
        let steps = |store: &dyn Store, target| {
            let source = SourceFeed::read(store, self.key, target, from)?.context("missing source feed")?;
            versions(&source.steps(version)?)
        };
        let mut hold = Hold { from, version: version.to_owned(), steps: BTreeMap::new(), ready: false };
        for target in Target::ALL {
            hold.steps.insert(target.name().to_owned(), steps(&inputs, target)?);
        }
        let save = |hold: &Hold| store.put(&name(self.to), serde_json::to_vec(hold)?, "application/json");
        save(&hold)?;
        let checked = Target::ALL.par_iter().try_for_each(|&target| -> anyhow::Result<()> {
            ensure!(steps(store, target)? == hold.steps[target.name()], "upgrade path changed before qualification");
            Ok(())
        });
        if let Err(error) = checked {
            store.delete(&name(self.to))?;
            return Err(error);
        }
        hold.ready = true;
        save(&hold)
    }

    pub(crate) fn unhold(&self, store: &dyn Store, version: &str) -> anyhow::Result<()> {
        let Some(hold) = Hold::read(store, self.to)? else { return Ok(()) };
        ensure!(hold.version == version, "another candidate is held");
        hold.release(store, self.to, version)?;
        // A failed candidate can age out while held. Only consider the original signed
        // packages for deletion and recheck both channels, including staged selections.
        let inputs = Folder(self.work.join("feed"));
        Target::ALL.par_iter().try_for_each(|&target| {
            let Some(source) = SourceFeed::read(&inputs, self.key, target, hold.from)? else { return Ok(()) };
            let steps = source.steps(version)?;
            if !hold.covers(hold.from, version, target, &steps)? {
                return Ok(());
            }
            let candidates = steps.iter().collect::<Vec<_>>();
            super::upload::prune(store, &self.run(target), &candidates, None)
        })
    }
}
