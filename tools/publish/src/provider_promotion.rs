//! Stable names the same immutable archives as Edge. Recompute the selection at each
//! step from the verified snapshot, even when a different runner supplies the signature.

use std::path::PathBuf;

use anyhow::{Context as _, ensure};
use distributions::Target;
use update_feed::ProviderChannels;

use crate::checking::{self, Host};
use crate::store::Store;
use crate::work::Work;
use crate::{provider_channels as channels, providers, qualify, signed};

fn selection(work: &Work, name: &str) -> anyhow::Result<ProviderChannels> {
    let previous = channels::previous(work, name)?;
    let edge = channels::entries(&work.published()?, name);
    ensure!(!edge.listed.is_empty(), "no Edge release for {name} on {}", work.target());
    let next = ProviderChannels {
        name: name.to_owned(),
        target: work.target().to_owned(),
        stable: edge.clone(),
        edge: Some(edge),
    };
    if let Some(before) = previous {
        ensure!(channels::advances(&next, &before), "refusing to roll back {name}");
    }
    Ok(next)
}

pub(crate) fn qualify(work: &Work, name: &str, target: Target) -> anyhow::Result<()> {
    let next = selection(work, name)?;
    let before = channels::previous(work, name)?;
    for entry in &next.stable.listed {
        if before.as_ref().is_none_or(|old| !old.stable.listed.contains(entry)) {
            qualify::provider(&entry.version, target)?;
        }
    }
    Ok(())
}

pub(crate) fn prepare(work: &Work, name: &str) -> anyhow::Result<Option<PathBuf>> {
    let next = selection(work, name)?;
    if channels::previous(work, name)?.as_ref() == Some(&next) {
        return Ok(None);
    }
    let path = work.output().join(ProviderChannels::path(name, work.target()));
    signed::write(&path, &next.to_json()?)?;
    Ok(Some(path))
}

pub(crate) fn advance(store: &dyn Store, work: &Work, name: &str) -> anyhow::Result<()> {
    let next = selection(work, name)?;
    let pair = channels::checked_pair(work, &next)?;
    providers::unchanged(store, work, &work.published()?)?;
    let before = channels::unchanged(store, work, name)?;
    for entry in &next.stable.listed {
        let path = work.archive_key(entry)?;
        let data = store.get(&path)?.with_context(|| format!("missing {path}"))?;
        ensure!(providers::described(&entry.archive.file_name, &data)? == entry.archive, "invalid archive at {path}");
    }
    pair.publish(store, &ProviderChannels::path(name, work.target()))?;
    if let Some(previous) = before {
        providers::prune(store, work, &previous.stable, &next.stable, std::iter::empty())?;
    }
    Ok(())
}

pub(crate) fn check(host: &Host<'_>, work: &Work, name: &str) -> anyhow::Result<()> {
    let next = selection(work, name)?;
    let signed = channels::checked_pair(work, &next)?;
    host.serves(&ProviderChannels::path(name, work.target()), &signed.file, &signed.signature, "provider channels")?;
    for entry in &next.stable.listed {
        checking::check_archive(host, work, entry)?;
    }
    Ok(())
}
