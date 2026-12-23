//! Commit the build before updating the mutable downloads and feeds. The workflow serializes writers per target.

use std::fs;

use anyhow::{Context as _, ensure};
use distributions::Plan;
use rayon::prelude::*;
use serde_json::Value;
use update_feed::Channel;

use super::feed::{assets_of, file_name, is_full, matches_bytes, version_of};
use super::manifest::{Manifest, stored};
use super::merge::{base, projection};
use super::prepare::base_of;
use super::record::signed_record;
use super::run::{Run, Source};
use crate::signed::{Signed, read_pair, write_pair};
use crate::store::Store;

pub(crate) fn upload(store: &dyn Store, run: &Run, version: &str) -> anyhow::Result<()> {
    let plan = run.plan(version);
    let feed = &plan.current;
    let pair = read_pair(&run.feed(), feed)?.filter(|pair| run.matches(pair));
    let pair = pair.context("the feed to publish isn't signed with the app's key")?;
    let before = base(run)?;
    let after = assets_of(&pair.file)?;
    let signed = match read_pair(&run.base(), &plan.manifest)? {
        Some(pair) => pair,
        None => read_pair(&run.feed(), &plan.manifest)?.context("missing build manifest")?,
    };
    let build = Manifest::signed(run, &plan, &signed)?;
    super::channel::verify(&plan, &signed.file, &pair.file)?;
    let additions = added(&before, &after, version)?;
    let hub_record = signed_record(run, version, &pair.file)?;
    ensure!(
        additions.iter().copied().eq(projection(&build, &plan.manifest, &before)?.iter()),
        "feed disagrees with the signed build"
    );
    let (published, source) = base_of(store, run)?;
    ensure!(published == read_pair(&run.base(), feed)?, "feed changed since prepare, start again");
    commit(store, run, &plan, &build, &signed, &additions)?;
    if let Some((name, record)) = hub_record
        && !record.reads_back(store, &name)?
    {
        record.put(store, &name)?;
    }
    publish_downloads(store, &plan)?;
    if source == Source::Legacy {
        // Stage Edge first so a retry can finish both publications with the same signed bytes.
        pair.put(store, &format!("staging/{feed}"))?;
        freeze(store, &plan, &pair)?;
        pair.activate(store, feed)?;
    } else {
        pair.publish(store, feed)?;
    }
    // A retry may omit a delta made against a different predecessor.
    let candidates = before.iter().chain(build.packages()).collect::<Vec<_>>();
    prune(store, run, &candidates, Some(&after))
}

/// A retry after the manifest became visible uses only the committed bytes. Before that point a new
/// packaging run can replace a partial upload, since no signed metadata points to those files yet.
fn commit(
    store: &dyn Store,
    run: &Run,
    plan: &Plan<'_>,
    build: &Manifest,
    signed: &Signed,
    additions: &[&Value],
) -> anyhow::Result<()> {
    let name = &plan.manifest;
    if let Some((pair, _)) = stored(store, run, plan)? {
        ensure!(&pair == signed, "{name} already describes a different build");
        build.verify_files(store, plan, additions)?;
        return write_pair(&run.feed(), name, signed);
    }
    ensure!(!run.base().join(name).exists(), "stored build disappeared");
    build.files(plan, additions).par_iter().try_for_each(|file| {
        let path = run.releases().join(file_name(file.description)?);
        let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        ensure!(
            matches_bytes(&data, file.description)?,
            "{} doesn't match the signed feed or manifest",
            path.display()
        );
        store.put(file.key, data, file.content_type)
    })?;
    store.put(&format!("{name}.sig"), signed.signature.clone(), "application/octet-stream")?;
    store.put(name, signed.file.clone(), "application/json")?;
    ensure!(signed.reads_back(store, name)?, "{name} doesn't read back as what was signed");
    Ok(())
}

