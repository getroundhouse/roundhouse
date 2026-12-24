//! Trusts the update feed only once its signature matches the feed's key, as the app does.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fetching::{CheckError, Expected, FetchError, Fetched, Fetcher, FolderLock};
use protocol::client::updates::Channel;
use update_feed::{Archive, BadChecksum, Document, Feed, Unsigned, UpdateFeedKey};

use crate::published_workers::ReleasedHubs;

/// Long enough for a slow connection, short enough that a stalled one doesn't hold up the next read, as in the app.
const FEED_TIMEOUT: Duration = Duration::from_secs(30);
/// Far more than a feed of the releases the workflow keeps, so a broken host can't fill memory, as in the app.
const FEED_LIMIT_BYTES: u64 = 1024 * 1024;

/// How long a download of an archive can go without a byte before it fails. It has no limit as a whole, since that
/// depends on the connection, as the app's download of its package has none.
const ARCHIVE_STALLED: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub struct UpdateFeed {
    pub sources: update_feed::Sources,
    pub key: UpdateFeedKey,
    /// Which platform's feed, as `tools/publish` names it.
    pub target: &'static str,
}

impl UpdateFeed {
    pub(crate) fn channel(saved: Channel) -> Option<update_feed::Channel> {
        match saved {
            Channel::Edge => Some(update_feed::Channel::Edge),
            Channel::Stable => Some(update_feed::Channel::Stable),
            Channel::Unknown => None,
        }
    }

    /// `None` where no hub is published, as on Windows.
    pub fn published() -> Option<Self> {
        let target = update_feed::HUB_CHANNEL?;
        Some(Self { sources: update_feed::Sources::published(), key: update_feed::KEY, target })
    }

    /// Keeps explicit checks on an in-memory hub off the public update feed.
    #[cfg(any(test, feature = "testing"))]
    pub fn unserved() -> Self {
        Self {
            sources: update_feed::Sources::new("http://127.0.0.1:9"),
            key: update_feed::UpdateFeedKey([0; 32]),
            target: "macos-arm64",
        }
    }

    pub(super) fn hubs(&self) -> ReleasedHubs {
        ReleasedHubs { sources: self.sources.clone(), key: self.key }
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ReadError {
    #[error("This hub doesn't recognize its saved update channel")]
    UnknownChannel,
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error(transparent)]
    Unsigned(#[from] Unsigned),
    #[error("the update feed isn't one this hub can read: {0}")]
    Unreadable(#[from] serde_json::Error),
}

/// The release workflow uploads the feed and its signature one after the other, so a read can land between them, and
/// one whose signature doesn't match is read again after `retry_after`.
#[expect(clippy::disallowed_methods, reason = "the pause before a feed whose signature didn't match is read again")]
pub(super) fn read(feed: &UpdateFeed, channel: Channel, retry_after: Duration) -> Result<Feed, ReadError> {
    let fetcher = Fetcher::new(FEED_TIMEOUT);
    let channel = UpdateFeed::channel(channel).ok_or(ReadError::UnknownChannel)?;
    let url = feed.sources.target(feed.target).app_on(channel);
    let mut document = Document::read(&fetcher, &url, FEED_LIMIT_BYTES)?;
    if feed.key.verify(&document.bytes, &document.signature).is_err() {
        std::thread::sleep(retry_after);
        document = Document::read(&fetcher, &url, FEED_LIMIT_BYTES)?;
        feed.key.verify(&document.bytes, &document.signature)?;
    }
    Ok(serde_json::from_slice(&document.bytes)?)
}

#[derive(Clone)]
pub(super) struct Download {
    pub url: String,
    pub archive: Archive,
}

#[derive(Debug, thiserror::Error)]
pub(super) enum FetchArchiveError {
    #[error(transparent)]
    Checksum(#[from] BadChecksum),
    #[error("the update feed names the archive {0}, which isn't a file's name")]
    BadName(String),
    #[error("couldn't take the folder downloads go in: {0}")]
    Folder(std::io::Error),
    #[error(transparent)]
    Fetch(#[from] CheckError),
    #[error("the download stopped before it finished")]
    Stopped,
}

/// Fetches the archive into `downloads`, and gives its path only once it's the size and has the SHA-256 the feed's
/// signature covers.
pub(super) fn fetch_archive(download: &Download, downloads: &Path) -> Result<PathBuf, FetchArchiveError> {
    let archive = &download.archive;
    let name = Path::new(&archive.file_name);
    if name.file_name() != Some(name.as_os_str()) {
        return Err(FetchArchiveError::BadName(archive.file_name.clone()));
    }
    let expected = Expected { size_bytes: archive.size, sha256: archive.sha256_bytes()? };
    let lock = FolderLock::take(downloads).map_err(FetchArchiveError::Folder)?;
    let fetcher = Fetcher::for_big_files(ARCHIVE_STALLED);
    match fetcher.checked_file(&lock, &download.url, name, &expected, &mut |_| ControlFlow::Continue(()))? {
        Fetched::Done => Ok(lock.dir().join(name)),
        // Nothing here says to stop.
        Fetched::Stopped => Err(FetchArchiveError::Stopped),
    }
}
