//! One signed record per provider and target. Older hubs still use the platform's Edge list.

use std::path::PathBuf;

use anyhow::{Context as _, ensure};
use update_feed::{ProviderChannels, Providers, PublishedProvider};

use crate::signed::{self, Signed};
use crate::store::Store;
use crate::work::Work;

pub(crate) fn entries(list: &Providers, name: &str) -> Providers {
    Providers { listed: list.listed.iter().filter(|p| p.name == name).cloned().collect() }
}

pub(crate) fn names(list: &Providers) -> impl Iterator<Item = &str> {
    list.listed.iter().enumerate().filter_map(|(i, entry)| {
        (!list.listed[..i].iter().any(|p| p.name == entry.name)).then_some(entry.name.as_str())
    })
}

fn decode(work: &Work, name: &str, pair: &Signed) -> anyhow::Result<ProviderChannels> {
    let channels = ProviderChannels::read(&pair.file, &pair.signature, &work.key, name, work.target())?;
    for provider in members(&channels) {
        work.archive_key(provider)?;
    }
    Ok(channels)
}

fn members(channels: &ProviderChannels) -> impl Iterator<Item = &PublishedProvider> {
    std::iter::once(&channels.stable).chain(&channels.edge).flat_map(|channel| &channel.listed)
}

pub(crate) fn advances(next: &ProviderChannels, previous: &ProviderChannels) -> bool {
    update_feed::Channel::ALL.into_iter().all(|channel| retains(next.on(channel), previous.on(channel)))
}

pub(crate) fn retains(next: &Providers, previous: &Providers) -> bool {
    previous.listed.iter().all(|old| next.listed.iter().any(|release| release == old || release.newer_than(old)))
}

fn current(store: &dyn Store, work: &Work, name: &str) -> anyhow::Result<Option<(Signed, ProviderChannels)>> {
    let path = ProviderChannels::path(name, work.target());
    let [(_, live), (_, staged)] = Signed::candidates(store, &path)?;
    let read = |pair: Option<Signed>| {
        let pair = pair?;
        let channels = decode(work, name, &pair).ok()?;
        Some((pair, channels))
    };
    let incomplete = live.is_none() && staged.as_ref().is_none_or(|p| p.file.is_empty() || p.signature.is_empty());
    let live = read(live);
    let staged = read(staged);
    match (live, staged) {
        (None, None) if incomplete => Ok(None),
        (None, None) => anyhow::bail!("no valid signed record for {path}"),
        (Some(public), Some(pending)) if public != pending => {
            if advances(&pending.1, &public.1) {
                Ok(Some(pending))
            } else {
                ensure!(advances(&public.1, &pending.1), "conflicting provider records for {path}");
                Ok(Some(public))
            }
        }
        (public, pending) => Ok(public.or(pending)),
    }
}

pub(crate) fn read(store: &dyn Store, work: &Work, providers: &Providers) -> anyhow::Result<()> {
    for name in names(providers) {
        if let Some((pair, _)) = current(store, work, name)? {
            let path = ProviderChannels::path(name, work.target());
            if !pair.reads_back(store, &path)? {
                pair.activate(store, &path)?;
            }
            signed::write_pair(&work.base(), &path, &pair)?;
        }
    }
    Ok(())
}

pub(crate) fn previous(work: &Work, name: &str) -> anyhow::Result<Option<ProviderChannels>> {
    anyhow::ensure!(update_feed::names_a_file(name), "invalid provider name");
    let path = ProviderChannels::path(name, work.target());
    signed::read_pair(&work.base(), &path)?.map(|pair| decode(work, name, &pair)).transpose()
}

pub(crate) fn edge(work: &Work, after: &Providers, name: &str) -> anyhow::Result<Option<ProviderChannels>> {
    // Only qualification creates the first Stable selection.
    let Some(previous) = previous(work, name)? else { return Ok(None) };
    let edge = entries(after, name);
    if previous.edge.as_ref() == Some(&edge) {
        return Ok(None);
    }
    Ok(Some(ProviderChannels {
        name: name.to_owned(),
        target: work.target().to_owned(),
        stable: previous.stable,
        edge: Some(edge),
    }))
}

pub(crate) fn write(work: &Work, after: &Providers) -> anyhow::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for name in names(after) {
        if let Some(channels) = edge(work, after, name)? {
            let path = work.output().join(ProviderChannels::path(name, work.target()));
            signed::write(&path, &channels.to_json()?)?;
            files.push(path);
        }
    }
    Ok(files)
}

pub(crate) fn checked_pair(work: &Work, channels: &ProviderChannels) -> anyhow::Result<Signed> {
    let path = ProviderChannels::path(&channels.name, work.target());
    let pair = signed::read_pair(&work.output(), &path)?.with_context(|| format!("missing {path}"))?;
    ensure!(decode(work, &channels.name, &pair)? == *channels, "unexpected selection in {path}");
    Ok(pair)
}

pub(crate) fn unchanged(store: &dyn Store, work: &Work, name: &str) -> anyhow::Result<Option<ProviderChannels>> {
    let before = previous(work, name)?;
    let found = current(store, work, name)?.map(|(_, channels)| channels);
    ensure!(found == before, "{name} channels changed since read");
    Ok(before)
}

pub(crate) fn prepare(
    store: &dyn Store,
    work: &Work,
    after: &Providers,
) -> anyhow::Result<Vec<(ProviderChannels, Signed)>> {
    let mut records = Vec::new();
    for name in names(after) {
        // The first promotion can introduce a Stable reference even if the Edge list hasn't moved.
        let before = unchanged(store, work, name)?;
        if let Some(next) = edge(work, after, name)? {
            if let Some(previous) = before {
                ensure!(advances(&next, &previous), "refusing to roll back {name}");
            }
            let pair = checked_pair(work, &next)?;
            records.push((next, pair));
        }
    }
    Ok(records)
}
