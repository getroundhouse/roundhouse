//! The steps that publish a platform's list of providers, which `crates/update-feed/src/providers.rs` defines.
//! Providers publish independently, and each target keeps the latest archive for each protocol it supports.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use protocol::checksum::Sha256;
use rayon::prelude::*;
use update_feed::{Archive, Providers, PublishedProvider};

use crate::built::Built;
use crate::provider_channels as channels;
use crate::signed::{self, Signed};
use crate::store::Store;
use crate::work::Work;

/// Keeps the newest verified list in the run's folder and returns how many providers it lists.
pub(crate) fn read(store: &dyn Store, work: &Work) -> anyhow::Result<usize> {
    anyhow::ensure!(work.is_new(), "the run's folder has a list from an earlier run, so start from an empty one");
    let current = work.current();
    let selection = if let Some(found) = recover(store, work, &current)? {
        found
    } else {
        // The last list older hubs read is also the starting set of supported protocols on Edge.
        let Some(first) = recover(store, work, &bridge(work))? else { return Ok(0) };
        first.pair.publish(store, &current)?;
        first
    };
    channels::read(store, work, &selection.providers)?;
    work.keep_published(&selection.pair)?;
    Ok(selection.providers.listed.len())
}

struct Selection {
    at: String,
    pair: Signed,
    providers: Providers,
}

pub(crate) fn bridge(work: &Work) -> String {
    format!("channels/current/providers/{}.json", work.target())
}

/// A retry of the same version won't sign another list. Finish any interrupted publication here.
fn recover(store: &dyn Store, work: &Work, name: &str) -> anyhow::Result<Option<Selection>> {
    let Some(found) = latest(store, work, name)? else { return Ok(None) };
    if found.at != name {
        found.pair.activate(store, name)?;
    }
    Ok(Some(found))
}

fn latest(store: &dyn Store, work: &Work, name: &str) -> anyhow::Result<Option<Selection>> {
    let mut found = false;
    let mut newest: Option<Selection> = None;
    for (at, pair) in Signed::candidates(store, name)? {
        let Some(pair) = pair else { continue };
        // An interrupted first upload can leave half a pair in staging before anything goes live.
        if !found && at != name && (pair.file.is_empty() || pair.signature.is_empty()) {
            continue;
        }
        found = true;
        let Ok(providers) = Providers::read(&pair.file, &pair.signature, &work.key) else {
            eprintln!("{at} and its signature don't match, or one is missing");
            continue;
        };
        validate(work, &providers.listed)?;
        if let Some(kept) = &newest {
            if channels::retains(&kept.providers, &providers) {
                continue;
            }
            anyhow::ensure!(channels::retains(&providers, &kept.providers), "conflicting provider lists for {name}");
        }
        newest = Some(Selection { at, pair, providers });
    }
    anyhow::ensure!(
        newest.is_some() || !found,
        "no published list of providers matches its signature, so there's none to start from"
    );
    Ok(newest)
}

/// Protocol versions of the same provider share an archive key if they claim the same release.
fn validate(work: &Work, listed: &[PublishedProvider]) -> anyhow::Result<()> {
    for (i, provider) in listed.iter().enumerate() {
        work.archive_key(provider)?;
        anyhow::ensure!(
            !listed[..i].iter().any(|other| other.name == provider.name && other.version == provider.version),
            "{} is listed twice for {}",
            provider.name,
            provider.version
        );
    }
    Ok(())
}

/// Only sign the records that change. The compatibility list is always last.
pub(crate) fn list(work: &Work, version: &str, built: &[Built]) -> anyhow::Result<Vec<PathBuf>> {
    if built.is_empty() {
        return Ok(Vec::new());
    }
    crate::release::parse_version(version)?;
    let published = work.published()?;
    let mut made = Vec::new();
    for Built { name, provider_version } in built {
        if !channels::entries(&published, name).all_older_than(version)? {
            continue;
        }
        let file_name = work.archive_name(name, version);
        let archive = describe(&work.archive(&file_name))
            .with_context(|| format!("packaging made no {file_name}, the archive of the build's {name} provider"))?;
        made.push(PublishedProvider {
            name: name.clone(),
            version: version.to_owned(),
            provider_version: *provider_version,
            archive,
        });
    }
    let after = published.with(&made);
    let mut files = channels::write(work, &after)?;
    if !made.is_empty() || !files.is_empty() {
        let path = work.to_publish();
        signed::write(&path, &after.to_json()?)?;
        files.push(path);
    }
    Ok(files)
}

