//! The signed choices for one provider on one platform.

use serde::{Deserialize, Serialize};

use crate::{BadProviders, Channel, Providers, UpdateFeedKey, is_release, names_a_file};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderChannels {
    pub name: String,
    pub target: String,
    pub stable: Providers,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<Providers>,
}

impl ProviderChannels {
    pub fn path(name: &str, target: &str) -> String {
        format!("channels/providers/{name}/{target}.json")
    }

    /// Only the signed absence of Edge means this publisher offers Stable alone.
    pub fn on(&self, channel: Channel) -> &Providers {
        match channel {
            Channel::Stable => &self.stable,
            Channel::Edge => self.edge.as_ref().unwrap_or(&self.stable),
        }
    }

    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    pub fn read(
        bytes: &[u8],
        signature: &[u8],
        key: &UpdateFeedKey,
        name: &str,
        target: &str,
    ) -> Result<Self, BadProviders> {
        key.verify(bytes, signature)?;
        let channels: Self = serde_json::from_slice(bytes)?;
        if channels.name != name || channels.target != target || !names_a_file(name) || !names_a_file(target) {
            return Err(BadProviders::WrongProvider);
        }
        for releases in std::iter::once(&channels.stable).chain(&channels.edge) {
            if releases.listed.is_empty() {
                return Err(BadProviders::InvalidChannel);
            }
            for (i, entry) in releases.listed.iter().enumerate() {
                if entry.name != name
                    || !is_release(&entry.version)
                    || entry.provider_version == 0
                    || entry.archive.file_name
                        != format!("Roundhouse-{}-{target}-provider-{name}.tar.gz", entry.version)
                    || entry.archive.sha256_bytes().is_err()
                    || releases.listed[..i].iter().any(|other| entry.replaces(other) || entry.version == other.version)
                {
                    return Err(BadProviders::InvalidChannel);
                }
            }
        }
        Ok(channels)
    }
}

#[cfg(test)]
mod tests {
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair as _};

    use super::*;
    use crate::fixture;

    fn example() -> ProviderChannels {
        let stable = Providers::read(fixture::PROVIDERS, fixture::PROVIDERS_SIGNATURE, &fixture::KEY).unwrap();
        ProviderChannels { name: "microsandbox".into(), target: "macos-arm64".into(), stable, edge: None }
    }

    fn verified(channels: &ProviderChannels) -> Result<ProviderChannels, BadProviders> {
        let pair = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pair.as_ref()).unwrap();
        let key = UpdateFeedKey(pair.public_key().as_ref().try_into().unwrap());
        let bytes = channels.to_json().unwrap();
        let signature = pair.sign(&bytes);
        let read =
            |bytes: &[u8]| ProviderChannels::read(bytes, signature.as_ref(), &key, "microsandbox", "macos-arm64");
        assert!(matches!(read(b"{}"), Err(BadProviders::Unsigned(_))));
        read(&bytes)
    }

    #[test]
    fn edge_uses_stable_only_when_the_signed_record_omits_edge() {
        let mut channels = verified(&example()).unwrap();
        assert_eq!(channels.on(Channel::Edge), &channels.stable);
        channels.edge = Some(Providers::default());
        assert!(matches!(verified(&channels), Err(BadProviders::InvalidChannel)));
        let mut channels = example();
        channels.stable.listed.clear();
        assert!(matches!(verified(&channels), Err(BadProviders::InvalidChannel)));
    }

    #[test]
    fn even_a_signed_record_cannot_substitute_an_archive_or_repeat_a_protocol() {
        let mut channels = example();
        channels.stable.listed[0].archive.file_name = "another.tar.gz".into();
        assert!(verified(&channels).is_err());
        let mut channels = example();
        channels.stable.listed[0].provider_version = 2;
        assert!(verified(&channels).is_err());
        let mut channels = example();
        channels.stable.listed[1].name = "another".into();
        assert!(verified(&channels).is_err());
    }
}
