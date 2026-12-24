use std::collections::{HashMap, HashSet};

use protocol::checksum::Sha256;
use protocol::versions::Versions;
use serde::{Deserialize, Serialize};

use crate::Floors;

/// Only what Velopack doesn't read.
#[derive(Debug, Deserialize)]
pub struct Feed {
    #[serde(rename = "Assets")]
    packages: Vec<Package>,
}

#[derive(Debug, Deserialize)]
struct Package {
    #[serde(rename = "Version")]
    version: String,
    #[serde(rename = "Type")]
    kind: Kind,
    #[serde(rename = "WorkerVersions")]
    worker_versions: Option<Versions>,
    #[serde(rename = "UpdatesFrom")]
    updates_from: Option<String>,
    #[serde(rename = "Hub")]
    hub: Option<Archive>,
}

/// A file a release publishes beside the feed, such as its hub or one of its providers, as something the
/// workflow signed describes it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Archive {
    /// Its name beside the feed.
    #[serde(rename = "FileName")]
    pub file_name: String,
    #[serde(rename = "Size")]
    pub size: u64,
    #[serde(rename = "SHA256")]
    pub sha256: String,
}

#[derive(Debug, thiserror::Error)]
#[error("the archive's SHA-256 in the update feed, {0}, isn't 64 hexadecimal digits")]
pub struct BadChecksum(String);

impl Archive {
    pub fn sha256_bytes(&self) -> Result<[u8; 32], BadChecksum> {
        self.sha256.parse().map(Sha256::bytes).map_err(|_| BadChecksum(self.sha256.clone()))
    }
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
enum Kind {
    Full,
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Release<'a> {
    pub version: &'a str,
    /// Which versions of the worker protocol its hub speaks. `None` from a release from before releases said.
    pub worker_versions: Option<Versions>,
    /// `None` when it updates from any.
    pub updates_from: Option<&'a str>,
    /// The archive of its hub. `None` on a channel that publishes none, and from a release from before releases did.
    pub hub: Option<&'a Archive>,
}

/// Where an update goes from: the running release, the release of the hub whose database it migrates next, and the
/// oldest worker protocol among the workers it has to keep, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Running<'a> {
    pub version: &'a str,
    pub hub: HubRelease<&'a str>,
    pub workers: Option<u32>,
}

/// For an app, the release of the hub it last heard from, which can be older than the app's, or the app's own release
/// once its hub has failed to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubRelease<V> {
    /// The hub's database may be older than any floor, so an update takes only a release that updates from any.
    NotHeard,
    On(V),
}

impl<V: AsRef<str>> HubRelease<V> {
    pub fn as_deref(&self) -> HubRelease<&str> {
        match self {
            Self::NotHeard => HubRelease::NotHeard,
            Self::On(version) => HubRelease::On(version.as_ref()),
        }
    }

    /// Whether an update from this hub takes every release that one from `was` takes. A version that isn't a
    /// release's, such as a build of a commit, is past no floor.
    pub fn past_every_floor_of<W: AsRef<str>>(&self, was: &HubRelease<W>) -> bool {
        // `None`, past no floor, comes before every release.
        self.release_order() >= was.release_order()
    }

