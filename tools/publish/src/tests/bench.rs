//! A folder standing in for the bucket, and the publishing job's runs that publish providers to it, signed with a
//! throwaway key.

use std::cell::Cell;
use std::fs;
use std::path::PathBuf;

use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use tempfile::TempDir;
use update_feed::{Providers, UpdateFeedKey};

use crate::built::Built;
use crate::providers;
use crate::store::{Folder, Store};
use crate::work::Work;

pub(super) const MAC: &str = "macos-arm64";
pub(super) const LIST: &str = "channels/edge/providers/macos-arm64.json";
pub(super) const SIGNATURE: &str = "channels/edge/providers/macos-arm64.json.sig";

pub(super) struct Bench {
    dir: TempDir,
    signer: Ed25519KeyPair,
    key: UpdateFeedKey,
    runs: Cell<u32>,
}

/// A bucket whose connection drops as a run uploads one object.
pub(crate) struct Dropping<'a> {
    pub(crate) bucket: Folder,
    pub(crate) at: &'a str,
}

impl Store for Dropping<'_> {
    fn get(&self, key: &str) -> anyhow::Result<Option<Vec<u8>>> {
        self.bucket.get(key)
    }

    fn size(&self, key: &str) -> anyhow::Result<Option<u64>> {
        self.bucket.size(key)
    }

    fn put(&self, key: &str, data: Vec<u8>, content_type: &'static str) -> anyhow::Result<()> {
        anyhow::ensure!(key != self.at, "dropped while uploading {key}");
        self.bucket.put(key, data, content_type)
    }

    fn copy(&self, from: &str, to: &str) -> anyhow::Result<()> {
        anyhow::ensure!(to != self.at, "dropped while copying {from} to {to}");
        self.bucket.copy(from, to)
    }

    fn delete(&self, key: &str) -> anyhow::Result<()> {
        self.bucket.delete(key)
    }
}

/// A build's providers, each by its name and the provider version it speaks.
pub(super) fn built(providers: &[(&str, u32)]) -> Vec<Built> {
    providers
        .iter()
        .map(|(name, provider_version)| Built { name: (*name).into(), provider_version: *provider_version })
        .collect()
}

/// As packaging names the archive of a release's provider, which says its channel.
pub(super) fn archive_name(channel: &str, version: &str, name: &str) -> String {
    format!("Roundhouse-{version}-{channel}-provider-{name}.tar.gz")
}

impl Bench {
    pub(super) fn new() -> Self {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let signer = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let key = UpdateFeedKey(signer.public_key().as_ref().try_into().unwrap());
        Self { dir: tempfile::tempdir().unwrap(), signer, key, runs: Cell::new(0) }
    }

    pub(super) fn bucket(&self) -> Folder {
        Folder(self.dir.path().join("bucket"))
    }

    pub(super) fn in_bucket(&self, name: &str) -> PathBuf {
        self.dir.path().join("bucket").join(name)
    }

    /// Everything in the bucket, by the name it's published under.
    pub(super) fn published(&self) -> Vec<String> {
        keys(&self.bucket())
    }

    /// A run's folder, with nothing in it but where packaging puts archives.
    pub(super) fn work(&self, channel: &str) -> Work {
        self.runs.set(self.runs.get() + 1);
        let dir = self.dir.path().join(format!("run-{}", self.runs.get()));
        fs::create_dir_all(dir.join("releases")).unwrap();
        Work::new(dir, distributions::Target::named(channel).unwrap(), self.key)
    }

    /// What packaging does: puts the archive of each of the build's providers where the run looks for it.
    pub(super) fn pack(work: &Work, version: &str, built: &[Built]) {
        for Built { name, .. } in built {
            fs::write(work.archive(&work.archive_name(name, version)), format!("{name} {version}")).unwrap();
        }
    }

    /// What the workflow does with the list a run wrote.
    pub(super) fn sign(&self, work: &Work) {
        self.sign_file(&work.to_publish());
    }

    pub(super) fn sign_file(&self, list: &std::path::Path) {
        let signature = self.signer.sign(&fs::read(list).unwrap());
        fs::write(list.with_added_extension("sig"), signature.as_ref()).unwrap();
    }

    /// A run up to what it writes: the published list is read, and the build's providers are packaged.
    pub(super) fn start(&self, version: &str, built: &[Built]) -> Work {
        let work = self.work(MAC);
        providers::read(&self.bucket(), &work).unwrap();
        Self::pack(&work, version, built);
        work
    }

    /// One run of the publishing job's steps, on `channel`, of a build with `built`.
    pub(super) fn release_on(
        &self,
        store: &dyn Store,
        channel: &str,
        version: &str,
        built: &[Built],
    ) -> anyhow::Result<Work> {
        let work = self.work(channel);
        providers::read(store, &work)?;
        Self::pack(&work, version, built);
        let files = providers::list(&work, version, built)?;
        if !files.is_empty() {
            for path in files {
                self.sign_file(&path);
            }
            providers::upload(store, &work, version)?;
        }
        Ok(work)
    }

    pub(super) fn release(&self, version: &str, providers: &[(&str, u32)]) -> Work {
        self.release_on(&self.bucket(), MAC, version, &built(providers)).unwrap()
    }

    /// Each provider the published list names, with its release and the provider version it speaks, once the list
    /// matches its signature and each archive is in the bucket as the list describes it.
    pub(super) fn listed(&self, channel: &str) -> Vec<(String, String, u32)> {
        let name = format!("channels/edge/providers/{channel}.json");
        let read = |name: &str| fs::read(self.in_bucket(name)).unwrap();
        let providers = Providers::read(&read(&name), &read(&format!("{name}.sig")), &self.key).unwrap();
        let checked = |provider: update_feed::PublishedProvider| {
            let key = format!("providers/{}/{}/{channel}/provider.tar.gz", provider.name, provider.version);
            let file = archive_name(channel, &provider.version, &provider.name);
            assert_eq!(providers::described(&file, &read(&key)).unwrap(), provider.archive);
            (provider.name, provider.version, provider.provider_version)
        };
        providers.listed.into_iter().map(checked).collect()
    }
}

/// What [`Bench::listed`] gives, as a test writes it.
pub(super) fn these(listed: &[(&str, &str, u32)]) -> Vec<(String, String, u32)> {
    listed.iter().map(|(name, version, speaks)| ((*name).to_owned(), (*version).to_owned(), *speaks)).collect()
}

pub(crate) fn keys(folder: &Folder) -> Vec<String> {
    fn collect(path: &std::path::Path, prefix: &str, keys: &mut Vec<String>) {
        if !path.exists() {
            return;
        }
        for entry in fs::read_dir(path).unwrap() {
            let entry = entry.unwrap();
            let key = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                collect(&entry.path(), &format!("{key}/"), keys);
            } else {
                keys.push(key);
            }
        }
    }
    let mut keys = Vec::new();
    collect(&folder.0, "", &mut keys);
    keys.sort_unstable();
    keys
}
