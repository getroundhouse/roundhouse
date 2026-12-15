//! The record of a hub's archive, which `crates/update-feed/src/hub_record.rs` reads. The feed stops listing a
//! release long before the last hub on it has gone, and a machine fetches its worker from the archive of its hub's
//! version, so each archive has a signed record beside it.

use std::fs;
use std::path::PathBuf;

use anyhow::Context as _;
use serde_json::{Map, Value};

use super::feed::{HUB, assets_of, compact, file_name, full_of};
use super::run::Run;
use crate::signed::{Signed, read_pair, write};

/// Where the record of a hub's archive is published, beside the archive.
pub(crate) fn record_name(archive: &str) -> String {
    format!("{}.json", archive.strip_suffix(".tar.gz").unwrap_or(archive))
}

/// What the record of `version`'s hub archive says: the release, and the archive as `feed` describes it. A hub
/// checks both, so one release's record can't stand in for another's. `None` if `feed` lists no archive for it.
pub(crate) fn recorded(feed: &[u8], version: &str) -> anyhow::Result<Option<Value>> {
    let assets = assets_of(feed)?;
    let fulls = full_of(&assets, version)?;
    let [full] = fulls.as_slice() else { return Ok(None) };
    let Some(Value::Object(archive)) = full.get(HUB) else { return Ok(None) };
    let mut said = Map::new();
    said.insert("Version".to_owned(), Value::from(version));
    said.extend(archive.clone());
    Ok(Some(Value::Object(said)))
}

/// For a channel that publishes the hub as an archive, writes the record of `version`'s archive to sign, from the
/// feed `merge` wrote, and returns its path. `None` for any other channel.
pub(crate) fn record(run: &Run, version: &str) -> anyhow::Result<Option<PathBuf>> {
    let feed = run.feed().join(run.channel.feed());
    let feed = fs::read(&feed).with_context(|| format!("reading the feed to publish, {}", feed.display()))?;
    let Some(said) = recorded(&feed, version)? else { return Ok(None) };
    let path = run.feed().join(record_name(file_name(&said)?));
    write(&path, &compact(&said)?)?;
    Ok(Some(path))
}

/// The name of the record that `record` wrote, and the record with its signature, once it's signed and says exactly
/// what `feed` says of `version`'s hub archive. `None` on a channel that publishes no archive.
pub(crate) fn signed_record(run: &Run, version: &str, feed: &[u8]) -> anyhow::Result<Option<(String, Signed)>> {
    let Some(said) = recorded(feed, version)? else { return Ok(None) };
    let name = record_name(file_name(&said)?);
    let pair = read_pair(&run.feed(), &name)?.filter(|pair| run.matches(pair));
    let pair = pair
        .with_context(|| format!("{name}, the record of {version}'s hub archive, isn't signed with the app's key"))?;
    anyhow::ensure!(
        serde_json::from_slice::<Value>(&pair.file).context("the record isn't JSON")? == said,
        "{name} should say what the signed feed says of {version}'s hub archive, and nothing else"
    );
    Ok(Some((name, pair)))
}
