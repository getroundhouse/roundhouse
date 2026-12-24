use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::Duration;

use fetching::Fetcher;
use parking_lot::Mutex;
use tokio::sync::mpsc;
use update_feed::{Channel, Document, Feed, Sources, UnexpectedFile, Unsigned, UpdateFeedKey};
use velopack::bundle::Manifest;
use velopack::sources::UpdateSource;
use velopack::{VelopackAsset, VelopackAssetFeed};

use super::super::{Download, Report};
use super::{ToKeep, only_taking_over};

/// Long enough for a slow connection, short enough that a stalled one doesn't hold up the next check.
const FEED_TIMEOUT: Duration = Duration::from_secs(30);
/// A full package is about 20 MB.
const PACKAGE_TIMEOUT: Duration = Duration::from_mins(15);
/// Far more than a feed of the releases the workflow keeps, so a broken host can't fill memory.
pub(super) const FEED_LIMIT_BYTES: u64 = 1024 * 1024;
/// The release workflow uploads the feed and its signature one after the other, so a check can land between them.
const RETRY_AFTER: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub(crate) enum SourceError {
    #[error(transparent)]
    Fetch(#[from] fetching::FetchError),
    #[error(transparent)]
    Unexpected(#[from] UnexpectedFile),
    #[error(transparent)]
    Unsigned(#[from] Unsigned),
    #[error("the update feed isn't one this app can read: {0}")]
    Unreadable(#[from] serde_json::Error),
}

/// Velopack only passes on its own error type, so this goes in its `Io` variant, whole, for `problem` to find.
impl From<SourceError> for velopack::Error {
    fn from(error: SourceError) -> Self {
        velopack::Error::Io(io::Error::other(error))
    }
}

pub(crate) fn verified(feed: &[u8], signature: &[u8], key: &UpdateFeedKey) -> Result<VelopackAssetFeed, SourceError> {
    key.verify(feed, signature)?;
    Ok(serde_json::from_slice(feed)?)
}

/// Neither the feed nor the packages follow a redirect, so they come from where the app was built to look. The feed it
/// gives Velopack leaves out each release an update from this app's can't take, as `keeping` says.
pub(crate) struct SignedSource {
    sources: Sources,
    channel: Channel,
    // Velopack keeps basenames locally and asks for the bytes later, after choosing an update.
    downloads: Mutex<HashMap<String, String>>,
    key: UpdateFeedKey,
    keeping: ToKeep,
    feeds: Fetcher,
    packages: Fetcher,
    retry_after: Duration,
    reports: mpsc::Sender<Report>,
}

impl SignedSource {
    pub(crate) fn new(
        sources: Sources,
        channel: Channel,
        key: UpdateFeedKey,
        keeping: ToKeep,
        reports: mpsc::Sender<Report>,
    ) -> Self {
        Self::waiting(sources, channel, key, keeping, RETRY_AFTER, reports)
    }

    pub(crate) fn waiting(
        sources: Sources,
        channel: Channel,
        key: UpdateFeedKey,
        keeping: ToKeep,
        retry_after: Duration,
        reports: mpsc::Sender<Report>,
    ) -> Self {
        let (feeds, packages) = (Fetcher::new(FEED_TIMEOUT), Fetcher::new(PACKAGE_TIMEOUT));
        Self { sources, channel, downloads: Mutex::default(), key, keeping, feeds, packages, retry_after, reports }
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the pause before a feed whose signature didn't match is read again, as one being published can be"
    )]
    fn signed_feed(&self, target: &str, version: &str) -> Result<VelopackAssetFeed, SourceError> {
        let layout = self.sources.target(target);
        let url = layout.app_on(self.channel);
        let mut document = Document::read(&self.feeds, &url, FEED_LIMIT_BYTES)?;
        let releases = match verified(&document.bytes, &document.signature, &self.key) {
            Err(SourceError::Unsigned(_)) => {
                std::thread::sleep(self.retry_after);
                document = Document::read(&self.feeds, &url, FEED_LIMIT_BYTES)?;
                verified(&document.bytes, &document.signature, &self.key)?
            }
            read => read?,
        };
        let feed = serde_json::from_slice::<Feed>(&document.bytes)?;
        let keeping = self.keeping.now();
        let releases = only_taking_over(releases, &feed, keeping.running(version));
        let mut urls = HashMap::new();
        for asset in &releases.Assets {
            let url = layout.package(&asset.Version, &asset.Type, &asset.FileName)?;
            urls.insert(asset.FileName.clone(), url);
        }
        if self.channel == Channel::Stable && feed.ahead(version) {
            let _ = self.reports.blocking_send(Report::AheadOfStable);
        }
        *self.downloads.lock() = urls;
        Ok(releases)
    }

    fn download(&self, asset: &VelopackAsset, path: &Path) -> Result<(), SourceError> {
        // Velopack skips this call when it already has the package. Only an actual transfer takes the build line.
        let mut last = None;
        let mut progress = |bytes| {
            let step = Download::received(bytes, asset.Size);
            if last != Some(step) {
                last = Some(step);
                // A slow window can skip percentages. Verification and completion stay in order.
                let _ = self.reports.try_send(Report::Download(step));
            }
        };
        progress(0);
        let url = self
            .downloads
            .lock()
            .get(&asset.FileName)
            .cloned()
            .ok_or_else(|| UnexpectedFile(asset.FileName.clone()))?;
        self.packages.to_file(&url, path, asset.Size, progress)?;
        let _ = self.reports.blocking_send(Report::Download(Download::Verifying));
        Ok(())
    }
}

impl UpdateSource for SignedSource {
    fn get_release_feed(&self, channel: &str, app: &Manifest, _: &str) -> Result<VelopackAssetFeed, velopack::Error> {
        Ok(self.signed_feed(channel, &app.version.to_string())?)
    }

    /// Velopack checks the package's checksum once this returns.
    fn download_release_entry(
        &self,
        asset: &VelopackAsset,
        local_file: &Path,
        _: Option<Sender<i16>>,
    ) -> Result<(), velopack::Error> {
        let downloaded = self.download(asset, local_file);
        if downloaded.is_err() {
            // Velopack would otherwise leave it until the next download that works.
            let _ = std::fs::remove_file(local_file);
        }
        Ok(downloaded?)
    }
}
