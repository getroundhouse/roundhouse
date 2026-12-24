//! Checks what was published where apps and hubs read it, which can be a host with a cache in front of the bucket.

use std::time::Duration;

use anyhow::Context as _;
use fetching::Fetcher;

use crate::providers::described;
use crate::signed::read_pair;
use crate::work::Work;

/// How many times a host gets to serve what this run uploaded, since one with a cache can take a while to.
pub(crate) const TRIES: u32 = 6;
/// How long between them, so a host gets a minute in all.
pub(crate) const BETWEEN: Duration = Duration::from_secs(10);

/// Far past any list, which has a line for each provider and each version of the provider protocol, and any feed,
/// which lists a few dozen packages.
const LIST_LIMIT_BYTES: u64 = 1024 * 1024;

/// How long a request for a list, a feed or a signature gets, and how long an archive's download may stall.
const ANSWERED_WITHIN: Duration = Duration::from_secs(30);

/// Where apps and hubs read what's published, and how long it gets to serve what a run just uploaded.
pub(crate) struct Host<'a> {
    /// With no slash at its end.
    pub(crate) url: &'a str,
    small: Fetcher,
    tries: u32,
    between: Duration,
}

impl<'a> Host<'a> {
    pub(crate) fn new(url: &'a str, tries: u32, between: Duration) -> Self {
        Self { url: url.trim_end_matches('/'), small: Fetcher::new(ANSWERED_WITHIN), tries, between }
    }

    /// Waits until the host serves `file` as `name`, with `signature` beside it, and refuses once its tries are up.
    /// `what` says what it is, such as `feed`.
    pub(crate) fn serves(&self, name: &str, file: &[u8], signature: &[u8], what: &str) -> anyhow::Result<()> {
        let served = |name: &str| self.small.bytes(&format!("{}/{name}", self.url), LIST_LIMIT_BYTES).ok();
        let mut attempt = 1;
        while served(name).as_deref() != Some(file) || served(&format!("{name}.sig")).as_deref() != Some(signature) {
            anyhow::ensure!(attempt < self.tries, "{} doesn't serve the {what} this run published", self.url);
            attempt += 1;
            pause(self.between);
        }
        Ok(())
    }

    /// How long the host says the file called `name` is, without sending it. `None` where it doesn't serve one, or
    /// says no length.
    pub(crate) fn size(&self, name: &str) -> Option<u64> {
        self.small.size(&format!("{}/{name}", self.url)).ok().flatten()
    }
}

/// A retry may find the same list already published. Empty output means a newer build superseded this one.
pub(crate) fn check(
    url: &str,
    work: &Work,
    version: &str,
    tries: u32,
    between: Duration,
) -> anyhow::Result<Vec<String>> {
    let (pair, providers) = if work.to_publish().try_exists()? {
        work.signed()?
    } else {
        let pair = read_pair(&work.base(), &work.current())?.context("no provider list to verify")?;
        (pair, work.published()?)
    };
    if !providers.listed.iter().any(|provider| provider.version == version) {
        return Ok(Vec::new());
    }
    let host = Host::new(url, tries, between);
    host.serves(&work.current(), &pair.file, &pair.signature, "list of providers")?;
    for name in crate::provider_channels::names(&providers) {
        let path = update_feed::ProviderChannels::path(name, work.target());
        let signed = if let Some(record) = crate::provider_channels::edge(work, &providers, name)? {
            crate::provider_channels::checked_pair(work, &record)?
        } else if let Some(current) = read_pair(&work.base(), &path)? {
            current
        } else {
            // Stable promotion creates the first channel record.
            continue;
        };
        host.serves(&path, &signed.file, &signed.signature, "provider channels")?;
    }
    for provider in providers.listed.iter().filter(|provider| provider.version == version) {
        check_archive(&host, work, provider)?;
    }
    let line = |provider: &update_feed::PublishedProvider| {
        let archive = &provider.archive;
        format!("{} {} {} {}", provider.version, provider.name, archive.file_name, archive.size)
    };
    Ok(providers.listed.iter().map(line).collect())
}

pub(crate) fn check_archive(
    host: &Host<'_>,
    work: &Work,
    provider: &update_feed::PublishedProvider,
) -> anyhow::Result<()> {
    let archive = &provider.archive;
    let at = format!("{}/{}", host.url, work.archive_key(provider)?);
    let held = Fetcher::for_big_files(ANSWERED_WITHIN)
        .bytes(&at, archive.size)
        .with_context(|| format!("{at} isn't served"))?;
    anyhow::ensure!(described(&archive.file_name, &held)? == *archive, "{at} isn't the archive the list describes");
    Ok(())
}

#[expect(clippy::disallowed_methods, reason = "a host's cache gets this long to serve what was just uploaded")]
fn pause(between: Duration) {
    std::thread::sleep(between);
}
