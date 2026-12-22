//! Read the published result through the same host as installed clients, including any cache in front of the bucket.

use std::collections::BTreeMap;

use anyhow::{Context as _, ensure};
use rayon::prelude::*;

use super::feed::{
    archives_of, assets_of, file_name, full_of, newest_of, of_version, order_of, size_of, text, version_of,
};
use super::manifest::Manifest;
use super::record::signed_record;
use super::run::Run;
use crate::checking::Host;
use crate::signed::read_pair;

/// Check the exact signed metadata and the lengths of the files it offers. Old versions can still
/// be listed after the public download names have moved on.
pub(crate) fn check(host: &Host<'_>, run: &Run, version: &str) -> anyhow::Result<Vec<String>> {
    let plan = &run.plan(version);
    let feed = &plan.current;
    let pair = read_pair(&run.feed(), feed)?
        .with_context(|| format!("{} has no feed, so this run published nothing to check", run.feed().display()))?;
    host.serves(feed, &pair.file, &pair.signature, "feed")?;
    ensure!(run.matches(&pair), "the published feed doesn't match the app's key");
    let assets = assets_of(&pair.file)?;
    let fulls = full_of(&assets, version)?;
    let full = *fulls.first().with_context(|| format!("the published feed doesn't list {version}"))?;
    let latest = Some(order_of(full)?) == newest_of(&assets)?;
    if !latest {
        ensure!(super::accepts(run.channel, None), "expected {version} at the head of {}", run.channel.name());
        let newest = super::feed::newest_full(&assets)?.context("missing full package")?;
        super::channel::check_target(&run.plan(version_of(newest)?), &pair.file)?;
    }
    let mut sizes = BTreeMap::new();
    let listed = of_version(&assets, version)?;
    let signed = read_pair(&run.feed(), &plan.manifest)?.context("missing published manifest")?;
    let build = Manifest::signed(run, plan, &signed)?;
    host.serves(&plan.manifest, &signed.file, &signed.signature, "build manifest")?;
    if let Some((name, record)) = signed_record(run, version, &pair.file)? {
        host.serves(&name, &record.file, &record.signature, "record of the hub's archive")?;
    }
    for file in build.files(plan, &listed) {
        sizes.insert(file.key.to_owned(), size_of(file.description)?);
    }
    if latest {
        super::channel::verify(plan, &signed.file, &pair.file)?;
        for item in &plan.desktop.downloads {
            sizes.insert(item.download.clone(), sizes[&item.versioned]);
        }
        if let Some(hub) = &plan.hub {
            sizes.insert(hub.download.clone(), sizes[&hub.archive.key]);
        }
    }
    sizes.into_par_iter().try_for_each(|(name, size)| -> anyhow::Result<()> {
        let found = host.size(&name);
        let shown = found.map_or_else(|| "missing".to_owned(), |found| format!("{found} bytes"));
        ensure!(found == Some(size), "{name} is {shown} at {}, not {size} bytes", host.url);
        Ok(())
    })?;
    let mut lines = Vec::new();
    for asset in &assets {
        let package = (text(asset, "Type")?, asset);
        for (kind, file) in std::iter::once(package).chain(archives_of(asset)) {
            lines.push(format!("{} {kind} {} {}", version_of(asset)?, file_name(file)?, size_of(file)?));
        }
    }
    Ok(lines)
}