/// Uploads the list `list` wrote, once it's signed and only puts `version`'s providers in the place of those listed
/// that they replace. The providers go up first, then the pair under `staging/`, then where hubs read it.
pub(crate) fn upload(store: &dyn Store, work: &Work, version: &str) -> anyhow::Result<()> {
    let (pair, after) = work.signed()?;
    let before = work.published()?;
    let added: Vec<_> = after
        .listed
        .iter()
        .filter(|provider| provider.version == version && !before.listed.contains(provider))
        .cloned()
        .collect();
    anyhow::ensure!(
        added.iter().all(|entry| channels::entries(&before, &entry.name).all_older_than(version).unwrap_or(false))
            && before.with(&added) == after,
        "the list of providers to publish should put {version}'s in the place of those listed that speak the same, \
         and change nothing else"
    );
    validate(work, &added)?;
    unchanged(store, work, &before)?;
    let records = channels::prepare(store, work, &after)?;
    // The aggregate may have reached staging just before an interrupted record upload.
    anyhow::ensure!(!records.is_empty() || !added.is_empty(), "nothing to publish");
    added.par_iter().try_for_each(|provider| {
        let key = work.archive_key(provider)?;
        let name = &provider.archive.file_name;
        let path = work.archive(name);
        let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        anyhow::ensure!(
            described(name, &data)? == provider.archive,
            "{} doesn't match the signed list",
            path.display()
        );
        store.put(&key, data, "application/gzip")
    })?;
    pair.put(store, &format!("staging/{}", work.current()))?;
    for (record, signed) in &records {
        signed.publish(store, &update_feed::ProviderChannels::path(&record.name, work.target()))?;
    }
    pair.activate(store, &work.current())?;
    let stable = records.iter().flat_map(|(record, _)| &record.stable.listed);
    prune(store, work, &before, &after, stable)
}

pub(crate) fn unchanged(store: &dyn Store, work: &Work, before: &Providers) -> anyhow::Result<()> {
    let current = latest(store, work, &work.current())?.map_or_default(|selection| selection.providers);
    anyhow::ensure!(current == *before, "provider list changed since read, start again");
    Ok(())
}

pub(crate) fn prune<'a>(
    store: &dyn Store,
    work: &Work,
    before: &Providers,
    after: &Providers,
    retained: impl Iterator<Item = &'a PublishedProvider>,
) -> anyhow::Result<()> {
    let keep: Vec<_> = retained.collect();
    // An older hub can still install any provider in the frozen list.
    let frozen = match Signed::get(store, &bridge(work))? {
        Some(pair) => Providers::read(&pair.file, &pair.signature, &work.key)?,
        None => Providers::default(),
    };
    before
        .listed
        .par_iter()
        .filter(|provider| {
            !after.listed.contains(provider) && !frozen.listed.contains(provider) && !keep.contains(provider)
        })
        .try_for_each(|gone| store.delete(&work.archive_key(gone)?))
}

/// A file as a list describes it.
pub(crate) fn describe(path: &Path) -> anyhow::Result<Archive> {
    let held = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let name = path.file_name().and_then(|name| name.to_str());
    described(name.with_context(|| format!("{} has no name to publish it under", path.display()))?, &held)
}

pub(crate) fn described(file_name: &str, held: &[u8]) -> anyhow::Result<Archive> {
    let digest = ring::digest::digest(&ring::digest::SHA256, held);
    let sha256 = <[u8; 32]>::try_from(digest.as_ref()).context("a SHA-256 is 32 bytes")?;
    Ok(Archive {
        file_name: file_name.to_owned(),
        size: u64::try_from(held.len()).context("the file is too long to describe")?,
        sha256: Sha256::from(sha256).to_string(),
    })
}
