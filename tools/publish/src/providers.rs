//! The steps that publish a platform's list of providers, which `crates/update-feed/src/providers.rs` defines.
//! They run apart from the release, which is whole without them, so a run that stops here publishes no providers,
//! and the next release's take their place.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use protocol::checksum::Sha256;
use update_feed::{Archive, Providers, PublishedProvider};

use crate::built::Built;
use crate::store::Store;
use crate::work::{Pair, Work};

/// Keeps the published list in the run's folder, and returns how many providers it lists. The list is the newer of the
/// one hubs read and the one under `staging/`, of those that match their signatures, so a list is only ever built on
/// one the workflow signed.
pub(crate) fn read(store: &dyn Store, work: &Work) -> anyhow::Result<usize> {
    anyhow::ensure!(work.is_new(), "the run's folder has a list from an earlier run, so start from an empty one");
    let name = work.list_name();
    let (mut found, mut newest): (bool, Option<(Pair, Providers)>) = (false, None);
    for at in [name.clone(), format!("staging/{name}")] {
        let (list, signature) = (store.get(&at)?, store.get(&format!("{at}.sig"))?);
        if list.is_none() && signature.is_none() {
            continue;
        }
        found = true;
        let pair = Pair { list: list.unwrap_or_default(), signature: signature.unwrap_or_default() };
        let Ok(providers) = Providers::read(&pair.list, &pair.signature, &work.key) else {
            eprintln!("{at} and its signature don't match, or one is missing");
            continue;
        };
        // The first is the list hubs read, which wins a tie.
        if newest.as_ref().is_none_or(|(_, kept)| newer(&providers, kept)) {
            newest = Some((pair, providers));
        }
    }
    let Some((pair, providers)) = newest else {
        anyhow::ensure!(!found, "no published list of providers matches its signature, so there's none to start from");
        return Ok(0);
    };
    work.keep_published(&pair)?;
    Ok(providers.listed.len())
}

/// Whether `list` has a provider from a release past every one in `other`.
fn newer(list: &Providers, other: &Providers) -> bool {
    list.listed.iter().any(|provider| other.all_older_than(&provider.version).unwrap_or(false))
}

/// Writes the list to sign, and returns its path: the published one, with each of `built` as `version`'s, from its
/// archive, in the place of the one listed that it replaces. `None` for a build with no providers, and for one whose
/// providers no hub would take, since a release as new is listed already: runs publish in whatever order they finish,
/// and one a newer run overtook has nothing left to publish.
pub(crate) fn list(work: &Work, version: &str, built: &[Built]) -> anyhow::Result<Option<PathBuf>> {
    if built.is_empty() {
        return Ok(None);
    }
    let published = work.published()?;
    if !published.all_older_than(version)? {
        eprintln!("{version} isn't newer than every provider listed for {}, so it has none to publish", work.channel());
        return Ok(None);
    }
    let mut made = Vec::new();
    for Built { name, provider_version } in built {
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
    let path = work.to_publish();
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    }
    fs::write(&path, published.with(&made).to_json()?).with_context(|| format!("writing {}", path.display()))?;
    Ok(Some(path))
}

/// Uploads the list `list` wrote, once it's signed and only puts `version`'s providers in the place of those listed
/// that they replace. The providers go up first, then the pair under `staging/`, then where hubs read it.
pub(crate) fn upload(store: &dyn Store, work: &Work, version: &str) -> anyhow::Result<()> {
    let (pair, after) = work.signed()?;
    let before = work.published()?;
    let added: Vec<&PublishedProvider> =
        after.listed.iter().filter(|provider| !before.listed.contains(provider)).collect();
    let left: Vec<&PublishedProvider> =
        before.listed.iter().filter(|provider| !after.listed.contains(provider)).collect();
    anyhow::ensure!(
        only_this_release_s(work, version, &added, &left),
        "the list of providers to publish should put {version}'s in the place of those listed that speak the same, \
         and change nothing else"
    );
    for provider in &added {
        let path = work.archive(&provider.archive.file_name);
        let found = describe(&path).ok();
        anyhow::ensure!(found.as_ref() == Some(&provider.archive), "{} doesn't match the signed list", path.display());
        store.put(&provider.archive.file_name, &path, "application/gzip")?;
    }
    let (name, list) = (work.list_name(), work.to_publish());
    let signature = list.with_file_name(format!("{name}.sig"));
    for at in [format!("staging/{name}"), name.clone()] {
        store.put(&at, &list, "application/json")?;
        store.put(&format!("{at}.sig"), &signature, "application/octet-stream")?;
    }
    let back = (store.get(&name)?, store.get(&format!("{name}.sig"))?);
    anyhow::ensure!(
        back == (Some(pair.list), Some(pair.signature)),
        "the published list of providers doesn't read back as what was signed"
    );
    // A hub that read the list before keeps the provider it has, and takes the new one the next time it looks.
    for gone in left {
        store.delete(&gone.archive.file_name)?;
    }
    Ok(())
}

/// Whether what a list adds is one of each of `version`'s providers, under the names packaging gives their archives,
/// and what it drops is only what those replace.
fn only_this_release_s(work: &Work, version: &str, added: &[&PublishedProvider], left: &[&PublishedProvider]) -> bool {
    let this_release_s = |provider: &&PublishedProvider| {
        provider.version == version && provider.archive.file_name == work.archive_name(&provider.name, version)
    };
    let once = |(at, provider): (usize, &&PublishedProvider)| !added[..at].iter().any(|other| other.replaces(provider));
    let replaced = |gone: &&PublishedProvider| added.iter().any(|provider| provider.replaces(gone));
    !added.is_empty()
        && added.iter().all(this_release_s)
        && added.iter().enumerate().all(once)
        && left.iter().all(replaced)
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
