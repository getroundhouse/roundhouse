//! The last step: reads what the run published where apps read it, which can be a host with a cache in front of the
//! bucket.

use anyhow::Context as _;
use rayon::prelude::*;
use serde_json::Value;

use super::bridge::written;
use super::feed::{HUB, assets_of, file_name, files_of, full_of, size_of, text, version_of};
use super::record::{record_name, recorded, signed_record};
use super::run::Run;
use crate::checking::Host;
use crate::signed::read_pair;

/// Checks that `host`, where apps read the feed, serves the one this run signed, `version`'s full package and hub
/// archive, the record of that archive, if this run published one, and the older channel's feed, if this run
/// published one, with each full package and hub archive it lists. Returns a line for each file the feed lists.
pub(crate) fn check(host: &Host<'_>, run: &Run, version: &str) -> anyhow::Result<Vec<String>> {
    let feed = run.channel.feed();
    let pair = read_pair(&run.feed(), &feed)?
        .with_context(|| format!("{} has no feed, so this run published nothing to check", run.feed().display()))?;
    host.serves(&feed, &pair.file, &pair.signature, "feed")?;
    anyhow::ensure!(run.matches(&pair), "the published feed doesn't match the app's key");
    // Only once this run uploaded it. One that found its version published already has none to check.
    let older = written(run)?;
    if let Some((name, older)) = &older {
        host.serves(name, &older.file, &older.signature, name)?;
    }
    let assets = assets_of(&pair.file)?;
    let fulls = full_of(&assets, version)?;
    let full = *fulls.first().with_context(|| format!("the published feed doesn't list {version}"))?;
    // Only once this run uploaded it, as with the older channel's feed.
    if let Some(said) = recorded(&pair.file, version)?
        && run.feed().join(record_name(file_name(&said)?)).exists()
        && let Some((name, record)) = signed_record(run, version, &pair.file)?
    {
        host.serves(&name, &record.file, &record.signature, "record of the hub's archive")?;
    }
    // And each release the older channel's feed offers, which can be one this channel's first release took over.
    let on_older = match &older {
        Some((_, older)) => assets_of(&older.file)?,
        None => Vec::new(),
    };
    let mut offered: Vec<&Value> = Vec::new();
    for file in std::iter::once(full).chain(&on_older).flat_map(files_of) {
        let name = file_name(file)?;
        if !offered.iter().any(|other| file_name(other).is_ok_and(|other| other == name)) {
            offered.push(file);
        }
    }
    offered.into_par_iter().try_for_each(|file| -> anyhow::Result<()> {
        let (name, size) = (file_name(file)?, size_of(file)?);
        let found = host.size(name);
        let shown = found.map_or_else(|| "missing".to_owned(), |found| format!("{found} bytes"));
        anyhow::ensure!(found == Some(size), "{name} is {shown} at {}, not {size} bytes", host.url);
        Ok(())
    })?;
    let mut lines = Vec::new();
    for asset in &assets {
        let kinds = [text(asset, "Type")?, HUB];
        for (kind, file) in kinds.into_iter().zip(files_of(asset)) {
            lines.push(format!("{} {kind} {} {}", version_of(asset)?, file_name(file)?, size_of(file)?));
        }
    }
    Ok(lines)
}