/// Copy the current installer links within the bucket so the runner sends each file once.
pub(super) fn publish_downloads(store: &dyn Store, plan: &Plan<'_>) -> anyhow::Result<()> {
    plan.desktop.downloads.par_iter().try_for_each(|item| store.copy(&item.versioned, &item.download))?;
    if let Some(hub) = &plan.hub {
        store.copy(&hub.archive.key, &hub.download)?;
    }
    Ok(())
}

/// The final update for clients that only know the old address is the first build that follows Edge.
pub(super) fn freeze(store: &dyn Store, plan: &Plan<'_>, pair: &Signed) -> anyhow::Result<()> {
    for item in &plan.desktop.downloads {
        store.copy(&item.versioned, &format!("channels/current/{}", item.file))?;
    }
    if let Some(hub) = &plan.hub {
        let key = format!("channels/current/Roundhouse-{}-hub.tar.gz", plan.target.name());
        store.copy(&hub.archive.key, &key)?;
    }
    pair.publish(store, &plan.target.bridge_selection())
}

pub(super) fn prune(
    store: &dyn Store,
    run: &Run,
    candidates: &[&Value],
    after: Option<&[Value]>,
) -> anyhow::Result<()> {
    // Older clients can still select any package in the frozen feed, including its deltas.
    let bridge = Signed::get(store, &run.target.bridge_selection())?;
    let mut protected = match bridge {
        Some(pair) => {
            ensure!(run.matches(&pair), "cannot prune with an unsigned bridge");
            assets_of(&pair.file)?
        }
        None => Vec::new(),
    };
    // Read holds first. A promotion stages its feeds before releasing its hold.
    let mut holds = Vec::new();
    // A channel can be between writes of a pair. Skip deletion until we can verify both copies.
    for other in Channel::ALL {
        if other == run.channel
            && let Some(published) = after
        {
            protected.extend_from_slice(published);
            continue;
        }
        if let Some(hold) = super::hold::Hold::read(store, other)? {
            holds.push(hold);
        }
        for (_, candidate) in Signed::candidates(store, &other.selection(run.target.name()))? {
            let Some(pair) = candidate else { continue };
            if !run.matches(&pair) {
                eprintln!("Skipping pruning during a partial {} publication", other.name());
                return Ok(());
            }
            protected.extend(assets_of(&pair.file)?);
        }
    }
    candidates.par_iter().try_for_each(|asset| {
        let name = file_name(asset)?;
        if !lists(&protected, name)? {
            let version = version_of(asset)?;
            let plan = run.plan(version);
            if is_full(asset)? {
                if holds.iter().any(|hold| hold.protects(run.target, version)) {
                    return Ok(());
                }
                store.delete(&plan.desktop.full)?;
                for item in plan.desktop.downloads {
                    store.delete(&item.versioned)?;
                }
            } else {
                store.delete(&plan.desktop.delta)?;
            }
        }
        Ok(())
    })
}

/// Whether `assets` has a package called `name`.
fn lists(assets: &[Value], name: &str) -> anyhow::Result<bool> {
    for asset in assets {
        if file_name(asset)? == name {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The packages `after` adds to `before`, once they're `version`'s, with its full package, and nothing else changed.
fn added<'a>(before: &[Value], after: &'a [Value], version: &str) -> anyhow::Result<Vec<&'a Value>> {
    let (mut added, mut only_this, mut unchanged) = (Vec::new(), true, true);
    for asset in after {
        let name = file_name(asset)?;
        let mut was = None;
        for published in before {
            // As the last of a name, should a feed ever list one twice.
            if file_name(published)? == name {
                was = Some(published);
            }
        }
        if let Some(was) = was {
            unchanged &= was == asset;
        } else {
            only_this &= version_of(asset)? == version;
            added.push(asset);
        }
    }
    let mut full = false;
    for asset in &added {
        full |= is_full(asset)?;
    }
    anyhow::ensure!(
        unchanged && only_this && full,
        "the feed to publish should add {version}'s packages to the published one, and change nothing else"
    );
    Ok(added)
}
