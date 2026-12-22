//! The first step: reads the published feed, once its signature matches, for the steps after to build on.

use std::{fmt, fs};

use anyhow::Context as _;
use distributions::Plan;
use rayon::prelude::*;
use serde_json::Value;

use super::feed::{
    BUILD, assets_of, file_name, matches_bytes, newest_full, newest_of, of_version, parse_version, size_of, version_of,
};
use super::manifest::{Manifest, stored};
use super::record::signed_record;
use super::run::{Run, Source, published};
use crate::signed::{Signed, write, write_pair};
use crate::store::Store;

/// What a run found of its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// A run published it already, and apps get that feed.
    Published,
    /// The signed build is complete. Only the feeds and download aliases remain.
    Built,
    /// It's newer than every published release, and the run's folder is ready for vpk.
    New,
}

impl fmt::Display for Found {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Found::Published => "published",
            Found::New => "new",
            Found::Built => "built",
        })
    }
}

/// Resume from the newest verified feed or a completed build. Only new builds need Velopack’s delta base.
pub(crate) fn prepare(store: &dyn Store, run: &Run, version: &str) -> anyhow::Result<Found> {
    let this = parse_version(version)?;
    anyhow::ensure!(
        ![run.base(), run.feed(), run.releases()].iter().any(|folder| folder.exists()),
        "{} has files from an earlier run, so start from an empty directory",
        run.dir.display()
    );
    let feed = run.selection();
    let (base, source) = base_of(store, run)?;
    let assets = match &base {
        Some(base) => assets_of(&base.file)?,
        None => Vec::new(),
    };
    if let Some(base) = &base {
        let latest = newest_of(&assets)? == Some(this);
        if source == Source::Staged && !latest {
            // Finish the interrupted job before a different version can overwrite its only complete pair.
            let previous = newest_full(&assets)?.context("no full package in staged feed")?;
            let recovery = Run { dir: run.dir.join("recovery"), ..*run };
            let listed = of_version(&assets, version_of(previous)?)?;
            already_published(store, &recovery, base, &listed, true, Source::Staged)?;
        }
        let listed = of_version(&assets, version)?;
        if source != Source::Legacy && !listed.is_empty() {
            return already_published(store, run, base, &listed, latest, source);
        }
    }
    // Before the job builds anything, where vpk checks only after a build.
    anyhow::ensure!(
        assets.is_empty() || Some(this) > newest_of(&assets)?,
        "{version} isn't newer than every published release, so no app would take it"
    );
    if let Some(base) = &base {
        write_pair(&run.base(), &feed, base)?;
    }
    let plan = run.plan(version);
    if let Some((pair, _)) = stored(store, run, &plan)? {
        write_pair(&run.base(), &plan.manifest, &pair)?;
        return Ok(Found::Built);
    }
    fs::create_dir_all(run.releases()).with_context(|| format!("making {}", run.releases().display()))?;
    let Some(base) = base else { return Ok(Found::New) };
    write(&run.releases().join(run.target.feed()), &base.file)?;
    if let Some(latest) = newest_full(&assets)? {
        download_base(store, run, latest)?;
    }
    Ok(Found::New)
}

/// Velopack needs the public package name even when the bytes come from a versioned build.
fn download_base(store: &dyn Store, run: &Run, latest: &Value) -> anyhow::Result<()> {
    let name = file_name(latest)?;
    let plan = run.plan(version_of(latest)?);
    anyhow::ensure!(latest.get(BUILD) == Some(&Value::from(plan.manifest)), "wrong build reference for {name}");
    let key = &plan.desktop.full;
    let package = store.get(key)?.with_context(|| format!("the newest full package, {key}, isn't in the bucket"))?;
    anyhow::ensure!(matches_bytes(&package, latest)?, "{key} in the bucket doesn't match the feed");
    write(&run.releases().join(name), &package)
}

pub(crate) fn base_of(store: &dyn Store, run: &Run) -> anyhow::Result<(Option<Signed>, Source)> {
    if let Some((base, source)) = published(store, run, &run.selection())? {
        return Ok((Some(base), source));
    }
    if run.channel != update_feed::Channel::Edge {
        return Ok((None, Source::Live));
    }
    // The previous publisher could have left a newer, fully signed pair in staging.
    Ok(match published(store, run, &run.target.bridge_selection())? {
        Some((base, _)) => (Some(base), Source::Legacy),
        None => (None, Source::Live),
    })
}

/// Makes sure apps get the feed that lists this run's release, and that the bucket has each file it lists for it.
fn already_published(
    store: &dyn Store,
    run: &Run,
    base: &Signed,
    this_release_s: &[&Value],
    latest: bool,
    source: Source,
) -> anyhow::Result<Found> {
    let feed = run.selection();
    write_pair(&run.feed(), &feed, base)?;
    let full = this_release_s.iter().find(|a| a.get(BUILD).is_some()).context("missing full package")?;
    let version = version_of(full)?;
    let plan = run.plan(version);
    let build = collect_build(store, run, &plan, base, full, latest)?;
    if latest && source == Source::Staged {
        build.verify_files(store, &plan, this_release_s)?;
        // Edge goes live last. Both old pairs can be torn, so only use their presence to
        // identify the handoff. The verified Edge staging pair supplies all the bytes.
        if run.channel == update_feed::Channel::Edge
            && Signed::get(store, &feed)?.is_none()
            && Signed::candidates(store, &run.target.bridge_selection())?.iter().any(|(_, pair)| pair.is_some())
        {
            super::upload::freeze(store, &plan, base)?;
        }
        base.activate(store, &feed)?;
    } else {
        check_sizes(store, &plan, &build, this_release_s)?;
    }
    Ok(Found::Published)
}

/// Keep the verified metadata a later step needs, without downloading the packages.
pub(super) fn collect_build(
    store: &dyn Store,
    run: &Run,
    plan: &Plan<'_>,
    base: &Signed,
    full: &Value,
    latest: bool,
) -> anyhow::Result<Manifest> {
    let (signed, build) = stored(store, run, plan)?.context("missing published manifest")?;
    anyhow::ensure!(build.assets(&plan.manifest, None).first() == Some(full), "manifest disagrees with feed");
    if latest {
        super::channel::verify(plan, &signed.file, &base.file)?;
    }
    write_pair(&run.feed(), &plan.manifest, &signed)?;
    if let Some(hub) = &plan.hub {
        let name = &hub.archive.signed_record;
        let record = Signed::get(store, name)?.with_context(|| format!("missing {name}"))?;
        write_pair(&run.feed(), name, &record)?;
        signed_record(run, plan.version, &base.file)?;
    }
    Ok(build)
}

pub(super) fn check_sizes(
    store: &dyn Store,
    plan: &Plan<'_>,
    build: &Manifest,
    listed: &[&Value],
) -> anyhow::Result<()> {
    build.files(plan, listed).par_iter().try_for_each(|file| -> anyhow::Result<()> {
        anyhow::ensure!(
            store.size(file.key)? == Some(size_of(file.description)?),
            "{} is published in the feed but missing from the bucket",
            file.key
        );
        Ok(())
    })
}
