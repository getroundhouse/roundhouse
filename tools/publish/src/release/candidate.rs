//! A promotion can select only a release every target actually published. A staged feed may
//! still be waiting for recovery, so it cannot qualify a release for another channel.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context as _, ensure};
use distributions::Target;
use rayon::prelude::*;
use serde_json::Value;
use update_feed::{Channel, UpdateFeedKey};

use super::channel;
use super::feed::{Order, assets_of, is_full, order_of, parse_version, version_of};
use super::floors::kept;
use crate::signed::Signed;
use crate::store::Store;

pub(super) struct SourceFeed {
    target: Target,
    pair: Signed,
    full: BTreeMap<Order, Value>,
}

impl SourceFeed {
    pub(super) fn read(
        store: &dyn Store,
        key: UpdateFeedKey,
        target: Target,
        from: Channel,
    ) -> anyhow::Result<Option<Self>> {
        let name = from.selection(target.name());
        let Some(pair) = Signed::get(store, &name)? else { return Ok(None) };
        key.verify(&pair.file, &pair.signature).with_context(|| format!("checking {name}"))?;
        let mut full = BTreeMap::new();
        for asset in assets_of(&pair.file)? {
            if is_full(&asset)? {
                ensure!(full.insert(order_of(&asset)?, asset).is_none(), "duplicate full package in {name}");
            }
        }
        let (_, newest) = full.last_key_value().with_context(|| format!("no full package in {name}"))?;
        channel::check_target(&target.app_on(version_of(newest)?, from), &pair.file)?;
        Ok(Some(Self { target, pair, full }))
    }

    /// An intervening build can be unqualified. Only include it if an older
    /// installation needs it to cross a worker protocol or database boundary.
    pub(super) fn steps(&self, version: &str) -> anyhow::Result<Vec<Value>> {
        let order = parse_version(version)?;
        let chosen = self.full.get(&order).with_context(|| format!("{} lacks {version}", self.target.name()))?;
        ensure!(version_of(chosen)? == version, "different spelling of {version}");
        kept(self.full.range(..=order).map(|(_, asset)| asset.clone()).collect(), 0)
    }
}

/// Return the newest common full build strictly newer than the destination.
pub(super) fn newest(
    store: &dyn Store,
    key: UpdateFeedKey,
    from: Channel,
    baseline: Option<&str>,
) -> anyhow::Result<Option<String>> {
    let baseline = baseline.map(parse_version).transpose()?;
    let mut versions: Option<BTreeMap<Order, String>> = None;
    for target in Target::ALL {
        let Some(source) = SourceFeed::read(store, key, target, from)? else { return Ok(None) };
        if let Some(common) = &mut versions {
            common.retain(|order, version| {
                source.full.get(order).is_some_and(|full| full["Version"] == version.as_str())
            });
        } else {
            let mut common = BTreeMap::new();
            for (order, full) in &source.full {
                if Some(*order) > baseline {
                    common.insert(*order, version_of(full)?.to_owned());
                }
            }
            versions = Some(common);
        }
    }
    Ok(versions.and_then(|mut common| common.pop_last().map(|(_, version)| version)))
}

/// Capture a fixed candidate's inputs for the offline signer. Each target's metadata
/// has its own object keys, so all five can use the same work directory.
pub(super) fn prepare(
    store: &dyn Store,
    key: UpdateFeedKey,
    from: Channel,
    version: &str,
    work: &Path,
) -> anyhow::Result<()> {
    parse_version(version)?;
    ensure!(!work.join("feed").try_exists()?, "use a fresh work directory");
    Target::ALL.par_iter().try_for_each(|&target| {
        let run = super::Run { dir: work.to_owned(), target, key, channel: from };
        let source = SourceFeed::read(store, key, target, from)?
            .with_context(|| format!("no {} feed for {}", from.name(), target.name()))?;
        let steps = source.steps(version)?;
        for (i, full) in steps.iter().enumerate() {
            let plan = run.plan(version_of(full)?);
            let latest = source.full.last_key_value().is_some_and(|(_, newest)| newest == full);
            let build = super::prepare::collect_build(store, &run, &plan, &source.pair, full, latest)?;
            super::floors::steps_from(&steps[..i], plan.version, &build.floors)?;
            super::prepare::check_sizes(store, &plan, &build, &[full])?;
        }
        crate::signed::write_pair(&run.feed(), &run.selection(), &source.pair)
    })
}
