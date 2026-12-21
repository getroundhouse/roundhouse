//! One signed description of the app build. A feed can offer the full package without the delta, and
//! can forget the build entirely without losing the checksums of its hub and worker.

use std::fs;

use anyhow::{Context as _, ensure};
use distributions::Plan;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::feed::{
    BUILD, HUB, UPDATES_FROM, WORKER, WORKER_VERSIONS, assets_of, described, file_matches, file_name, matches_bytes,
    newest_full, of_version, text, version_of,
};
use super::{Floors, Run};
use crate::signed::Signed;
use crate::store::Store;

#[derive(Deserialize, Serialize)]
pub(crate) struct Manifest {
    target: String,
    version: String,
    pub(crate) floors: Floors,
    // Keep even Velopack fields the publisher doesn't interpret, such as release notes.
    full: Artifact,
    delta: Option<Delta>,
    hub: Option<Artifact>,
    worker: Option<Artifact>,
    downloads: Vec<Artifact>,
}

#[derive(Deserialize, Serialize)]
struct Delta {
    from: String,
    package: Artifact,
}

/// `key` is the immutable location. Velopack and installed hubs require a basename in `FileName`.
#[derive(Deserialize, Serialize)]
struct Artifact {
    key: String,
    #[serde(flatten)]
    description: Value,
}

pub(crate) struct File<'a> {
    pub(crate) key: &'a str,
    pub(crate) description: &'a Value,
    pub(crate) content_type: &'static str,
}

impl Artifact {
    fn new(key: &str, description: Value) -> Self {
        Self { key: key.to_owned(), description }
    }

    fn file(&self, content_type: &'static str) -> File<'_> {
        File { key: &self.key, description: &self.description, content_type }
    }
}

impl Manifest {
    pub(crate) fn packaged(run: &Run, plan: &Plan<'_>, floors: &Floors, history: &[Value]) -> anyhow::Result<Self> {
        let path = run.releases().join(&plan.desktop.feed);
        let feed = fs::read(&path).with_context(|| format!("reading the feed vpk wrote, {}", path.display()))?;
        let assets = assets_of(&feed)?;
        let (mut full, mut delta) = (None, None);
        for package in of_version(&assets, plan.version)? {
            match text(package, "Type")? {
                "Full" if full.is_none() => full = Some(package.clone()),
                "Delta" if delta.is_none() => {
                    let previous = newest_full(history)?.context("vpk made a delta with no previous release")?;
                    delta = Some(Delta {
                        from: version_of(previous)?.to_owned(),
                        package: Artifact::new(&plan.desktop.delta, package.clone()),
                    });
                }
                kind => anyhow::bail!("unexpected or duplicate {kind} package for {}", plan.version),
            }
        }
        let full = full.with_context(|| format!("vpk didn't make one full package for {}", plan.version))?;
        let packaged = |name: &str, key: &str| -> anyhow::Result<Artifact> {
            let path = run.releases().join(name);
            ensure!(path.is_file(), "packaging made no {name}");
            Ok(Artifact::new(key, described(&path)?))
        };
        let downloads = plan
            .desktop
            .downloads
            .iter()
            .map(|item| packaged(&item.file, &item.versioned))
            .collect::<anyhow::Result<Vec<_>>>()?;
        let build = Self {
            target: run.target.name().to_owned(),
            version: plan.version.to_owned(),
            floors: floors.clone(),
            full: Artifact::new(&plan.desktop.full, full),
            delta,
            hub: plan.hub.as_ref().map(|hub| packaged(&hub.archive.file, &hub.archive.key)).transpose()?,
            worker: plan.worker.as_ref().map(|worker| packaged(&worker.file, &worker.key)).transpose()?,
            downloads,
        };
        build.validate(plan)?;
        for package in build.packages() {
            let name = file_name(package)?;
            ensure!(
                file_matches(&run.releases().join(name), package)?,
                "{name} doesn't match what vpk's feed says of it"
            );
        }
        Ok(build)
    }

    pub(crate) fn signed(run: &Run, plan: &Plan<'_>, pair: &Signed) -> anyhow::Result<Self> {
        ensure!(run.matches(pair), "{} isn't signed with the app's key", plan.manifest);
        let build: Self = serde_json::from_slice(&pair.file).context("reading the signed build manifest")?;
        build.validate(plan)?;
        Ok(build)
    }

