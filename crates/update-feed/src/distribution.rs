//! The bridge ships from the flat bucket. Each target and provider list can start publishing
//! independently. Once a document exists, its signature and downloads must come from the same layout.

use fetching::{FetchError, Fetcher};

use crate::{HubRecord, Providers, URL, is_release, names_a_file};

pub const RELEASES_URL: &str = "https://releases.getroundhouse.dev";
const SIGNATURE_BYTES: u64 = 64;

#[derive(Clone, Debug)]
pub struct Sources {
    pub legacy: String,
    pub current: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Layout {
    Flat(String),
    Versioned { base: String, target: String },
}

pub struct Document {
    pub url: String,
    pub bytes: Vec<u8>,
    pub signature: Vec<u8>,
    pub layout: Layout,
}

#[derive(Debug, thiserror::Error)]
#[error("unexpected release file {0}")]
pub struct UnexpectedFile(pub String);

impl Sources {
    pub fn published() -> Self {
        // Overridden feeds, including local test builds, must never contact production.
        let current = option_env!("ROUNDHOUSE_UPDATE_URL").is_none().then(|| RELEASES_URL.to_owned());
        Self { current, ..Self::flat(URL) }
    }

    pub fn flat(base: &str) -> Self {
        Self { legacy: base.trim_end_matches('/').to_owned(), current: None }
    }

    pub fn app(&self, fetcher: &Fetcher, target: &str, limit: u64) -> Result<Document, FetchError> {
        self.read(
            fetcher,
            target,
            limit,
            &format!("channels/current/{target}.json"),
            &format!("releases.{target}.json"),
        )
    }

    pub fn providers(&self, fetcher: &Fetcher, target: &str, limit: u64) -> Result<Document, FetchError> {
        self.read(
            fetcher,
            target,
            limit,
            &format!("channels/current/providers/{target}.json"),
            &Providers::name(target),
        )
    }

    pub fn record(&self, fetcher: &Fetcher, record: HubRecord<'_>, limit: u64) -> Result<Document, FetchError> {
        let path = format!("builds/{}/{}/hub.json", record.version, record.channel);
        self.read(fetcher, record.channel, limit, &path, &record.name())
    }

    fn read(
        &self,
        fetcher: &Fetcher,
        target: &str,
        limit: u64,
        current: &str,
        legacy: &str,
    ) -> Result<Document, FetchError> {
        if let Some(base) = &self.current {
            let url = format!("{base}/{current}");
            match fetcher.bytes(&url, limit) {
                Ok(bytes) => {
                    let layout = Layout::Versioned { base: base.clone(), target: target.to_owned() };
                    return Document::with_signature(fetcher, url, bytes, layout);
                }
                // Private B2 origins can answer 403 for an absent object before the first publication.
                Err(FetchError::Status { status: 403 | 404, .. }) => {}
                Err(error) => return Err(error),
            }
        }
        let url = format!("{}/{legacy}", self.legacy);
        let bytes = fetcher.bytes(&url, limit)?;
        Document::with_signature(fetcher, url, bytes, Layout::Flat(self.legacy.clone()))
    }
}

impl Document {
    /// A publication can change between reading the body and its signature. Retry at the same URL,
    /// even if the second read returns a status that would usually select the flat feed.
    pub fn retry(self, fetcher: &Fetcher, limit: u64) -> Result<Self, FetchError> {
        let bytes = fetcher.bytes(&self.url, limit)?;
        Self::with_signature(fetcher, self.url, bytes, self.layout)
    }

