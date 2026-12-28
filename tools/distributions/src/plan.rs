use serde::Serialize;
use update_feed::{Channel, HubRecord, Providers, provider_key};

use crate::contents::Contents;
use crate::target::{PACK_ID, System, Target};

/// What to build for one target at one version. Providers have their own signed list and can be published
/// independently of the desktop, hub and sandbox worker.
#[derive(Debug, Serialize)]
pub struct Plan<'a> {
    pub target: Target,
    pub channel: Channel,
    pub rust_target: &'static str,
    pub version: &'a str,
    /// Signed description of this app build, independent of where it is offered.
    pub manifest: String,
    pub current: String,
    pub desktop: Desktop,
    pub hub: Option<Hub>,
    pub worker: Option<Archive>,
    pub providers: Vec<Provider>,
}

#[derive(Debug, Serialize)]
pub struct Desktop {
    /// Storage keys for the full package and optional delta. Velopack supplies their public names.
    pub full: String,
    pub delta: String,
    pub package_id: &'static str,
    /// Setup installs this prerequisite before the app.
    pub runtime_dependency: Option<&'static str>,
    /// Directory under the app bundle, `AppImage` or Windows installation that holds `contents`.
    pub program_directory: &'static str,
    pub runtime: &'static str,
    pub feed: String,
    pub downloads: Vec<Download>,
    pub contents: Contents,
    pub signing: Signing,
    pub smoke: Smoke,
}

#[derive(Debug, Serialize)]
pub struct Download {
    pub format: DownloadFormat,
    pub file: String,
    /// The current download link and the immutable file it copies.
    pub download: String,
    pub versioned: String,
    pub content_type: &'static str,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub enum DownloadFormat {
    Portable,
    Setup,
    AppImage,
}

#[derive(Debug, Serialize)]
pub struct Hub {
    /// A stable name for the latest standalone hub. Providers and workers are always fetched by version.
    pub download: String,
    #[serde(flatten)]
    pub archive: Archive,
}

#[derive(Debug, Serialize)]
pub struct Provider {
    pub current: String,
    pub name: &'static str,
    pub archive: Archive,
}

#[derive(Debug, Serialize)]
pub struct Archive {
    pub key: String,
    pub file: String,
    /// The signed document covering the archive's checksum, even after the release leaves the desktop feed.
    pub signed_record: String,
    pub contents: Contents,
    pub signing: Signing,
    pub smoke: Smoke,
}

/// Release signing in addition to signing the feed, archive record or provider list.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Signing {
    MetadataOnly,
    SignAndNotarizeApp,
    ExtractSignedHub,
    SignAndNotarizeProvider,
}

/// Checks that execute programs on the target CPU. A cross-packager can check the layout without running them.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Smoke {
    VersionsAndHubLifecycle,
    WorkerTicketAndHelpers,
    DescribeProvider,
}

impl Target {
    pub fn plan(self, version: &str) -> Plan<'_> {
        self.app_on(version, Channel::Edge)
    }

    /// App promotion leaves the independently published provider lists alone.
    pub fn app_on(self, version: &str, channel: Channel) -> Plan<'_> {
        let desktop = Desktop {
            full: self.build_key(version, "full.nupkg"),
            delta: self.build_key(version, "delta.nupkg"),
            package_id: PACK_ID,
            program_directory: match self.system() {
                System::Mac => "Contents/MacOS",
                System::Linux => "usr/bin",
                System::Windows => ".",
            },
            runtime_dependency: match self {
                Self::WinAmd64 => Some("vcredist143-x64"),
                Self::WinArm64 => Some("vcredist143-arm64"),
                Self::MacosArm64 | Self::LinuxArm64 | Self::LinuxAmd64 => None,
            },
            runtime: self.runtime(),
            feed: self.feed(),
            downloads: self.downloads_on(version, channel),
            contents: Contents::desktop(self),
            signing: match self.system() {
                System::Mac => Signing::SignAndNotarizeApp,
                System::Linux | System::Windows => Signing::MetadataOnly,
            },
            smoke: Smoke::VersionsAndHubLifecycle,
        };
        let record = HubRecord { version, channel: self.name() };
        let hub = self.has_hub().then(|| Hub {
            download: channel.download(&format!("{PACK_ID}-{}-hub.tar.gz", self.name())),
            archive: Archive {
                key: self.build_key(version, "hub.tar.gz"),
                file: record.archive_name(),
                signed_record: record.name(),
                contents: Contents::local(self),
                signing: if self.system() == System::Mac { Signing::ExtractSignedHub } else { Signing::MetadataOnly },
                smoke: Smoke::VersionsAndHubLifecycle,
            },
        });
        let worker = self.worker_archive(version).map(|file| Archive {
            key: self.build_key(version, "worker.tar.gz"),
            file,
            signed_record: record.name(),
            contents: Contents::worker(),
            signing: Signing::MetadataOnly,
            smoke: Smoke::WorkerTicketAndHelpers,
        });
        Plan {
            target: self,
            channel,
            version,
            rust_target: self.rust_target(),
            manifest: self.build_key(version, "manifest.json"),
            current: channel.selection(self.name()),
            desktop,
            hub,
            worker,
            providers: self.providers(version),
        }
    }

    pub fn has_hub(self) -> bool {
        matches!(self.system(), System::Mac | System::Linux)
    }

    pub fn worker_archive(self, version: &str) -> Option<String> {
        let channel = update_feed::hub_channel_for(self.rust_target())?;
        Some(HubRecord { version, channel }.worker_name())
    }

    pub fn provider_selection(self) -> String {
        Providers::name(self.name())
    }

    fn providers(self, version: &str) -> Vec<Provider> {
        let signing = match self.system() {
            System::Windows => return vec![],
            System::Mac => Signing::SignAndNotarizeProvider,
            System::Linux => Signing::MetadataOnly,
        };
        let name = "microsandbox";
        let current = update_feed::ProviderChannels::path(name, self.name());
        let archive = Archive {
            key: provider_key(self.name(), version, name),
            file: provider_archive(self.name(), version, name),
            signed_record: current.clone(),
            contents: Contents::microsandbox(),
            signing,
            smoke: Smoke::DescribeProvider,
        };
        vec![Provider { current, name, archive }]
    }
}

/// Provider publication also accepts names supplied by the build in `providers.json`.
pub fn provider_archive(target: &str, version: &str, name: &str) -> String {
    format!("{PACK_ID}-{version}-{target}-provider-{name}.tar.gz")
}
