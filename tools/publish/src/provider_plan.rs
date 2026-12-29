//! Compare each platform with the last provider that actually reached Edge.
//! Failed builds and skipped pushes must not reset the comparison.

use std::path::Path;
use std::time::Duration;

use anyhow::Context as _;
use distributions::Target;
use fetching::Fetcher;
use update_feed::{Document, Providers, Sources};

use crate::{provider_inputs, release};

pub(crate) fn plan(url: &str) -> anyhow::Result<Vec<Target>> {
    let sources = Sources::new(url);
    let fetcher = Fetcher::new(Duration::from_secs(10));
    let version = distributions::version(Path::new("."))?;
    let mut builds = Vec::new();
    for target in Target::ALL {
        let layout = sources.target(target.name());
        for provider in target.plan(&version).providers {
            let package = provider.archive.contents.single_program()?.package;
            let changed = needs_build(&layout, target, &fetcher, provider.name, package).unwrap_or_else(|error| {
                eprintln!("Building {} on {} because the comparison failed: {error:#}", provider.name, target.name());
                true
            });
            if changed {
                builds.push(target);
                break;
            }
        }
    }
    Ok(builds)
}

fn needs_build(
    layout: &update_feed::Layout<'_>,
    target: Target,
    fetcher: &Fetcher,
    name: &str,
    package: &str,
) -> anyhow::Result<bool> {
    let version = published(layout, target.name(), fetcher, name, &update_feed::KEY)?;
    let commit = distributions::release_commit(Path::new("."), &version)?;
    let changed = provider_inputs::changed(package, target, &commit)?;
    eprintln!("{} {name} inputs changed since {version}: {changed}", target.name());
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
    fn the_workflow_selects_providers_by_full_target_name() {
        let mut builds = Vec::<Target>::new();
        assert_eq!(serde_json::to_string(&builds).unwrap(), "[]");
        builds.extend([Target::LinuxArm64, Target::MacosArm64]);
        assert_eq!(serde_json::to_value(&builds).unwrap(), serde_json::json!(["linux-arm64", "macos-arm64"]));
    }
}
