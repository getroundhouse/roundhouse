//! A run's folder for a channel, which the publishing job's steps share: the published list as `read` found it, the
//! list to sign, and the archives packaging made.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use update_feed::{Providers, UpdateFeedKey, names_a_file};

pub(crate) struct Work {
    dir: PathBuf,
    channel: String,
    pub(crate) key: UpdateFeedKey,
}

/// A list and its signature, as they're published.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Pair {
    pub(crate) list: Vec<u8>,
    pub(crate) signature: Vec<u8>,
}

impl Work {
    /// `channel` is part of each file's name, so it's lowercase words joined by hyphens.
    pub(crate) fn new(dir: PathBuf, channel: String, key: UpdateFeedKey) -> anyhow::Result<Self> {
        anyhow::ensure!(names_a_file(&channel), "{channel:?} isn't a channel, such as linux-arm64");
        Ok(Self { dir, channel, key })
    }

    pub(crate) fn channel(&self) -> &str {
        &self.channel
    }

    /// Where the channel's list is published.
    pub(crate) fn list_name(&self) -> String {
        Providers::name(&self.channel)
    }

    /// As packaging names the archive of `version`'s provider called `name`.
    pub(crate) fn archive_name(&self, name: &str, version: &str) -> String {
        format!("Roundhouse-{version}-{}-provider-{name}.tar.gz", self.channel)
    }

    /// Where packaging put an archive.
    pub(crate) fn archive(&self, file_name: &str) -> PathBuf {
        self.dir.join("releases").join(file_name)
    }

    /// The list to sign, which its signature goes beside.
    pub(crate) fn to_publish(&self) -> PathBuf {
        self.dir.join("providers").join(self.list_name())
    }

    fn base(&self) -> PathBuf {
        self.dir.join("providers-base")
    }

    /// A run reads the published list once, before it writes one.
    pub(crate) fn is_new(&self) -> bool {
        !self.base().exists() && !self.dir.join("providers").exists()
    }

    /// Keeps the published list for the steps after.
    pub(crate) fn keep_published(&self, pair: &Pair) -> anyhow::Result<()> {
        let (base, name) = (self.base(), self.list_name());
        fs::create_dir_all(&base).with_context(|| format!("making {}", base.display()))?;
        fs::write(base.join(&name), &pair.list).with_context(|| format!("keeping the published {name}"))?;
        fs::write(base.join(format!("{name}.sig")), &pair.signature)
            .with_context(|| format!("keeping the signature of the published {name}"))
    }

    /// The published list `read` kept, which is empty where nothing was published.
    pub(crate) fn published(&self) -> anyhow::Result<Providers> {
        let Some(pair) = pair_in(&self.base(), &self.list_name())? else { return Ok(Providers::default()) };
        Providers::read(&pair.list, &pair.signature, &self.key).context("reading the published list the run kept")
    }

    /// The list `list` wrote, once the workflow has signed it.
    pub(crate) fn signed(&self) -> anyhow::Result<(Pair, Providers)> {
        let folder = self.dir.join("providers");
        let pair = pair_in(&folder, &self.list_name())?
            .with_context(|| format!("{} has no list of providers to publish", folder.display()))?;
        let providers = Providers::read(&pair.list, &pair.signature, &self.key)
            .context("the list of providers to publish isn't signed with the feed's key")?;
        Ok((pair, providers))
    }
}

/// `None` where the folder has no list. A list with no signature beside it has an empty one, which matches nothing.
fn pair_in(folder: &Path, name: &str) -> anyhow::Result<Option<Pair>> {
    let path = folder.join(name);
    if !path.exists() {
        return Ok(None);
    }
    let list = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let signature = fs::read(folder.join(format!("{name}.sig"))).unwrap_or_default();
    Ok(Some(Pair { list, signature }))
}
