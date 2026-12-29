//! A folder standing in for the bucket, served over HTTP for `check`, the release job's runs that publish to it, signed
//! with a throwaway key, and packages standing in for vpk's.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use distributions::Target;
use fetching::serving::{Reply, Server, serve};
use ring::signature::Ed25519KeyPair;
use serde_json::Value;
use tempfile::TempDir;
use update_feed::UpdateFeedKey;

use crate::checking::Host;
use crate::release::feed::{HUB, assets_of, file_matches, file_name, files_of, full_of, is_full, text, version_of};
use crate::release::prepare::Found;
use crate::release::{Floors, Run, check, metadata, prepare, record, sample, upload};
use crate::signed::read_pair;
use crate::store::{Folder, Store};

/// The worker versions a build's hub speaks, unless a test says others.
pub(super) const SPEAKS: (u64, u64) = (3, 4);

/// A build's floors: the worker versions its hub speaks, and the oldest release it updates from, if it says one.
pub(super) fn floors(speaks: (u64, u64), updates_from: Option<&str>) -> Floors {
    Floors { oldest: speaks.0, newest: speaks.1, updates_from: updates_from.map(str::to_owned) }
}

/// What [`Bench::published`] gives, as a test writes it.
pub(super) fn these(listed: &[(&str, &str)]) -> Vec<(String, String)> {
    listed.iter().map(|(version, kind)| ((*version).to_owned(), (*kind).to_owned())).collect()
}

pub(super) fn refused<T>(done: anyhow::Result<T>, why: &str) {
    let said = done.err().map_or_default(|e| format!("{e:#}"));
    assert!(said.contains(why), "{said:?} doesn't say {why:?}");
}

/// A key other than the one the bench signs with.
pub(super) fn another_key() -> UpdateFeedKey {
    sample::public(&sample::signer().unwrap()).unwrap()
}

/// Runs a test on each channel, since each has its own feed and downloads, and only some publish a hub.
pub(super) fn each(test: impl Fn(&Bench)) {
    for channel in Target::ALL {
        eprintln!("on {}", channel.name());
        test(&Bench::new(channel));
    }
}

/// What the benches of one bucket share.
struct Shared {
    dir: TempDir,
    signer: Ed25519KeyPair,
    runs: Cell<u32>,
}

pub(super) struct Bench {
    shared: Rc<Shared>,
    pub(super) target: Target,
}

impl Bench {
    pub(super) fn new(target: Target) -> Self {
        let shared =
            Shared { dir: tempfile::tempdir().unwrap(), signer: sample::signer().unwrap(), runs: Cell::new(0) };
        fs::create_dir(shared.dir.path().join("bucket")).unwrap();
        Self { shared: Rc::new(shared), target }
    }

    /// Another channel's runs, which publish to the same bucket.
    pub(super) fn on(&self, target: Target) -> Self {
        Self { shared: Rc::clone(&self.shared), target }
    }

    pub(super) fn key(&self) -> UpdateFeedKey {
        sample::public(&self.shared.signer).unwrap()
    }

    pub(super) fn dir(&self) -> &Path {
        self.shared.dir.path()
    }

    pub(super) fn bucket(&self) -> Folder {
        Folder(self.dir().join("bucket"))
    }

    pub(super) fn in_bucket(&self, name: &str) -> PathBuf {
        self.dir().join("bucket").join(name)
    }

    /// Every file in the bucket, by the name it's published under, with what it holds.
    pub(super) fn held(&self) -> Vec<(String, Vec<u8>)> {
        crate::tests::bench::keys(&self.bucket())
            .into_iter()
            .map(|name| {
                let bytes = fs::read(self.in_bucket(&name)).unwrap();
                (name, bytes)
            })
            .collect()
    }

    /// The channel's feed, by the name it's published under.
    pub(super) fn feed(&self) -> String {
        self.target.selection()
    }

    pub(super) fn signature(&self) -> String {
        format!("{}.sig", self.feed())
    }

    /// As vpk names a package, which says its channel.
    pub(super) fn package_name(&self, version: &str, kind: &str) -> String {
        sample::package_name(self.target, version, kind)
    }

    /// As packaging names the archive of a release's hub.
    pub(super) fn hub_name(&self, version: &str) -> String {
        format!("Roundhouse-{version}-{}-hub.tar.gz", self.target.name())
    }

    /// Where the record of a release's hub archive is published.
    pub(super) fn record_name(&self, version: &str) -> String {
        self.target.plan(version).hub.unwrap().archive.signed_record
    }

    /// A run's folder, which nothing is in yet.
    pub(super) fn work(&self) -> Run {
        self.shared.runs.set(self.shared.runs.get() + 1);
        let dir = self.dir().join(format!("run-{}", self.shared.runs.get()));
        Run { dir, target: self.target, channel: update_feed::Channel::Edge, key: self.key() }
    }

    /// A package as vpk's feed describes it, of a file called `name` that holds `content`.
    pub(super) fn asset(&self, name: &str, version: &str, kind: &str, content: &str) -> Value {
        sample::asset(&self.dir().join("described").join(name), version, kind, content).unwrap()
    }

    pub(super) fn pack(&self, run: &Run, version: &str) {
        sample::pack(run, version, self.shared.runs.get()).unwrap();
    }

