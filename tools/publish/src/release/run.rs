//! The release job's shared folder and the signed feed each run starts from.

use std::path::PathBuf;

use anyhow::Context as _;
use distributions::{Plan, Target};
use update_feed::{Channel, UpdateFeedKey};

use super::feed::{assets_of, newest_full, order_of, version_of};
use crate::signed::Signed;
use crate::store::Store;

pub(crate) struct Run {
    pub(crate) dir: PathBuf,
    pub(crate) target: Target,
    pub(crate) channel: Channel,
    /// The app's public key, which every feed it takes is signed with.
    pub(crate) key: UpdateFeedKey,
}

impl Run {
    pub(super) fn plan<'a>(&self, version: &'a str) -> Plan<'a> {
        self.target.app_on(version, self.channel)
    }

    pub(super) fn selection(&self) -> String {
        self.channel.selection(self.target.name())
    }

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

    /// Whether the signature is the app's key's, of exactly the file.
    pub(crate) fn matches(&self, pair: &Signed) -> bool {
        self.key.verify(&pair.file, &pair.signature).is_ok()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Live,
    Staged,
    Legacy,
}

/// The feed published as `name`, and its signature, once they match: the newer of the one apps read and the one
/// under `staging/`. `None` only when nothing has been published.
pub(crate) fn published(store: &dyn Store, run: &Run, name: &str) -> anyhow::Result<Option<(Signed, Source)>> {
    let (mut found, mut newest) = (false, None);
    for (at, pair) in Signed::candidates(store, name)? {
        let Some(pair) = pair else { continue };
        // The first release can stop halfway through staging, before there is any live feed to fall back to.
        if !found && at != name && (pair.file.is_empty() || pair.signature.is_empty()) {
            continue;
        }
        found = true;
        if !run.matches(&pair) {
            eprintln!("{at} and its signature don't match, or one is missing");
            continue;
        }
        let assets = assets_of(&pair.file)?;
        let full = newest_full(&assets)?.context("signed channel has no full package")?;
        let version = version_of(full)?;
        let release = order_of(full)?;
        let plan = run.plan(version);
        super::channel::check_target(&plan, &pair.file)?;
        // The first pair is the feed apps read, which wins a tie.
        if newest.as_ref().is_none_or(|(kept, _)| release > *kept) {
            let source = if at == name { Source::Live } else { Source::Staged };
            newest = Some((release, (pair, source)));
        }
    }
    anyhow::ensure!(
        newest.is_some() || !found,
        "no published feed matches its signature, so nothing in the bucket can be trusted"
    );
    Ok(newest.map(|(_, pair)| pair))
}