    fn release_order(&self) -> Option<[u64; 3]> {
        match self.as_deref() {
            HubRelease::NotHeard => None,
            HubRelease::On(version) => order_of(version).ok(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0} isn't a version the release workflow publishes, which is three numbers")]
pub struct BadVersion(String);

impl Feed {
    pub fn releases(&self) -> impl Iterator<Item = Release<'_>> {
        self.packages.iter().filter(|package| package.kind == Kind::Full).map(|package| Release {
            version: &package.version,
            worker_versions: package.worker_versions,
            updates_from: package.updates_from.as_deref(),
            hub: package.hub.as_ref(),
        })
    }

    pub fn taking_over<'a>(&'a self, running: Running<'_>) -> impl Iterator<Item = Release<'a>> {
        self.releases().filter(move |release| release.takes_over(running))
    }

    /// The releases newer than `running` that take over from it with workers of `oldest` at work, each with the archive
    /// of its hub, newest first. A release with no archive is left out.
    pub fn hub_updates(&self, running: &str, oldest: u32) -> Result<Vec<(&str, &Archive)>, BadVersion> {
        // Its database is from its own release, which it migrated as it started.
        let from = Running { version: running, hub: HubRelease::On(running), workers: Some(oldest) };
        let running = order_of(running)?;
        let mut newer = Vec::new();
        for release in self.taking_over(from) {
            let Some(archive) = release.hub else { continue };
            let order = order_of(release.version)?;
            if order > running {
                newer.push((order, release.version, archive));
            }
        }
        newer.sort_unstable_by_key(|(order, ..)| std::cmp::Reverse(*order));
        Ok(newer.into_iter().map(|(_, version, archive)| (version, archive)).collect())
    }

    /// Why a build with `floors` would leave an app on some release in this feed with no release to step to, if it
    /// would.
    pub fn stranded_by(&self, floors: Floors) -> Result<Option<Stranded<'_>>, BadVersion> {
        let Some(newest) = self.newest()? else { return Ok(None) };
        let newest_speaks = newest.worker_versions.map(|its| its.newest);
        if newest_speaks.is_some_and(|its| floors.workers.oldest > its) {
            return Ok(Some(Stranded::Workers(newest)));
        }
        let Some(floor) = floors.release else { return Ok(None) };
        if order_of(floor)? > order_of(newest.version)? {
            return Ok(Some(Stranded::Release(newest)));
        }
        if !self.steps()?.contains(&order_of(floor)?) {
            return Ok(Some(Stranded::NotKept));
        }
        let mut last: Option<([u64; 3], Release<'_>)> = None;
        for release in self.releases() {
            let order = order_of(release.version)?;
            let before = release.worker_versions.is_some_and(|its| its.newest < floors.workers.oldest);
            if before && last.is_none_or(|(at, _)| order > at) {
                last = Some((order, release));
            }
        }
        let past = match last {
            Some((at, _)) => order_of(floor)? > at,
            None => true,
        };
        Ok(past.then_some(Stranded::PastTheWorkerStep(last.map(|(_, release)| release))))
    }

    /// A missing or invalid version cannot tell the user that their channel is behind.
    pub fn ahead(&self, running: &str) -> bool {
        let (Ok(current), Ok(Some(latest))) = (order_of(running), self.newest()) else { return false };
        order_of(latest.version).is_ok_and(|version| current > version)
    }

    fn newest(&self) -> Result<Option<Release<'_>>, BadVersion> {
        let mut newest: Option<([u64; 3], Release<'_>)> = None;
        for release in self.releases() {
            let order = order_of(release.version)?;
            if newest.is_none_or(|(at, _)| order > at) {
                newest = Some((order, release));
            }
        }
        Ok(newest.map(|(_, release)| release))
    }

    /// The newest release of each floor, which the publisher keeps for an app to step to, as `stepped_to` in
    /// `tools/publish` picks them.
    fn steps(&self) -> Result<HashSet<[u64; 3]>, BadVersion> {
        let mut steps: HashMap<(u32, Option<[u64; 3]>), [u64; 3]> = HashMap::new();
        for release in self.releases() {
            let Some(speaks) = release.worker_versions else { continue };
            let floor = (speaks.oldest, release.updates_from.map(order_of).transpose()?);
            let order = order_of(release.version)?;
            steps.entry(floor).and_modify(|newest| *newest = order.max(*newest)).or_insert(order);
        }
        Ok(steps.into_values().collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stranded<'a> {
    /// The build's hub can't talk to the workers of the newest release, which an app with those at work is on.
    Workers(Release<'a>),
    /// The newest release is older than the oldest release the build updates from.
    Release(Release<'a>),
    /// The feed doesn't keep the build's oldest release to update from for an app to step to.
    NotKept,
    /// The oldest release the build updates from is past the last release whose hub doesn't speak the build's oldest
    /// workers, or there's none.
    PastTheWorkerStep(Option<Release<'a>>),
}

impl Release<'_> {
    /// Whether an update from `running` can take it: its hub speaks the workers the update has to keep, and `running`
    /// and its hub are at least the oldest release it updates from. A hub not heard from yet is past no floor.
    pub fn takes_over(&self, running: Running<'_>) -> bool {
        let hub = match running.hub {
            HubRelease::NotHeard => self.updates_from.is_none(),
            HubRelease::On(hub) => self.updates_from(hub),
        };
        running.workers.is_none_or(|oldest| self.speaks(oldest)) && self.updates_from(running.version) && hub
    }

    pub fn speaks(&self, version: u32) -> bool {
        self.worker_versions.is_some_and(|versions| versions.speaks(version))
    }

    /// Whether this release updates from `version`, comparing them by version rather than as text. A version that isn't
    /// a release's, such as a build of a commit, is past no floor.
    fn updates_from(&self, version: &str) -> bool {
        self.updates_from.is_none_or(
            |oldest| matches!((order_of(oldest), order_of(version)), (Ok(oldest), Ok(version)) if oldest <= version),
        )
    }
}

pub fn is_release(version: &str) -> bool {
    order_of(version).is_ok()
}

pub(crate) fn order_of(version: &str) -> Result<[u64; 3], BadVersion> {
    let bad = || BadVersion(version.to_string());
    let numbers: Vec<u64> = version.split('.').map(str::parse).collect::<Result<_, _>>().map_err(|_| bad())?;
    numbers.try_into().map_err(|_| bad())
}
