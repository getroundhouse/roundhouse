//! The record a release publishes beside its hub's archive, which `record` in `tools/package/publish.py` writes and the
//! release workflow signs as it signs the feed. The feed stops listing a release long before the last hub on it has
//! gone, and the record is what a hub reads of its own release's archives from then on.

use serde::Deserialize;

use crate::{HubArchive, Unsigned, UpdateFeedKey};

/// The channel that publishes the hub whose daemon is the worker for machines of `target`, as
/// `tools/package/publish.py` names it. Only Linux's, since only a Linux hub's archive holds the worker at its top.
pub fn hub_channel_for(target: &str) -> Option<&'static str> {
    match target {
        "x86_64-unknown-linux-gnu" => Some("linux-amd64"),
        "aarch64-unknown-linux-gnu" => Some("linux-arm64"),
        _ => None,
    }
}

/// Which archive a record is of: the hub of one release, on one channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubRecord<'a> {
    pub version: &'a str,
    pub channel: &'a str,
}

#[derive(Debug, thiserror::Error)]
pub enum BadRecord {
    #[error("its signature doesn't match it, so it may not come from Roundhouse's release workflow")]
    Unsigned(#[from] Unsigned),
    #[error("it isn't a record this build can read: {0}")]
    Unreadable(#[from] serde_json::Error),
    #[error("it's the record of release {0}")]
    AnotherRelease(String),
    #[error("it's the record of the archive {0}")]
    AnotherArchive(String),
}

#[derive(Deserialize)]
struct Said {
    #[serde(rename = "Version")]
    version: String,
    #[serde(flatten)]
    archive: HubArchive,
}

impl HubRecord<'_> {
    /// Beside the feed.
    pub fn name(&self) -> String {
        format!("{}.json", self.stem())
    }

    /// Of the archive it's of, beside the feed.
    pub fn archive_name(&self) -> String {
        format!("{}.tar.gz", self.stem())
    }

    fn stem(&self) -> String {
        format!("Roundhouse-{}-{}-hub", self.version, self.channel)
    }

    /// What `record` says of the archive, once `signature` is `key`'s of exactly `record`, and it's the record of this
    /// release's archive. A record is signed apart from the name it's published under, so only what it says tells one
    /// release's from another's.
    pub fn read(&self, record: &[u8], signature: &[u8], key: &UpdateFeedKey) -> Result<HubArchive, BadRecord> {
        key.verify(record, signature)?;
        let Said { version, archive } = serde_json::from_slice(record)?;
        if version != self.version {
            return Err(BadRecord::AnotherRelease(version));
        }
        if archive.file_name != self.archive_name() {
            return Err(BadRecord::AnotherArchive(archive.file_name));
        }
        Ok(archive)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::fixture;

    const OF: HubRecord<'static> = HubRecord { version: "0.1.1", channel: "macos-arm64" };

    /// The record `tools/package/publish.py` writes of the fixture feed's release, signed as the release workflow signs
    /// one. `tools/package/test_publish.py` checks it's what the script writes, so the two agree on its name and form.
    fn published() -> (Vec<u8>, Vec<u8>) {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixture");
        let read = |name: String| std::fs::read(fixture.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        (read(OF.name()), read(format!("{}.sig", OF.name())))
    }

    #[test]
    fn a_record_the_release_workflow_signed_says_what_the_feed_says_of_the_archive() {
        let (record, signature) = published();

        let archive = OF.read(&record, &signature, &fixture::KEY).unwrap();

        let feed: crate::Feed = serde_json::from_slice(fixture::FEED).unwrap();
        assert_eq!(Some(&archive), feed.releases().find(|release| release.version == OF.version).unwrap().hub);
        assert_eq!(archive.file_name, OF.archive_name());
    }

    #[test]
    fn a_record_is_refused_unless_its_signed_and_of_this_release_s_archive() {
        let (record, signature) = published();
        let changed = String::from_utf8(record.clone()).unwrap().replace("512", "513");
        let later = HubRecord { version: "0.1.2", ..OF };
        let linux = HubRecord { channel: "linux-arm64", ..OF };

        assert!(matches!(OF.read(changed.as_bytes(), &signature, &fixture::KEY), Err(BadRecord::Unsigned(_))));
        assert!(matches!(OF.read(&record, &signature, &crate::KEY), Err(BadRecord::Unsigned(_))));
        assert!(
            matches!(later.read(&record, &signature, &fixture::KEY), Err(BadRecord::AnotherRelease(v)) if v == "0.1.1")
        );
        assert!(matches!(linux.read(&record, &signature, &fixture::KEY), Err(BadRecord::AnotherArchive(_))));
    }

    #[test]
    fn only_a_linux_target_has_a_channel_that_publishes_its_worker() {
        assert_eq!(hub_channel_for("x86_64-unknown-linux-gnu"), Some("linux-amd64"));
        assert_eq!(hub_channel_for("aarch64-unknown-linux-gnu"), Some("linux-arm64"));
        assert_eq!(hub_channel_for("aarch64-apple-darwin"), None);
        assert_eq!(hub_channel_for("a target of a later build"), None);
    }
}