    /// What the workflow does with a file a step wrote.
    pub(super) fn sign_file(&self, path: &Path) {
        let signature = self.shared.signer.sign(&fs::read(path).unwrap());
        let mut beside = path.as_os_str().to_owned();
        beside.push(".sig");
        fs::write(beside, signature.as_ref()).unwrap();
    }

    /// Sign the channel, manifest and any hub record.
    pub(super) fn sign(&self, run: &Run, version: &str) {
        self.sign_file(&run.feed().join(self.feed()));
        self.sign_file(&run.feed().join(run.target.plan(version).manifest));
        if let Some(record) = record(run, version).unwrap() {
            self.sign_file(&record);
        }
    }

    /// Finish preparing the signed metadata without writing to the bucket.
    pub(super) fn ready(&self, version: &str) -> Run {
        let run = self.packed(version);
        self.sign_metadata(&run, version, 10, &floors(SPEAKS, None)).unwrap();
        run
    }

    pub(super) fn sign_metadata(&self, run: &Run, version: &str, keep: usize, floors: &Floors) -> anyhow::Result<()> {
        for path in metadata(run, version, keep, floors)? {
            self.sign_file(&path);
        }
        Ok(())
    }

    /// A run up to where vpk has packaged `version`.
    pub(super) fn packed(&self, version: &str) -> Run {
        let run = self.work();
        prepare(&self.bucket(), &run, version).unwrap();
        self.pack(&run, version);
        run
    }

    /// One run of the release job, of a build with these floors, which keeps the newest `keep` releases.
    pub(super) fn release_on(
        &self,
        store: &dyn Store,
        version: &str,
        keep: usize,
        floors: &Floors,
    ) -> anyhow::Result<Run> {
        self.release_packed(store, version, keep, floors, |_| ())
    }

    /// One whose packaging also does `more` to what it made, before the feed lists any of it.
    pub(super) fn release_packed(
        &self,
        store: &dyn Store,
        version: &str,
        keep: usize,
        floors: &Floors,
        more: impl FnOnce(&Run),
    ) -> anyhow::Result<Run> {
        let run = self.work();
        let state = prepare(store, &run, version)?;
        if state != Found::Published {
            if state == Found::New {
                self.pack(&run, version);
                more(&run);
            }
            self.sign_metadata(&run, version, keep, floors)?;
            upload(store, &run, version)?;
        }
        Ok(run)
    }

    pub(super) fn release(&self, version: &str) -> Run {
        self.release_keeping(version, 10)
    }

    pub(super) fn release_keeping(&self, version: &str, keep: usize) -> Run {
        self.release_of(version, keep, &floors(SPEAKS, None))
    }

    pub(super) fn release_of(&self, version: &str, keep: usize, floors: &Floors) -> Run {
        self.release_on(&self.bucket(), version, keep, floors).unwrap()
    }

    /// The packages the feed published as `name` lists, once it matches its signature.
    fn listed_in(&self, name: &str) -> Vec<Value> {
        let pair = read_pair(&self.in_bucket(""), name).unwrap().unwrap_or_else(|| panic!("{name} isn't published"));
        assert!(self.key().verify(&pair.file, &pair.signature).is_ok(), "{name} doesn't match its signature");
        assets_of(&pair.file).unwrap()
    }

    pub(super) fn assets(&self) -> Vec<Value> {
        self.listed_in(&self.feed())
    }

    /// Each package the published feed lists, by its release and whether it's whole.
    pub(super) fn published(&self) -> Vec<(String, String)> {
        let of = |asset: &Value| (version_of(asset).unwrap().to_owned(), text(asset, "Type").unwrap().to_owned());
        let mut published: Vec<(String, String)> = self.assets().iter().map(of).collect();
        published.sort_unstable();
        published
    }

    /// The full packages the published feed lists for `version`.
    pub(super) fn full(&self, version: &str) -> Vec<Value> {
        full_of(&self.assets(), version).unwrap().into_iter().cloned().collect()
    }

    /// What the published feed says of `version`'s hub archive.
    pub(super) fn hub_of(&self, version: &str) -> Option<Value> {
        self.full(version)[0].get(HUB).cloned()
    }

    pub(super) fn assert_packages_match(&self) {
        for asset in self.assets() {
            for file in files_of(&asset) {
                let name = file_name(file).unwrap();
                let version = version_of(&asset).unwrap();
                let plan = self.target.plan(version);
                let key = if name == self.hub_name(version) {
                    plan.hub.unwrap().archive.key
                } else if name.ends_with("-worker.tar.gz") {
                    plan.worker.unwrap().key
                } else if is_full(&asset).unwrap() {
                    plan.desktop.full
                } else {
                    plan.desktop.delta
                };
                assert!(file_matches(&self.in_bucket(&key), file).unwrap(), "{name}");
            }
        }
    }

    /// The bucket as it is now, served the way apps read it.
    pub(super) fn serve(&self) -> Server {
        let files = self.held().into_iter().map(|(name, bytes)| (name, vec![Reply::file(bytes)]));
        serve(files.collect()).unwrap()
    }

    /// Checks what apps would read of the bucket as it is now, from a host that gets `tries` to serve it.
    pub(super) fn check(&self, run: &Run, version: &str, tries: u32) -> anyhow::Result<Vec<String>> {
        let server = self.serve();
        check(&Host::new(&server.base, tries, Duration::ZERO), run, version)
    }
}
