//! A release's two floors, which its full package says in the feed: which versions of the worker protocol its hub
//! speaks, and the oldest release it updates from. The feed keeps the newest release of each floor for apps to step
//! to, and a release an app on the newest published one couldn't take is refused.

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
    /// The oldest version of the worker protocol the build's hub speaks.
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
        let speaks = match (&said, end("oldest"), end("newest")) {
            (Value::Object(fields), Some(oldest), Some(newest)) if known(fields) && (1..=newest).contains(&oldest) => {
                (oldest, newest)
            }
            _ => {
                anyhow::bail!("{at} doesn't say which worker versions the build speaks, as oldest and newest: {shown}")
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
        Ok(Self { oldest: speaks.0, newest: speaks.1, updates_from })
    }

    /// Says them on the release's full package, after what vpk wrote.
    pub(crate) fn say_on(&self, full: &mut Value) {
        full[WORKER_VERSIONS] = json!({ "oldest": self.oldest, "newest": self.newest });
        if let Some(floor) = &self.updates_from {
            full[UPDATES_FROM] = json!(floor);
        }
    }
}

/// The oldest and newest worker versions the hub of `asset`'s release speaks. `None` for a release from before
/// releases said what they speak.
fn speaks(asset: &Value) -> anyhow::Result<Option<(u64, u64)>> {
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

/// The version of the newest release of each floor, which an app steps to while it can't take a newer one: with
/// workers as old as its oldest at work, or on a release older than the next one's floor. A hub speaks only its worker
/// version and the one before, so those include the last release before each break.
pub(crate) fn stepped_to(assets: &[Value]) -> anyhow::Result<BTreeSet<Order>> {
    let mut steps: BTreeMap<(u64, Option<Order>), Order> = BTreeMap::new();
    for asset in assets {
        if is_full(asset)?
            && let Some((oldest, _)) = speaks(asset)?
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

/// Refuses `version`, with these floors, if an app on the newest published release couldn't take it, so it would
/// have no release to step to, as "A break in the worker protocol" in `docs/standards/merging.md` says. That's where
/// its hub doesn't speak that release's workers, or where that release is older than the oldest one it updates from.
/// `tools/update-steps` holds such a change back in the merge queue, so this only catches one that got past it. A
/// release from before releases said what they speak says nothing to check.
pub(crate) fn steps_from(assets: &[Value], version: &str, floors: &Floors) -> anyhow::Result<()> {
    if let Some(floor) = &floors.updates_from
        && !distributions::covered_by_bridge(floor, floors.oldest)
    {
        floor_is_a_step(assets, version, floors.oldest, floor)?;
    }
    let Some(latest) = newest_full(assets)? else {
        anyhow::ensure!(
            floors.oldest <= distributions::BRIDGE_WORKER,
            "{version}'s hub cannot run the bridge release's workers"
        );
        return Ok(());
    };
    let Some((_, newest)) = speaks(latest)? else { return Ok(()) };
    anyhow::ensure!(
        floors.oldest <= newest,
        "{version}'s hub doesn't speak workers of protocol {newest}, which {}'s do, so an app with those at work \
         could never update. tools/update-steps should have held the newer break back in the merge queue. \"A break \
         in the worker protocol\" in docs/standards/merging.md says what's left to do",
        version_of(latest)?
    );
    Ok(())
}

/// Refuses `version` unless `floor`, the oldest release it updates from, is one this channel's feed keeps for apps
/// to step to, so a person whose hub refuses a database that old can still install it. That release can be no newer
/// than the last whose hub doesn't speak `oldest`, the oldest workers `version`'s hub does, since only those carry an
/// app from before releases said what they update from through it: such an app takes `version` only once its hub's
/// workers are that new, and the database it has is then from a release at least as new.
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
            && let Some((_, newest)) = speaks(asset)?
            && newest < oldest
        {
            last_before = last_before.max(Some(order_of(asset)?));
        }
    }
    anyhow::ensure!(
        last_before.is_some_and(|last| from <= last),
        "{version} updates from {floor} and nothing older, which is past the last release whose hub doesn't speak \
         workers of protocol {oldest}, so an app from before releases said what they update from could step past it"
    );
    Ok(())
}
