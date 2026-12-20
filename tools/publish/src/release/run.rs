//! The release job's shared folder and the signed feed each run starts from.

use std::path::PathBuf;

use update_feed::UpdateFeedKey;

use super::feed::{assets_of, newest_of};
use crate::channel::Channel;
use crate::signed::Signed;
use crate::store::Store;

pub(crate) struct Run {
    pub(crate) dir: PathBuf,
    pub(crate) channel: Channel,
    /// The app's public key, which every feed it takes is signed with.
    pub(crate) key: UpdateFeedKey,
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

/// The feed published as `name`, and its signature, once they match: the newer of the one apps read and the one
/// under `staging/`. `None` only when nothing has been published.
pub(crate) fn published(store: &dyn Store, run: &Run, name: &str) -> anyhow::Result<Option<Signed>> {
    let (mut found, mut newest) = (false, None);
    for (at, pair) in Signed::candidates(store, name)? {
        let Some(pair) = pair else { continue };
        found = true;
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
