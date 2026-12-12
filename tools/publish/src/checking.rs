//! Checks what was published where hubs read it, which can be a host with a cache in front of the bucket.

use std::time::Duration;

use anyhow::Context as _;
use fetching::Fetcher;

use crate::providers::described;
use crate::work::Work;

/// How many times a host gets to serve the list this run uploaded, since one with a cache can take a while to.
pub(crate) const TRIES: u32 = 6;
/// How long between them, so a host gets a minute in all.
pub(crate) const BETWEEN: Duration = Duration::from_secs(10);

/// Far past any list, which has a line for each provider and each version of the provider protocol.
const LIST_LIMIT_BYTES: u64 = 1024 * 1024;

/// How long a request for the list or its signature gets, and how long an archive's download may stall.
const ANSWERED_WITHIN: Duration = Duration::from_secs(30);

/// Checks that `url` serves the list this run signed, and `version`'s providers as the list describes them, and
/// returns a line for each provider listed.
pub(crate) fn check(
    url: &str,
    work: &Work,
    version: &str,
    tries: u32,
    between: Duration,
) -> anyhow::Result<Vec<String>> {
    let (pair, providers) = work.signed()?;
    let (url, name) = (url.trim_end_matches('/'), work.list_name());
    let small = Fetcher::new(ANSWERED_WITHIN);
    let served = |name: &str| small.bytes(&format!("{url}/{name}"), LIST_LIMIT_BYTES).ok();
    let mut attempt = 1;
    while served(&name).as_ref() != Some(&pair.list) || served(&format!("{name}.sig")).as_ref() != Some(&pair.signature)
    {
        anyhow::ensure!(attempt < tries, "{url} doesn't serve the list of providers this run published");
        attempt += 1;
        pause(between);
    }
    let big = Fetcher::for_big_files(ANSWERED_WITHIN);
    for provider in providers.listed.iter().filter(|provider| provider.version == version) {
        let archive = &provider.archive;
        let at = format!("{url}/{}", archive.file_name);
        let held = big.bytes(&at, archive.size).with_context(|| format!("{at} isn't served"))?;
        anyhow::ensure!(described(&archive.file_name, &held)? == *archive, "{at} isn't the archive the list describes");
    }
    let line = |provider: &update_feed::PublishedProvider| {
        let archive = &provider.archive;
        format!("{} {} {} {}", provider.version, provider.name, archive.file_name, archive.size)
    };
    Ok(providers.listed.iter().map(line).collect())
}

#[expect(clippy::disallowed_methods, reason = "a host's cache gets this long to serve what was just uploaded")]
fn pause(between: Duration) {
    std::thread::sleep(between);
}
