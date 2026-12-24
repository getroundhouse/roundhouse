//! The list of providers a platform publishes beside its feed, which `tools/publish` writes and the release
//! workflow signs as it signs the feed. A hub runs the newest provider it can speak to, whichever release that was
//! built from, so providers are listed apart from releases. The list keeps the newest of each provider for each version
//! of the provider protocol.

use protocol::versions::Versions;
use serde::{Deserialize, Serialize};

use crate::feed::order_of;
use crate::{Archive, BadVersion, Unsigned, UpdateFeedKey};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Providers {
    #[serde(rename = "Providers")]
    pub listed: Vec<PublishedProvider>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishedProvider {
    /// What a hub's configuration calls it.
    #[serde(rename = "Name")]
    pub name: String,
    /// The release it was built from.
    #[serde(rename = "Version")]
    pub version: String,
    /// The one version of the provider protocol it speaks.
    #[serde(rename = "ProviderVersion")]
    pub provider_version: u32,
    #[serde(flatten)]
    pub archive: Archive,
}

#[derive(Debug, thiserror::Error)]
pub enum BadProviders {
    #[error("the signed record is for a different provider or platform")]
    WrongProvider,
    #[error("the provider channel is empty or lists invalid or duplicate releases")]
    InvalidChannel,
    #[error("its signature doesn't match it, so it may not come from Roundhouse's release workflow")]
    Unsigned(#[from] Unsigned),
    #[error("it isn't a list this build can read: {0}")]
    Unreadable(#[from] serde_json::Error),
}

/// Whether `name` is lowercase words joined by hyphens, starting with a letter, as a channel and a provider are named.
/// Each is part of a published file's name, and a provider's is part of a path where a hub keeps it.
pub fn names_a_file(name: &str) -> bool {
    let word = |word: &str| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    name.starts_with(|first: char| first.is_ascii_lowercase()) && name.split('-').all(word)
}

impl PublishedProvider {
    /// Whether this one takes `other`'s place in a list, which keeps one of each name for each version spoken.
    pub fn replaces(&self, other: &Self) -> bool {
        self.name == other.name && self.provider_version == other.provider_version
    }

    /// A stale list must not roll back a compatible provider already installed.
    pub fn newer_than(&self, other: &Self) -> bool {
        self.replaces(other)
            && matches!((order_of(&self.version), order_of(&other.version)), (Ok(kept), Ok(listed)) if kept > listed)
    }
}

impl Providers {
    /// Where a channel's list is published, beside its feed.
    pub fn name(target: &str) -> String {
        format!("channels/edge/providers/{target}.json")
    }

    /// What `list` says, once `signature` is `key`'s of exactly `list`.
    pub fn read(list: &[u8], signature: &[u8], key: &UpdateFeedKey) -> Result<Self, BadProviders> {
        key.verify(list, signature)?;
        Ok(serde_json::from_slice(list)?)
    }

    /// The list as it's published, which is what's signed.
    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// The newest provider called `name` that speaks a version of the provider protocol a hub that speaks `hub` does.
    /// `None` where the list has none.
    pub fn newest(&self, name: &str, hub: Versions) -> Result<Option<&PublishedProvider>, BadVersion> {
        let mut newest = None;
        for provider in &self.listed {
            if provider.name != name || !hub.speaks(provider.provider_version) {
                continue;
            }
            let order = order_of(&provider.version)?;
            if newest.as_ref().is_none_or(|(found, _)| *found < order) {
                newest = Some((order, provider));
            }
        }
        Ok(newest.map(|(_, provider)| provider))
    }

    /// Whether `version` is a release newer than the one every provider listed was built from.
    pub fn all_older_than(&self, version: &str) -> Result<bool, BadVersion> {
        let version = order_of(version)?;
        for provider in &self.listed {
            if order_of(&provider.version)? >= version {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The list with each of `built` after the rest, in the place of the one listed that it replaces.
    #[must_use]
    pub fn with(&self, built: &[PublishedProvider]) -> Self {
        let stays = |provider: &&PublishedProvider| !built.iter().any(|new| new.replaces(provider));
        Self { listed: self.listed.iter().filter(stays).chain(built).cloned().collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    /// The list `tools/publish` writes of two releases, signed as the release workflow signs one. Its tests check it's
    /// what the tool writes, so the two agree on its form.
    fn published() -> Providers {
        Providers::read(fixture::PROVIDERS, fixture::PROVIDERS_SIGNATURE, &fixture::KEY).unwrap()
    }

    fn provider(name: &str, version: &str, provider_version: u32) -> PublishedProvider {
        let archive = Archive { file_name: format!("{name}-{version}.tar.gz"), size: 1, sha256: "00".into() };
        PublishedProvider { name: name.into(), version: version.into(), provider_version, archive }
    }

    fn list(listed: &[PublishedProvider]) -> Providers {
        Providers { listed: listed.to_vec() }
    }

    #[test]
    fn only_a_newer_copy_of_the_same_provider_for_the_same_protocol_supersedes_a_listing() {
        let listed = provider("vm", "0.1.9", 2);
        assert!(provider("vm", "0.1.10", 2).newer_than(&listed));
        assert!(!provider("vm", "0.1.10", 1).newer_than(&listed));
        assert!(!provider("other", "0.1.10", 2).newer_than(&listed));
        assert!(!provider("vm", "a commit", 2).newer_than(&listed));
    }

    #[test]
    fn a_hub_takes_the_newest_provider_listed_that_speaks_a_version_it_speaks() {
        let providers = published();

        let both = providers.newest("microsandbox", Versions { oldest: 1, newest: 2 }).unwrap().unwrap();
        let older = providers.newest("microsandbox", Versions::only(1)).unwrap().unwrap();

        assert_eq!((both.version.as_str(), both.provider_version), ("0.1.2", 2));
        assert_eq!(both.archive.file_name, "Roundhouse-0.1.2-macos-arm64-provider-microsandbox.tar.gz");
        assert_eq!(both.archive.size, 18);
        assert!(both.archive.sha256_bytes().is_ok());
        assert_eq!((older.version.as_str(), older.provider_version), ("0.1.1", 1));
        assert_eq!(older.archive.file_name, "Roundhouse-0.1.1-macos-arm64-provider-microsandbox.tar.gz");
    }

    #[test]
    fn a_hub_finds_no_provider_where_none_listed_speaks_its_versions_or_has_that_name() {
        let providers = published();

        assert_eq!(providers.newest("microsandbox", Versions { oldest: 3, newest: 4 }).unwrap(), None);
        assert_eq!(providers.newest("incus", Versions { oldest: 1, newest: 2 }).unwrap(), None);
        assert_eq!(Providers::default().newest("microsandbox", Versions::only(1)).unwrap(), None);
    }

    #[test]
    fn the_newest_is_by_version_rather_than_as_text_or_by_where_it_s_listed() {
        let providers = list(&[provider("microsandbox", "0.1.10", 1), provider("microsandbox", "0.1.9", 2)]);

        let newest = providers.newest("microsandbox", Versions { oldest: 1, newest: 2 }).unwrap().unwrap();

        assert_eq!(newest.version, "0.1.10");
    }

    #[test]
    fn a_list_is_refused_unless_its_signature_is_of_exactly_it_by_the_key_given() {
        let changed = String::from_utf8(fixture::PROVIDERS.to_vec()).unwrap().replace("0.1.2", "0.1.3");

        let unsigned = Providers::read(changed.as_bytes(), fixture::PROVIDERS_SIGNATURE, &fixture::KEY);
        let another_key = Providers::read(fixture::PROVIDERS, fixture::PROVIDERS_SIGNATURE, &crate::KEY);

        assert!(matches!(unsigned, Err(BadProviders::Unsigned(_))));
        assert!(matches!(another_key, Err(BadProviders::Unsigned(_))));
    }

    #[test]
    fn a_version_that_isn_t_a_release_s_is_an_error_rather_than_the_oldest() {
        let providers = list(&[provider("microsandbox", "a commit", 1)]);

        assert!(providers.newest("microsandbox", Versions::only(1)).is_err());
        assert!(providers.all_older_than("0.1.2").is_err());
        assert!(published().all_older_than("a commit").is_err());
    }

    #[test]
    fn a_release_is_newer_than_a_list_only_past_every_provider_in_it() {
        let providers = published();

        assert!(providers.all_older_than("0.1.3").unwrap());
        assert!(!providers.all_older_than("0.1.2").unwrap());
        assert!(!providers.all_older_than("0.1.1").unwrap());
        assert!(Providers::default().all_older_than("0.1.1").unwrap());
    }

    #[test]
    fn a_built_provider_takes_the_place_of_the_one_with_its_name_that_speaks_the_same_and_no_other() {
        let listed = [provider("microsandbox", "0.1.1", 1), provider("incus", "0.1.1", 1)];
        let next = provider("microsandbox", "0.1.2", 1);
        let breaking = provider("microsandbox", "0.1.3", 2);

        let after = list(&listed).with(std::slice::from_ref(&next));
        let after_a_break = after.with(std::slice::from_ref(&breaking));

        assert_eq!(after, list(&[listed[1].clone(), next.clone()]));
        assert_eq!(after_a_break, list(&[listed[1].clone(), next, breaking]));
    }

    #[test]
    fn a_list_is_published_as_it_s_read() {
        let providers = published();

        assert_eq!(providers.to_json().unwrap(), fixture::PROVIDERS);
    }

    #[test]
    fn the_current_channel_has_a_separate_provider_list_per_target() {
        assert_eq!(Providers::name("macos-arm64"), "channels/edge/providers/macos-arm64.json");
    }
}
