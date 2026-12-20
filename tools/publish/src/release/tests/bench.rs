//! A folder standing in for the bucket, served over HTTP for `check`, the release job's runs that publish to it, signed
//! with a throwaway key, and packages standing in for vpk's.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use distributions::Target;
use fetching::serving::{Reply, Server, serve};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::{Value, json};
use tempfile::TempDir;
use update_feed::UpdateFeedKey;

use crate::checking::Host;
use crate::release::feed::{
    HUB, assets_of, described, feed_of, file_matches, file_name, files_of, full_of, is_full, text, version_of,
};
use crate::release::prepare::Found;
use crate::release::{Floors, Run, check, merge, metadata, prepare, record, upload};
use crate::signed::{read_pair, write};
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
    public(&key_pair())
}

fn key_pair() -> Ed25519KeyPair {
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
}

fn public(pair: &Ed25519KeyPair) -> UpdateFeedKey {
    UpdateFeedKey(pair.public_key().as_ref().try_into().unwrap())
}

/// Runs a test on each channel, since each has its own feed and downloads, and only some publish a hub or took over
/// from an older channel.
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
        let shared = Shared { dir: tempfile::tempdir().unwrap(), signer: key_pair(), runs: Cell::new(0) };
        fs::create_dir(shared.dir.path().join("bucket")).unwrap();
        Self { shared: Rc::new(shared), target }
    }

    /// Another channel's runs, which publish to the same bucket.
    pub(super) fn on(&self, target: Target) -> Self {
        Self { shared: Rc::clone(&self.shared), target }
    }

    /// Seed a full package in the format releases used before publishing hub archives.
    pub(super) fn before_hubs(&self, version: &str) {
        let name = self.package_name(version, "Full");
        let mut full = self.asset(&name, version, "Full", "early release");
        floors(SPEAKS, None).say_on(&mut full);
        fs::write(self.in_bucket(&name), "early release").unwrap();
        let feed = self.in_bucket(&self.feed());
        fs::write(&feed, feed_of(vec![full]).unwrap()).unwrap();
        self.sign_file(&feed);
    }

    pub(super) fn key(&self) -> UpdateFeedKey {
        public(&self.shared.signer)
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
        let mut held = Vec::new();
        for under in ["", "staging/"] {
            let entries = fs::read_dir(self.in_bucket(under)).into_iter().flatten().flatten();
            for entry in entries.filter(|entry| entry.path().is_file()) {
                let name = format!("{under}{}", entry.file_name().to_string_lossy());
                held.push((name, fs::read(entry.path()).unwrap()));
            }
        }
        held.sort_unstable();
        held
    }

    /// The channel's feed, by the name it's published under.
    pub(super) fn feed(&self) -> String {
        self.target.feed()
    }

    pub(super) fn signature(&self) -> String {
        format!("{}.sig", self.feed())
    }

    /// As vpk names a package, which says its channel.
    pub(super) fn package_name(&self, version: &str, kind: &str) -> String {
        format!("Roundhouse-{version}-{}-{}.nupkg", self.target.name(), kind.to_lowercase())
    }

    /// As packaging names the archive of a release's hub.
    pub(super) fn hub_name(&self, version: &str) -> String {
        format!("Roundhouse-{version}-{}-hub.tar.gz", self.target.name())
    }

    /// Where the record of a release's hub archive is published.
    pub(super) fn record_name(&self, version: &str) -> String {
        crate::release::record::record_name(&self.hub_name(version))
    }

    /// A run's folder, which nothing is in yet.
    pub(super) fn work(&self) -> Run {
        self.shared.runs.set(self.shared.runs.get() + 1);
        let dir = self.dir().join(format!("run-{}", self.shared.runs.get()));
        Run { dir, target: self.target, key: self.key() }
    }

    /// A package as vpk's feed describes it, of a file called `name` that holds `content`.
    pub(super) fn asset(&self, name: &str, version: &str, kind: &str, content: &str) -> Value {
        let path = self.dir().join("described").join(name);
        write(&path, content.as_bytes()).unwrap();
        let said = described(&path).unwrap();
        let of = |field: &str| said.get(field).unwrap().clone();
        json!({
            "PackageId": "Roundhouse",
            "Version": version,
            "Type": kind,
            "FileName": of("FileName"),
            "SHA1": of("SHA1"),
            "SHA256": of("SHA256"),
            "Size": of("Size"),
        })
    }

    /// What vpk and packaging do: add a full package and, given an earlier one, a delta, to the feed in `releases`,
    /// beside what people download and the archive of the hub.
    pub(super) fn pack(&self, run: &Run, version: &str) {
        let (releases, made_by) = (run.releases(), self.shared.runs.get());
        let feed = releases.join(self.feed());
        let mut assets = fs::read(&feed).map_or_default(|feed| assets_of(&feed).unwrap());
        let kinds = if assets.iter().any(|asset| is_full(asset).unwrap()) { 2 } else { 1 };
        for kind in ["Full", "Delta"].into_iter().take(kinds) {
            let name = self.package_name(version, kind);
            let content = format!("{} {version} of run {made_by}", kind.to_lowercase());
            write(&releases.join(&name), content.as_bytes()).unwrap();
            assets.push(self.asset(&name, version, kind, &content));
        }
        for item in self.target.downloads() {
            let download = item.file;
            write(&releases.join(&download), format!("{download} {version}").as_bytes()).unwrap();
        }
        if self.target.has_hub() {
            let hub = format!("hub {version} of run {made_by}");
            write(&releases.join(self.hub_name(version)), hub.as_bytes()).unwrap();
            if let Some(name) = self.target.worker_archive(version) {
                write(&releases.join(name), b"worker").unwrap();
            }
        }
        write(&feed, &feed_of(assets).unwrap()).unwrap();
    }

    /// What the workflow does with a file a step wrote.
    pub(super) fn sign_file(&self, path: &Path) {
        let signature = self.shared.signer.sign(&fs::read(path).unwrap());
        let mut beside = path.as_os_str().to_owned();
        beside.push(".sig");
        fs::write(beside, signature.as_ref()).unwrap();
    }

    /// What the release job signs for `version`: the feed, and the record of its hub's archive on a channel that
    /// publishes one.
    pub(super) fn sign(&self, run: &Run, version: &str) {
        self.sign_file(&run.feed().join(self.feed()));
        if let Some(record) = record(run, version).unwrap() {
            self.sign_file(&record);
        }
    }

    /// A run up to where vpk has packaged `version`.
    pub(super) fn packed(&self, version: &str) -> Run {
        let run = self.work();
        prepare(&self.bucket(), &run, version).unwrap();
        self.pack(&run, version);
        run
    }

    /// A run that stops before it uploads, with the older channel's feed not written yet.
    pub(super) fn merged(&self, version: &str) -> Run {
        let run = self.packed(version);
        merge(&run, version, 10, &floors(SPEAKS, None)).unwrap();
        self.sign(&run, version);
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
        if prepare(store, &run, version)? == Found::New {
            self.pack(&run, version);
            more(&run);
            for path in metadata(&run, version, keep, floors)? {
                self.sign_file(&path);
            }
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

    /// What the older channel's feed offers, where an app packaged before this channel was named still looks.
    pub(super) fn offered_on_the_older_channel(&self) -> Vec<Value> {
        self.listed_in(&self.target.older_feed().unwrap())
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
                assert!(file_matches(&self.in_bucket(name), file).unwrap(), "{name}");
            }
        }
    }

    /// The bucket as it is now, served the way apps read it.
    pub(super) fn serve(&self) -> Server {
        let files = fs::read_dir(self.in_bucket("")).unwrap().flatten().filter(|entry| entry.path().is_file());
        let served = |entry: fs::DirEntry| {
            (entry.file_name().to_string_lossy().into_owned(), vec![Reply::file(fs::read(entry.path()).unwrap())])
        };
        serve(files.map(served).collect()).unwrap()
    }

    /// Checks what apps would read of the bucket as it is now, from a host that gets `tries` to serve it.
    pub(super) fn check(&self, run: &Run, version: &str, tries: u32) -> anyhow::Result<Vec<String>> {
        let server = self.serve();
        check(&Host::new(&server.base, tries, Duration::ZERO), run, version)
    }
}
