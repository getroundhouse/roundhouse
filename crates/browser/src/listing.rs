use std::time::Duration;

use fetching::{FetchError, Fetcher};
use serde::Deserialize;

use crate::{Platform, Version};

/// Google's listing of the newest build of each channel of Chrome for Testing that passed its checks.
pub const GOOGLES_LISTING: &str =
    "https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json";

/// Long enough for a slow connection, and short enough that a listing that doesn't answer fails the look soon.
const LISTING_TIMEOUT: Duration = Duration::from_secs(30);
/// Far more than the listing, which is about 10 KB, so a broken host can't fill memory.
const LISTING_LIMIT_BYTES: u64 = 1024 * 1024;

/// The Stable channel's build for one platform, as the listing gives it: a version and an address, and nothing to check
/// the download against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub version: Version,
    pub url: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ListingError {
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("the listing of Chrome for Testing isn't one this hub can read: {0}")]
    Unreadable(#[from] serde_json::Error),
    #[error(transparent)]
    Version(#[from] crate::version::NotAVersion),
    #[error("the listing of Chrome for Testing has no Stable build for {0}")]
    NoBuild(&'static str),
    /// A listing read over HTTPS names an address that isn't, so the download would have nothing to trust.
    #[error("the listing of Chrome for Testing names {0}, which isn't HTTPS")]
    NotHttps(String),
}

#[derive(Deserialize)]
struct Listing {
    channels: Channels,
}

#[derive(Deserialize)]
struct Channels {
    #[serde(rename = "Stable")]
    stable: Channel,
}

#[derive(Deserialize)]
struct Channel {
    version: String,
    downloads: Downloads,
}

#[derive(Deserialize)]
struct Downloads {
    chrome: Vec<Download>,
}

#[derive(Deserialize)]
struct Download {
    platform: String,
    url: String,
}

/// Reads the listing at `url` for the Stable build for `platform`.
pub(crate) fn stable(url: &str, platform: Platform) -> Result<Offered, ListingError> {
    let listing = Fetcher::new(LISTING_TIMEOUT).bytes(url, LISTING_LIMIT_BYTES)?;
    as_secure_as(url, stable_in(&listing, platform)?)
}

/// What a listing read over HTTPS names has to be HTTPS too. A test's listing, served over plain HTTP, can name a
/// download that is.
fn as_secure_as(listing_url: &str, offered: Offered) -> Result<Offered, ListingError> {
    if listing_url.starts_with("https://") && !offered.url.starts_with("https://") {
        return Err(ListingError::NotHttps(offered.url));
    }
    Ok(offered)
}

fn stable_in(listing: &[u8], platform: Platform) -> Result<Offered, ListingError> {
    let Listing { channels: Channels { stable } } = serde_json::from_slice(listing)?;
    let download = stable.downloads.chrome.into_iter().find(|download| download.platform == platform.listed_as());
    let download = download.ok_or(ListingError::NoBuild(platform.listed_as()))?;
    Ok(Offered { version: stable.version.parse()?, url: download.url })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Google's listing has it, with only one other channel and the builds of one platform's other programs.
    const LISTING: &str = r#"{
      "timestamp": "2026-12-07T21:11:45.601Z",
      "channels": {
        "Stable": {
          "channel": "Stable",
          "version": "158.0.8127.107",
          "revision": "1727472",
          "downloads": {
            "chrome": [
              {"platform": "linux64", "url": "https://example.com/158/linux64/chrome-linux64.zip"},
              {"platform": "mac-arm64", "url": "https://example.com/158/mac-arm64/chrome-mac-arm64.zip"}
            ],
            "chromedriver": [
              {"platform": "win64", "url": "https://example.com/158/win64/chromedriver-win64.zip"}
            ]
          }
        },
        "Beta": {
          "channel": "Beta",
          "version": "159.0.8200.10",
          "revision": "1740000",
          "downloads": {"chrome": [{"platform": "win64", "url": "https://example.com/159/win64/chrome-win64.zip"}]}
        }
      }
    }"#;

    #[test]
    fn the_stable_build_for_the_platform_is_read_from_the_listing() {
        let offered = stable_in(LISTING.as_bytes(), Platform::MacArm64).unwrap();

        assert_eq!(offered.version, "158.0.8127.107".parse().unwrap());
        assert_eq!(offered.url, "https://example.com/158/mac-arm64/chrome-mac-arm64.zip");
    }

    #[test]
    fn a_platform_with_no_stable_build_is_refused_though_another_channel_or_program_has_one() {
        let offered = stable_in(LISTING.as_bytes(), Platform::Win64);

        assert!(matches!(offered, Err(ListingError::NoBuild("win64"))), "{offered:?}");
    }

    #[test]
    fn a_listing_read_over_https_has_to_name_an_https_download() {
        let offered = |url: &str| Offered { version: "158.0.8127.107".parse().unwrap(), url: url.to_string() };

        let plain = as_secure_as("https://example.com/listing.json", offered("http://example.com/chrome.zip"));
        let secure = as_secure_as("https://example.com/listing.json", offered("https://example.com/chrome.zip"));
        let test = as_secure_as("http://127.0.0.1:1/listing.json", offered("http://127.0.0.1:1/chrome.zip"));

        assert!(matches!(plain, Err(ListingError::NotHttps(_))), "{plain:?}");
        assert!(secure.is_ok() && test.is_ok());
    }

    #[test]
    fn a_listing_without_a_stable_channel_is_unreadable() {
        let offered = stable_in(br#"{"channels": {"Beta": {}}}"#, Platform::Linux64);

        assert!(matches!(offered, Err(ListingError::Unreadable(_))), "{offered:?}");
    }
}
