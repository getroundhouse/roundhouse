//! The step after vpk: writes the feed to sign, which is the published one and this release's packages.

use std::fs;
use std::path::PathBuf;

use anyhow::Context as _;
use serde_json::Value;

use super::feed::{
    HUB, WORKER, assets_of, described, feed_of, file_matches, file_name, is_full, of_version, parse_version,
};
use super::floors::{Floors, kept, steps_from};
use super::run::Run;
use crate::signed::{read_pair, write};

/// The builder checks these files without a private key. A publishing job signs the same set.
pub(crate) fn metadata(run: &Run, version: &str, keep: usize, floors: &Floors) -> anyhow::Result<Vec<PathBuf>> {
    let mut paths = vec![merge(run, version, keep, floors)?];
    paths.extend(super::bridge(run, version)?);
    paths.extend(super::record(run, version)?);
    Ok(paths)
}

/// Writes the feed to sign and returns its path: the feed in the run's `base` and the packages vpk made for `version`
/// in `releases`, checked against their files, with `version`'s full package saying its two floors. It also
/// describes the hub archive on Mac and Linux and the worker archive on Linux. It refuses a release that would leave
/// an app on the newest published one no release to step to, as `steps_from` says. It leaves out releases older than
/// the newest `keep`, but for the newest of each floor, as its full package, since that's the release an app steps to
/// while it can't take a newer one, so the update stops none of its workers and its hub can migrate its database.
pub(crate) fn merge(run: &Run, version: &str, keep: usize, floors: &Floors) -> anyhow::Result<PathBuf> {
    parse_version(version)?;
    anyhow::ensure!(keep >= 1, "the feed has to keep at least the release it publishes");
    let plan = run.target.plan(version);
    let feed = plan.desktop.feed;
    let mut assets = match read_pair(&run.base(), &feed)? {
        Some(base) => assets_of(&base.file)?,
        None => Vec::new(),
    };
    let vpk_s = run.releases().join(&feed);
    let vpk_s = fs::read(&vpk_s).with_context(|| format!("reading the feed vpk wrote, {}", vpk_s.display()))?;
    let mut made: Vec<Value> = of_version(&assets_of(&vpk_s)?, version)?.into_iter().cloned().collect();
    let mut fulls = 0;
    for asset in &made {
        fulls += u32::from(is_full(asset)?);
    }
    anyhow::ensure!(fulls == 1, "vpk didn't make one full package for {version}");
    for asset in &mut made {
        let name = file_name(asset)?.to_owned();
        let ours = asset.get("PackageId").and_then(Value::as_str) == Some(plan.desktop.package_id);
        anyhow::ensure!(
            ours && file_matches(&run.releases().join(&name), asset)?,
            "{name} doesn't match what vpk's feed says of it"
        );
        if is_full(asset)? {
            floors.say_on(asset);
            if let Some(hub) = &plan.hub {
                asset[HUB] = packaged(run, &hub.archive.file)?;
            }
            if let Some(worker) = &plan.worker {
                asset[WORKER] = packaged(run, &worker.file)?;
            }
        }
    }
    steps_from(&assets, version, floors)?;
    assets.extend(made);
    let path = run.feed().join(&feed);
    write(&path, &feed_of(kept(assets, keep)?)?)?;
    Ok(path)
}

fn packaged(run: &Run, name: &str) -> anyhow::Result<Value> {
    let path = run.releases().join(name);
    anyhow::ensure!(path.is_file(), "packaging made no {name}");
    described(&path)
}
