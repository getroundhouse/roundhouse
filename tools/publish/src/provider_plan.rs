//! Compare each platform with the last provider that actually reached Edge.
//! Failed builds and skipped pushes must not reset the comparison.

use std::path::Path;
use std::time::Duration;

use anyhow::Context as _;
use distributions::Target;
use fetching::Fetcher;
use serde::Serialize;
use update_feed::{Document, Providers, Sources};

use crate::{provider_inputs, release};

#[derive(Default, Serialize)]
pub(crate) struct Builds {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    linux: Vec<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    macos: bool,
}

pub(crate) fn plan(url: &str) -> anyhow::Result<Builds> {
    let sources = Sources::new(url);
    let fetcher = Fetcher::new(Duration::from_secs(10));
    let version = distributions::version(Path::new("."))?;
    let mut builds = Builds::default();
    for target in Target::ALL {
        let layout = sources.target(target.name());
        for provider in target.plan(&version).providers {
            let package = provider.archive.contents.single_program()?.package;
            let changed =
                needs_build(&layout, target.name(), &fetcher, provider.name, package).unwrap_or_else(|error| {
                    eprintln!(
                        "Building {} on {} because the comparison failed: {error:#}",
                        provider.name,
                        target.name()
                    );
                    true
                });
            if changed {
                match target {
                    Target::MacosArm64 => builds.macos = true,
                    Target::LinuxArm64 => builds.linux.push("arm64"),
                    Target::LinuxAmd64 => builds.linux.push("amd64"),
                    Target::WinArm64 | Target::WinAmd64 => anyhow::bail!("no Windows provider builder"),
                }
                break;
            }
        }
    }
    Ok(builds)
}

fn needs_build(
    layout: &update_feed::Layout<'_>,
    target: &str,
    fetcher: &Fetcher,
    name: &str,
    package: &str,
) -> anyhow::Result<bool> {
    let version = published(layout, target, fetcher, name, &update_feed::KEY)?;
    let commit = distributions::release_commit(Path::new("."), &version)?;
    let changed = provider_inputs::changed(package, &commit)?;
    eprintln!("{target} {name} inputs changed since {version}: {changed}");
    Ok(changed)
}

pub(crate) fn published(
    layout: &update_feed::Layout<'_>,
    target: &str,
    fetcher: &Fetcher,
    name: &str,
    key: &update_feed::UpdateFeedKey,
) -> anyhow::Result<String> {
    let doc = Document::read(fetcher, &layout.providers(), 1024 * 1024)?;
    let list = Providers::read(&doc.bytes, &doc.signature, key)?;
    let record = Document::read(fetcher, &layout.provider_channels(name), 1024 * 1024)?;
    let channels = update_feed::ProviderChannels::read(&record.bytes, &record.signature, key, name, target)?;
    anyhow::ensure!(
        channels.edge == Some(crate::provider_channels::entries(&list, name)),
        "incomplete Edge publication"
    );
    Ok(latest(&list, name)?.to_owned())
}

fn latest<'a>(list: &'a Providers, name: &str) -> anyhow::Result<&'a str> {
    let mut newest = None;
    for entry in list.listed.iter().filter(|entry| entry.name == name) {
        let version = release::parse_version(&entry.version)?;
        if newest.is_none_or(|(previous, _)| version > previous) {
            newest = Some((version, entry.version.as_str()));
        }
    }
    newest.map(|(_, version)| version).context("no published provider")
}

#[cfg(test)]
mod tests {
    use update_feed::fixture;

    use super::*;

    #[test]
    fn a_provider_compares_with_its_latest_build_across_protocols() {
        let mut list = Providers::read(fixture::PROVIDERS, fixture::PROVIDERS_SIGNATURE, &fixture::KEY).unwrap();
        list.listed[0].version = "0.1.10".into();
        assert_eq!(latest(&list, "microsandbox").unwrap(), "0.1.10");
        assert!(latest(&list, "incus").is_err());
        list.listed[1].name = "incus".into();
        assert_eq!(latest(&list, "incus").unwrap(), "0.1.2");
    }

    #[test]
    fn the_workflow_skips_an_empty_plan_and_builds_only_the_requested_architectures() {
        let mut builds = Builds::default();
        assert_eq!(serde_json::to_string(&builds).unwrap(), "{}");
        builds.linux.push("arm64");
        assert_eq!(serde_json::to_value(&builds).unwrap(), serde_json::json!({"linux":["arm64"]}));
        builds.macos = true;
        assert_eq!(serde_json::to_value(&builds).unwrap(), serde_json::json!({"macos":true,"linux":["arm64"]}));
    }
}