    fn with_signature(fetcher: &Fetcher, url: String, bytes: Vec<u8>, layout: Layout) -> Result<Self, FetchError> {
        let signature = fetcher.bytes(&format!("{url}.sig"), SIGNATURE_BYTES)?;
        Ok(Self { url, bytes, signature, layout })
    }
}

impl Layout {
    /// Velopack needs its original basename locally. Only the HTTP path changes.
    pub fn package(&self, version: &str, kind: &str, file: &str) -> Result<String, UnexpectedFile> {
        match self {
            Self::Flat(base) => Ok(format!("{base}/{file}")),
            Self::Versioned { base, target } => {
                let kind = kind.to_ascii_lowercase();
                if !is_release(version)
                    || !matches!(kind.as_str(), "full" | "delta")
                    || file != format!("Roundhouse-{version}-{target}-{kind}.nupkg")
                {
                    return Err(UnexpectedFile(file.into()));
                }
                Ok(format!("{base}/builds/{version}/{target}/{kind}.nupkg"))
            }
        }
    }

    pub fn hub(&self, version: &str, file: &str) -> Result<String, UnexpectedFile> {
        match self {
            Self::Flat(base) => Ok(format!("{base}/{file}")),
            Self::Versioned { base, target } => {
                let record = HubRecord { version, channel: target };
                if !is_release(version) || file != record.archive_name() {
                    return Err(UnexpectedFile(file.into()));
                }
                Ok(format!("{base}/builds/{version}/{target}/hub.tar.gz"))
            }
        }
    }

    /// The record has already checked the version, target and archive name.
    pub fn worker(&self, version: &str, file: &str) -> String {
        match self {
            Self::Flat(base) => format!("{base}/{file}"),
            Self::Versioned { base, target } => format!("{base}/builds/{version}/{target}/worker.tar.gz"),
        }
    }

    pub fn provider(&self, name: &str, version: &str, file: &str) -> Result<String, UnexpectedFile> {
        match self {
            Self::Flat(base) => Ok(format!("{base}/{file}")),
            Self::Versioned { base, target } => {
                if !names_a_file(name)
                    || !is_release(version)
                    || file != format!("Roundhouse-{version}-{target}-provider-{name}.tar.gz")
                {
                    return Err(UnexpectedFile(file.into()));
                }
                Ok(format!("{base}/providers/{name}/{version}/{target}/provider.tar.gz"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_feed_can_still_list_a_required_upgrade_under_an_older_channel_name() {
        let layout = Layout::Flat("https://example.org".into());
        let name = "Roundhouse-0.1.7-osx-full.nupkg";
        assert_eq!(layout.package("0.1.7", "Full", name).unwrap(), format!("https://example.org/{name}"));
    }

    #[test]
    fn each_target_keeps_velopack_names_for_both_kinds_of_update() {
        for target in ["macos-arm64", "linux-amd64", "linux-arm64", "win-amd64", "win-arm64"] {
            let layout = Layout::Versioned { base: RELEASES_URL.into(), target: target.into() };
            for (kind, suffix) in [("Full", "full"), ("Delta", "delta")] {
                let name = format!("Roundhouse-0.1.7-{target}-{suffix}.nupkg");
                let url = layout.package("0.1.7", kind, &name).unwrap();
                assert_eq!(url, format!("{RELEASES_URL}/builds/0.1.7/{target}/{suffix}.nupkg"));
            }
        }
    }

    #[test]
    fn another_build_or_an_arbitrary_path_cannot_select_a_versioned_file() {
        let layout = Layout::Versioned { base: RELEASES_URL.into(), target: "linux-arm64".into() };
        let name = "Roundhouse-0.1.7-linux-amd64-full.nupkg";
        assert!(layout.package("0.1.7", "Full", name).is_err());
        assert!(layout.package("../0.1.7", "Full", "Roundhouse-../0.1.7-linux-arm64-full.nupkg").is_err());
        assert!(layout.package("0.1.7", "Other", "Roundhouse-0.1.7-linux-arm64-other.nupkg").is_err());
        assert!(layout.hub("0.1.7", "Roundhouse-0.1.8-linux-arm64-hub.tar.gz").is_err());
        assert!(layout.provider("vm", "0.1.7", "Roundhouse-0.1.7-linux-arm64-provider-other.tar.gz").is_err());
    }
}