    fn validate(&self, plan: &Plan<'_>) -> anyhow::Result<()> {
        let target = plan.target.name();
        let version = plan.version;
        ensure!(self.target == target && self.version == version, "wrong build in {}", plan.manifest);
        for (kind, file, key) in std::iter::once(("Full", &self.full, &plan.desktop.full))
            .chain(self.delta.iter().map(|d| ("Delta", &d.package, &plan.desktop.delta)))
        {
            let package = &file.description;
            let id = plan.desktop.package_id;
            let expected = format!("{id}-{version}-{target}-{}.nupkg", kind.to_lowercase());
            ensure!(
                file.key == *key
                    && text(package, "PackageId")? == id
                    && text(package, "Type")? == kind
                    && version_of(package)? == version
                    && file_name(package)? == expected
                    && ["key", BUILD, HUB, WORKER, WORKER_VERSIONS, UPDATES_FROM]
                        .iter()
                        .all(|field| package.get(field).is_none()),
                "unexpected {kind} package for {target} {version}"
            );
        }
        let matches = |file: &Option<Artifact>, archive: Option<&distributions::Archive>| match (file, archive) {
            (Some(file), Some(archive)) => {
                file.key == archive.key && file_name(&file.description).is_ok_and(|n| n == archive.file)
            }
            (None, None) => true,
            _ => false,
        };
        ensure!(
            matches(&self.hub, plan.hub.as_ref().map(|h| &h.archive))
                && matches(&self.worker, plan.worker.as_ref())
                && self.downloads.len() == plan.desktop.downloads.len(),
            "wrong archives or downloads in {}",
            plan.manifest
        );
        for (file, item) in self.downloads.iter().zip(&plan.desktop.downloads) {
            ensure!(
                file.key == item.versioned && file_name(&file.description)? == item.file,
                "wrong download in {}",
                plan.manifest
            );
        }
        Ok(())
    }

    pub(crate) fn packages(&self) -> impl Iterator<Item = &Value> {
        std::iter::once(&self.full.description).chain(self.delta.iter().map(|d| &d.package.description))
    }

    /// A delta can be omitted when publishing against a different predecessor.
    pub(crate) fn packages_and_archives(&self, listed: &[&Value]) -> Vec<File<'_>> {
        let mut files = vec![self.full.file("application/octet-stream")];
        if let Some(delta) = &self.delta
            && listed.contains(&&delta.package.description)
        {
            files.push(delta.package.file("application/octet-stream"));
        }
        files.extend(self.hub.iter().chain(&self.worker).map(|file| file.file("application/gzip")));
        files
    }

    pub(crate) fn files(&self, plan: &Plan<'_>, listed: &[&Value]) -> Vec<File<'_>> {
        let mut files = self.packages_and_archives(listed);
        for (download, item) in self.downloads.iter().zip(&plan.desktop.downloads) {
            files.push(download.file(item.content_type));
        }
        files
    }

    pub(crate) fn verify_files(&self, store: &dyn Store, plan: &Plan<'_>, listed: &[&Value]) -> anyhow::Result<()> {
        self.files(plan, listed).into_par_iter().try_for_each(|file| {
            let key = file.key;
            let bytes = store.get(key)?.with_context(|| format!("missing {key} in stored build"))?;
            ensure!(matches_bytes(&bytes, file.description)?, "{key} doesn't match the stored build");
            Ok(())
        })
    }

    /// A delta only applies to the full package Velopack started from.
    pub(crate) fn assets(&self, name: &str, previous: Option<&str>) -> Vec<Value> {
        let mut full = self.full.description.clone();
        full[BUILD] = Value::from(name);
        self.floors.say_on(&mut full);
        if let Some(hub) = &self.hub {
            full[HUB] = hub.description.clone();
        }
        if let Some(worker) = &self.worker {
            full[WORKER] = worker.description.clone();
        }
        let mut assets = vec![full];
        if let Some(delta) = &self.delta
            && previous == Some(&delta.from)
        {
            assets.push(delta.package.description.clone());
        }
        assets
    }
}

/// The signature goes up first. An interrupted signature upload alone commits nothing.
pub(crate) fn stored(store: &dyn Store, run: &Run, plan: &Plan<'_>) -> anyhow::Result<Option<(Signed, Manifest)>> {
    let Some(file) = store.get(&plan.manifest)? else { return Ok(None) };
    let signature = store.get(&format!("{}.sig", plan.manifest))?.context("missing build signature")?;
    let pair = Signed { file, signature };
    let build = Manifest::signed(run, plan, &pair)?;
    Ok(Some((pair, build)))
}
