//! The step after vpk: writes the feed to sign, which is the published one and this release's packages.

use std::fs;
use std::path::PathBuf;

use anyhow::Context as _;
use serde_json::Value;

use super::feed::{HUB, assets_of, described, feed_of, file_matches, file_name, is_full, of_version, parse_version};
use super::floors::{Floors, kept, steps_from};
use super::run::Run;
use crate::channel::PACK_ID;
use crate::signed::{read_pair, write};

/// Writes the feed to sign and returns its path: the feed in the run's `base` and the packages vpk made for `version`
/// in `releases`, checked against their files, with `version`'s full package saying its two floors. On a channel that
/// publishes the hub as a separate archive, it also says which archive that is. It refuses a release that would leave
/// an app on the newest published one no release to step to, as `steps_from` says. It leaves out releases older than
/// the newest `keep`, but for the newest of each floor, as its full package, since that's the release an app steps to
/// while it can't take a newer one, so the update stops none of its workers and its hub can migrate its database.
pub(crate) fn merge(run: &Run, version: &str, keep: usize, floors: &Floors) -> anyhow::Result<PathBuf> {
    parse_version(version)?;
    anyhow::ensure!(keep >= 1, "the feed has to keep at least the release it publishes");
    let feed = run.channel.feed();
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
        let ours = asset.get("PackageId").and_then(Value::as_str) == Some(PACK_ID);
        anyhow::ensure!(
            ours && file_matches(&run.releases().join(&name), asset)?,
            "{name} doesn't match what vpk's feed says of it"
        );
        if is_full(asset)? {
            floors.say_on(asset);
            if run.channel.hub {
                asset[HUB] = packaged_hub(run, version)?;
            }
        }
    }
    steps_from(&assets, version, floors)?;
    assets.extend(made);
    let path = run.feed().join(&feed);
    write(&path, &feed_of(kept(assets, keep)?)?)?;
    Ok(path)
}

/// The archive of `version`'s hub that packaging put in the run's `releases`, as the feed describes it.
fn packaged_hub(run: &Run, version: &str) -> anyhow::Result<Value> {
    let name = run.channel.hub_archive(version);
    let path = run.releases().join(&name);
    anyhow::ensure!(path.is_file(), "packaging made no {name}, the archive of the hub this channel publishes");
    described(&path)
}
