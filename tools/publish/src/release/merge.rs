//! Sign a new build once. An interrupted publication can make the feeds again from that same build.

use std::path::PathBuf;

use anyhow::ensure;
use serde_json::Value;

use super::feed::{assets_of, newest_full, parse_version, version_of};
use super::floors::{Floors, kept, steps_from};
use super::manifest::Manifest;
use super::run::Run;
use crate::signed::{read_pair, write};

/// The builder checks these files without a private key. A publishing job signs the same set.
pub(crate) fn metadata(run: &Run, version: &str, keep: usize, floors: &Floors) -> anyhow::Result<Vec<PathBuf>> {
    let feed = merge(run, version, keep, floors)?;
    let mut paths = Vec::new();
    let plan = run.target.plan(version);
    let manifest = plan.manifest;
    if !run.base().join(&manifest).exists() {
        paths.push(run.feed().join(manifest));
    }
    paths.push(feed);
    paths.extend(super::record(run, version)?);
    Ok(paths)
}

pub(crate) fn merge(run: &Run, version: &str, keep: usize, floors: &Floors) -> anyhow::Result<PathBuf> {
    parse_version(version)?;
    ensure!(keep >= 1, "the feed has to keep at least the release it publishes");
    let plan = run.target.plan(version);
    let mut history = base(run)?;
    let (build, bytes) = if let Some(pair) = read_pair(&run.base(), &plan.manifest)? {
        (Manifest::signed(run, &plan, &pair)?, pair.file)
    } else {
        let build = Manifest::packaged(run, &plan, floors, &history)?;
        let bytes = serde_json::to_vec(&build)?;
        write(&run.feed().join(&plan.manifest), &bytes)?;
        (build, bytes)
    };
    steps_from(&history, version, &build.floors)?;
    history.extend(projection(&build, &plan.manifest, &history)?);
    let path = run.feed().join(&plan.current);
    write(&path, &super::channel::selection(&plan, &bytes, &kept(history, keep)?)?)?;
    Ok(path)
}

/// Verify the channel again before using the local copy.
pub(crate) fn base(run: &Run) -> anyhow::Result<Vec<Value>> {
    let Some(pair) = read_pair(&run.base(), &run.target.selection())? else { return Ok(Vec::new()) };
    ensure!(run.matches(&pair), "the previous feed isn't signed with the app's key");
    assets_of(&pair.file)
}

pub(crate) fn projection(build: &Manifest, name: &str, history: &[Value]) -> anyhow::Result<Vec<Value>> {
    Ok(build.assets(name, newest_full(history)?.map(version_of).transpose()?))
}
