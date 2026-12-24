use fetching::{FetchError, Fetcher};

use crate::{HubRecord, Providers, URL, is_release, names_a_file};

pub const RELEASES_URL: &str = include_str!("../update-feed.url").trim_ascii();
const SIGNATURE_BYTES: u64 = 64;

#[derive(Clone, Debug)]
pub struct Sources {
    base: String,
}

pub struct Layout<'a> {
    base: &'a str,
    target: &'a str,
}

pub struct Document {
    pub bytes: Vec<u8>,
    pub signature: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
#[error("unexpected release file {0}")]
pub struct UnexpectedFile(pub String);

impl Sources {
    pub fn published() -> Self {
        Self::new(URL)
    }

    pub fn new(base: &str) -> Self {
        Self { base: base.trim_end_matches('/').to_owned() }
    }

    pub fn target<'a>(&'a self, target: &'a str) -> Layout<'a> {
        Layout { base: &self.base, target }
    }
}

impl Document {
    pub fn read(fetcher: &Fetcher, url: &str, limit: u64) -> Result<Self, FetchError> {
        let bytes = fetcher.bytes(url, limit)?;
        let signature = fetcher.bytes(&format!("{url}.sig"), SIGNATURE_BYTES)?;
        Ok(Self { bytes, signature })
    }
}

/// Publishers use the same object keys as the clients that resolve signed basenames.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Edge,
    #[default]
    Stable,
}

impl Channel {
    pub const ALL: [Self; 2] = [Self::Edge, Self::Stable];

    pub fn name(self) -> &'static str {
        match self {
            Self::Edge => "edge",
            Self::Stable => "stable",
        }
    }

    pub fn selection(self, target: &str) -> String {
        self.download(&format!("{target}.json"))
    }

    pub fn download(self, file: &str) -> String {
        format!("channels/{}/{file}", self.name())
    }
}

pub fn build_key(target: &str, version: &str, file: &str) -> String {
    format!("builds/{version}/{target}/{file}")
}

pub fn provider_key(target: &str, version: &str, name: &str) -> String {
    format!("providers/{name}/{version}/{target}/provider.tar.gz")
}

impl Layout<'_> {
    pub fn app_on(&self, channel: Channel) -> String {
        format!("{}/{}", self.base, channel.selection(self.target))
    }

    pub fn provider_channels(&self, name: &str) -> String {
        format!("{}/{}", self.base, crate::ProviderChannels::path(name, self.target))
    }

    pub fn providers(&self) -> String {
        format!("{}/{}", self.base, Providers::name(self.target))
    }

    fn build(&self, version: &str, file: &str) -> String {
        format!("{}/{}", self.base, build_key(self.target, version, file))
    }

    pub fn record(&self, version: &str) -> String {
        format!("{}/{}", self.base, HubRecord { version, channel: self.target }.name())
    }

    /// Velopack needs its original basename locally. Only the HTTP path changes.
    pub fn package(&self, version: &str, kind: &str, file: &str) -> Result<String, UnexpectedFile> {
        let kind = kind.to_ascii_lowercase();
        if !is_release(version)
            || !matches!(kind.as_str(), "full" | "delta")
            || file != format!("Roundhouse-{version}-{}-{kind}.nupkg", self.target)
        {
            return Err(UnexpectedFile(file.into()));
        }
        Ok(self.build(version, &format!("{kind}.nupkg")))
    }

    pub fn hub(&self, version: &str, file: &str) -> Result<String, UnexpectedFile> {
        let record = HubRecord { version, channel: self.target };
        if !is_release(version) || file != record.archive_name() {
            return Err(UnexpectedFile(file.into()));
        }
        Ok(self.build(version, "hub.tar.gz"))
    }

    /// The record has already checked the version, target and archive name.
    pub fn worker(&self, version: &str) -> String {
        self.build(version, "worker.tar.gz")
    }

    pub fn provider(&self, name: &str, version: &str, file: &str) -> Result<String, UnexpectedFile> {
        if !names_a_file(name)
            || !is_release(version)
            || file != format!("Roundhouse-{version}-{}-provider-{name}.tar.gz", self.target)
        {
            return Err(UnexpectedFile(file.into()));
        }
        Ok(format!("{}/{}", self.base, provider_key(self.target, version, name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_override_keeps_its_path_for_channels_and_builds() {
        let sources = Sources::new("https://example.org/releases/");
        let layout = sources.target("linux-arm64");
        assert_eq!(layout.app_on(Channel::Edge), "https://example.org/releases/channels/edge/linux-arm64.json");
        assert_eq!(layout.app_on(Channel::Stable), "https://example.org/releases/channels/stable/linux-arm64.json");
        assert_eq!(layout.providers(), "https://example.org/releases/channels/edge/providers/linux-arm64.json");
        assert_eq!(layout.record("0.1.7"), "https://example.org/releases/builds/0.1.7/linux-arm64/hub.json");
        assert_eq!(layout.worker("0.1.7"), "https://example.org/releases/builds/0.1.7/linux-arm64/worker.tar.gz");
    }

    #[test]
    fn each_target_keeps_velopack_names_for_both_kinds_of_update() {
        for target in ["macos-arm64", "linux-amd64", "linux-arm64", "win-amd64", "win-arm64"] {
            let layout = Layout { base: RELEASES_URL, target };
            for (kind, suffix) in [("Full", "full"), ("Delta", "delta")] {
                let name = format!("Roundhouse-0.1.7-{target}-{suffix}.nupkg");
                let url = layout.package("0.1.7", kind, &name).unwrap();
                assert_eq!(url, format!("{RELEASES_URL}/builds/0.1.7/{target}/{suffix}.nupkg"));
            }
        }
    }

    #[test]
    fn another_build_or_an_arbitrary_path_cannot_select_a_versioned_file() {
        let layout = Layout { base: RELEASES_URL, target: "linux-arm64" };
        let name = "Roundhouse-0.1.7-linux-amd64-full.nupkg";
        assert!(layout.package("0.1.7", "Full", name).is_err());
        assert!(layout.package("../0.1.7", "Full", "Roundhouse-../0.1.7-linux-arm64-full.nupkg").is_err());
        assert!(layout.package("0.1.7", "Other", "Roundhouse-0.1.7-linux-arm64-other.nupkg").is_err());
        assert!(layout.hub("0.1.7", "Roundhouse-0.1.8-linux-arm64-hub.tar.gz").is_err());
        assert!(layout.provider("vm", "0.1.7", "Roundhouse-0.1.7-linux-arm64-provider-other.tar.gz").is_err());
    }
}
