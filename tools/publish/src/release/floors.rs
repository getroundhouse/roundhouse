//! The full package lists the worker versions and oldest release it updates from. The feed keeps
//! the newest full package for each pair of floors so older installations can update in steps.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::feed::{Order, UPDATES_FROM, WORKER_VERSIONS, is_full, newest_full, order_of, parse_version, version_of};

/// A build's floors, as `roundhoused floors` said them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Floors {
    /// Includes the previous worker version when the build retires it.
    pub(crate) oldest: u64,
    pub(crate) newest: u64,
    /// The oldest release the build updates from, if it says one.
    pub(crate) updates_from: Option<String>,
}

impl Floors {
    /// The build's floors from what `cargo rh build` wrote at `path`, once the worker versions are a range,
    /// and the oldest release it updates from is a release's version.
    pub(crate) fn read(path: &Path) -> anyhow::Result<Self> {
        let unread = || format!("couldn't read the build's floors from {}", path.display());
        let text = fs::read(path).with_context(unread)?;
        let said: Value = serde_json::from_slice(&text).with_context(unread)?;
        let (at, shown) = (path.display(), String::from_utf8_lossy(&text));
        let shown = shown.trim();
        let known = |fields: &Map<String, Value>| {
            fields.keys().all(|name| matches!(name.as_str(), "oldest" | "newest" | "updatesFrom"))
        };
        let end = |end: &str| said.get(end).and_then(Value::as_u64);
        let (oldest, newest) = match (&said, end("oldest"), end("newest")) {
            (Value::Object(fields), Some(oldest), Some(newest)) if known(fields) && (1..=newest).contains(&oldest) => {
                (oldest, newest)
            }
            _ => {
                anyhow::bail!("{at} doesn't give the worker range as oldest and newest: {shown}")
            }
        };
        let updates_from = match said.get("updatesFrom") {
            None => None,
            Some(floor) => match floor.as_str().filter(|floor| parse_version(floor).is_ok()) {
                Some(floor) => Some(floor.to_owned()),
                None => anyhow::bail!(
                    "{at} doesn't say the oldest release the build updates from as a release's version: {shown}"
                ),
            },
        };
        Ok(Self { oldest, newest, updates_from })
    }

    /// Says them on the release's full package, after what vpk wrote.
    pub(crate) fn say_on(&self, full: &mut Value) {
        full[WORKER_VERSIONS] = json!({ "oldest": self.oldest, "newest": self.newest });
        if let Some(floor) = &self.updates_from {
            full[UPDATES_FROM] = json!(floor);
        }
    }
}

/// Older feeds can omit the worker range.
fn worker_versions(asset: &Value) -> anyhow::Result<Option<(u64, u64)>> {
    let Some(said) = asset.get(WORKER_VERSIONS) else { return Ok(None) };
    let end = |end: &str| said.get(end).and_then(Value::as_u64);
    let range = end("oldest").zip(end("newest"));
    range.with_context(|| format!("{}'s package doesn't say its worker versions as a range", shown(asset))).map(Some)
}

fn shown(asset: &Value) -> &str {
    version_of(asset).unwrap_or("a release")
}

/// The oldest release `asset`'s updates from, and `None` for one that says none.
fn updates_from(asset: &Value) -> anyhow::Result<Option<Order>> {
    let Some(floor) = asset.get(UPDATES_FROM) else { return Ok(None) };
    let floor =
        floor.as_str().with_context(|| format!("{}'s package doesn't say its floor as a version", shown(asset)))?;
    parse_version(floor).map(Some)
}

/// Keep the last step across each worker break whether the hub continues or retires the older workers.
pub(crate) fn stepped_to(assets: &[Value]) -> anyhow::Result<BTreeSet<Order>> {
    let mut steps: BTreeMap<(u64, Option<Order>), Order> = BTreeMap::new();
    for asset in assets {
        if is_full(asset)?
            && let Some((oldest, _)) = worker_versions(asset)?
        {
            let version = order_of(asset)?;
            let step = steps.entry((oldest, updates_from(asset)?)).or_insert(version);
            *step = version.max(*step);
        }
    }
    Ok(steps.into_values().collect())
}

/// The newest `keep` releases, and the full package of each release an app steps to, on every channel.
pub(crate) fn kept(assets: Vec<Value>, keep: usize) -> anyhow::Result<Vec<Value>> {
    let mut versions = BTreeSet::new();
    for asset in &assets {
        versions.insert(order_of(asset)?);
    }
    let newest: BTreeSet<Order> = versions.into_iter().rev().take(keep).collect();
    let steps = stepped_to(&assets)?;
    let mut held = Vec::new();
    for asset in assets {
        let version = order_of(&asset)?;
        if newest.contains(&version) || (steps.contains(&version) && is_full(&asset)?) {
            held.push(asset);
        }
    }
    Ok(held)
}

/// Check each platform's actual history again at publication, since it can change after `tools/update-steps` runs.
pub(crate) fn steps_from(assets: &[Value], version: &str, floors: &Floors) -> anyhow::Result<()> {
    if let Some(floor) = &floors.updates_from
        && !distributions::covered_by_bridge(floor, floors.oldest)
    {
        floor_is_a_step(assets, version, floors.oldest, floor)?;
    }
    let Some(latest) = newest_full(assets)? else {
        anyhow::ensure!(
            floors.oldest <= distributions::BRIDGE_WORKER,
            "{version} cannot update from the bridge release with its workers running"
        );
        return Ok(());
    };
    let Some((_, newest)) = worker_versions(latest)? else { return Ok(()) };
    anyhow::ensure!(
        floors.oldest <= newest,
        "{version} cannot update from {} with Worker {newest} running. See \"A break in the worker protocol\" \
         in docs/standards/merging.md",
        version_of(latest)?
    );
    Ok(())
}

/// Apps that only check the worker range must still cross the database floor before they can take this release.
fn floor_is_a_step(assets: &[Value], version: &str, oldest: u64, floor: &str) -> anyhow::Result<()> {
    let from = parse_version(floor)?;
    anyhow::ensure!(
        stepped_to(assets)?.contains(&from),
        "{version} updates from {floor} and nothing older, but the feed doesn't keep {floor} for apps to step to, so \
         an app on a release before it would have none"
    );
    let mut last_before = None;
    for asset in assets {
        if is_full(asset)?
            && let Some((_, newest)) = worker_versions(asset)?
            && newest < oldest
        {
            last_before = last_before.max(Some(order_of(asset)?));
        }
    }
    anyhow::ensure!(
        last_before.is_some_and(|last| from <= last),
        "{version} updates from {floor} and nothing older, which is past the last release before Worker {oldest}. \
         An app that only checks the worker range could skip the database upgrade"
    );
    Ok(())
}
