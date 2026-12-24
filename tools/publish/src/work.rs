//! A run's folder for a provider target, which the publishing job's steps share: the published list as `read` found it,
//! the list to sign, and the archives packaging made.

use std::path::PathBuf;

use anyhow::Context as _;
use distributions::Target;
use update_feed::{Providers, UpdateFeedKey};

use crate::signed::{Signed, read_pair, write_pair};

pub(crate) struct Work {
    dir: PathBuf,
    target: Target,
    pub(crate) key: UpdateFeedKey,
}

impl Work {
    pub(crate) fn new(dir: PathBuf, target: Target, key: UpdateFeedKey) -> Self {
        Self { dir, target, key }
    }

    pub(crate) fn target(&self) -> &str {
        self.target.name()
    }

    pub(crate) fn current(&self) -> String {
        self.target.provider_selection()
    }

    pub(crate) fn archive_key(&self, provider: &update_feed::PublishedProvider) -> anyhow::Result<String> {
        anyhow::ensure!(update_feed::names_a_file(&provider.name), "invalid provider name");
        crate::release::parse_version(&provider.version)?;
        anyhow::ensure!(
            provider.archive.file_name == self.archive_name(&provider.name, &provider.version),
            "unexpected provider archive"
        );
        Ok(update_feed::provider_key(self.target(), &provider.version, &provider.name))
    }

    /// As packaging names the archive of `version`'s provider called `name`.
    pub(crate) fn archive_name(&self, name: &str, version: &str) -> String {
        distributions::provider_archive(self.target.name(), version, name)
    }

    /// Where packaging put an archive.
    pub(crate) fn archive(&self, file_name: &str) -> PathBuf {
        self.dir.join("releases").join(file_name)
    }

    /// The list to sign, which its signature goes beside.
    pub(crate) fn to_publish(&self) -> PathBuf {
        self.output().join(self.current())
    }

    pub(crate) fn output(&self) -> PathBuf {
        self.dir.join("providers")
    }

    pub(crate) fn base(&self) -> PathBuf {
        self.dir.join("providers-base")
    }

    /// A run reads the published list once, before it writes one.
    pub(crate) fn is_new(&self) -> bool {
        !self.base().exists() && !self.dir.join("providers").exists()
    }

    /// Keeps the published list for the steps after.
    pub(crate) fn keep_published(&self, pair: &Signed) -> anyhow::Result<()> {
        write_pair(&self.base(), &self.current(), pair)
    }

    /// The published list `read` kept, which is empty where nothing was published.
    pub(crate) fn published(&self) -> anyhow::Result<Providers> {
        let Some(pair) = read_pair(&self.base(), &self.current())? else { return Ok(Providers::default()) };
        Providers::read(&pair.file, &pair.signature, &self.key).context("reading the published list the run kept")
    }

    /// The list `list` wrote, once the workflow has signed it.
    pub(crate) fn signed(&self) -> anyhow::Result<(Signed, Providers)> {
        let folder = self.dir.join("providers");
        let pair = read_pair(&folder, &self.current())?
            .with_context(|| format!("{} has no list of providers to publish", folder.display()))?;
        let providers = Providers::read(&pair.file, &pair.signature, &self.key)
            .context("the list of providers to publish isn't signed with the feed's key")?;
        Ok((pair, providers))
    }
}
