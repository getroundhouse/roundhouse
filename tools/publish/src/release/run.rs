//! A run's folder, which the release job's steps share, and the pairs of a file and its signature they pass through
//! it and the bucket.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use update_feed::UpdateFeedKey;

use super::feed::{assets_of, newest_of};
use crate::channel::Channel;
use crate::store::Store;

pub(crate) struct Run {
    pub(crate) dir: PathBuf,
    pub(crate) channel: Channel,
    /// The app's public key, which every feed it takes is signed with.
    pub(crate) key: UpdateFeedKey,
}

/// A feed, or the record of a hub's archive, and its signature, as they're published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Signed {
    pub(crate) file: Vec<u8>,
    pub(crate) signature: Vec<u8>,
}

impl Run {
    /// Where `prepare` keeps the published feed.
    pub(crate) fn base(&self) -> PathBuf {
        self.dir.join("base")
    }

    /// Where `merge` writes the feed to sign, and `record` the record.
    pub(crate) fn feed(&self) -> PathBuf {
        self.dir.join("feed")
    }

    /// Where vpk and packaging put what they make.
    pub(crate) fn releases(&self) -> PathBuf {
        self.dir.join("releases")
    }

    /// Where `bridge` writes the older channel's feed to sign.
    pub(crate) fn bridge(&self) -> PathBuf {
        self.dir.join("bridge")
    }

    /// Whether the signature is the app's key's, of exactly the file.
    pub(crate) fn matches(&self, pair: &Signed) -> bool {
        self.key.verify(&pair.file, &pair.signature).is_ok()
    }
}

pub(crate) fn write(path: &Path, held: &[u8]) -> anyhow::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    }
    fs::write(path, held).with_context(|| format!("writing {}", path.display()))
}

pub(crate) fn write_pair(folder: &Path, name: &str, pair: &Signed) -> anyhow::Result<()> {
    write(&folder.join(name), &pair.file)?;
    write(&folder.join(format!("{name}.sig")), &pair.signature)
}

/// `None` where the folder has no file called `name`. One with no signature beside it has an empty one, which matches
/// nothing.
pub(crate) fn read_pair(folder: &Path, name: &str) -> anyhow::Result<Option<Signed>> {
    let path = folder.join(name);
    if !path.exists() {
        return Ok(None);
    }
    let file = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let signature = fs::read(folder.join(format!("{name}.sig"))).unwrap_or_default();
    Ok(Some(Signed { file, signature }))
}

/// Uploads the file called `name` in `folder`, and its signature, to be published as `at`.
pub(crate) fn put_pair(store: &dyn Store, at: &str, folder: &Path, name: &str) -> anyhow::Result<()> {
    store.put(at, &folder.join(name), "application/json")?;
    store.put(&format!("{at}.sig"), &folder.join(format!("{name}.sig")), "application/octet-stream")
}

/// Whether the bucket holds exactly `pair` as `name`.
pub(crate) fn reads_back(store: &dyn Store, name: &str, pair: &Signed) -> anyhow::Result<bool> {
    let (file, signature) = (store.get(name)?, store.get(&format!("{name}.sig"))?);
    Ok(file.as_ref() == Some(&pair.file) && signature.as_ref() == Some(&pair.signature))
}

/// The feed published as `name`, and its signature, once they match: the newer of the one apps read and the one
/// under `staging/`. `None` only when nothing has been published.
pub(crate) fn published(store: &dyn Store, run: &Run, name: &str) -> anyhow::Result<Option<Signed>> {
    let (mut found, mut newest) = (false, None);
    for at in [name.to_owned(), format!("staging/{name}")] {
        let (file, signature) = (store.get(&at)?, store.get(&format!("{at}.sig"))?);
        if file.is_none() && signature.is_none() {
            continue;
        }
        found = true;
        let pair = Signed { file: file.unwrap_or_default(), signature: signature.unwrap_or_default() };
        if !run.matches(&pair) {
            eprintln!("{at} and its signature don't match, or one is missing");
            continue;
        }
        let release = newest_of(&assets_of(&pair.file)?)?;
        // The first pair is the feed apps read, which wins a tie.
        if newest.as_ref().is_none_or(|(kept, _)| release > *kept) {
            newest = Some((release, pair));
        }
    }
    anyhow::ensure!(
        newest.is_some() || !found,
        "no published feed matches its signature, so nothing in the bucket can be trusted"
    );
    Ok(newest.map(|(_, pair)| pair))
}
