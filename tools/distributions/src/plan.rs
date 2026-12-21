use serde::Serialize;
use update_feed::{HubRecord, Providers};

use crate::contents::Contents;
use crate::target::{PACK_ID, System, Target};

/// What to build for one target at one version. Providers have their own signed list and can be published
/// independently of the desktop, hub and sandbox worker.
#[derive(Debug, Serialize)]
pub struct Plan<'a> {
    pub target: Target,
    pub rust_target: &'static str,
    pub version: &'a str,
    pub desktop: Desktop,
    pub hub: Option<Hub>,
    pub worker: Option<Archive>,
    pub providers: Vec<Provider>,
}

#[derive(Debug, Serialize)]
pub struct Desktop {
    /// Velopack writes a full update package and, when it has a predecessor, a delta. The feed gives their names.
    pub package_id: &'static str,
    /// Setup installs this prerequisite before the app.
    pub runtime_dependency: Option<&'static str>,
    /// Directory under the app bundle, `AppImage` or Windows installation that holds `contents`.
    pub program_directory: &'static str,
    pub runtime: &'static str,
    pub feed: String,
    pub older_feed: Option<String>,
    pub downloads: Vec<Download>,
    pub contents: Contents,
    pub signing: Signing,
    pub smoke: Smoke,
}

#[derive(Debug, Serialize)]
pub struct Download {
    pub format: DownloadFormat,
    pub file: String,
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
    pub name: &'static str,
    pub archive: Archive,
}

#[derive(Debug, Serialize)]
pub struct Archive {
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
    WorkerStdioAndHelpers,
    DescribeProvider,
}

impl Target {
    pub fn plan(self, version: &str) -> Plan<'_> {
        let desktop = Desktop {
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
            older_feed: self.older_feed(),
            downloads: self.downloads(),
            contents: Contents::desktop(self),
            signing: match self.system() {
                System::Mac => Signing::SignAndNotarizeApp,
                System::Linux | System::Windows => Signing::MetadataOnly,
            },
            smoke: Smoke::VersionsAndHubLifecycle,
        };
        let record = HubRecord { version, channel: self.name() };
        let hub = self.has_hub().then(|| Hub {
            download: format!("{PACK_ID}-{}-hub.tar.gz", self.name()),
            archive: Archive {
                file: record.archive_name(),
                signed_record: record.name(),
                contents: Contents::local(self),
                signing: if self.system() == System::Mac { Signing::ExtractSignedHub } else { Signing::MetadataOnly },
                smoke: Smoke::VersionsAndHubLifecycle,
            },
        });
        let worker = self.worker_archive(version).map(|file| Archive {
            file,
            signed_record: record.name(),
            contents: Contents::worker(),
            signing: Signing::MetadataOnly,
            smoke: Smoke::WorkerStdioAndHelpers,
        });
        Plan {
            target: self,
            version,
            rust_target: self.rust_target(),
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

    fn providers(self, version: &str) -> Vec<Provider> {
        let signing = match self.system() {
            System::Windows => return vec![],
            System::Mac => Signing::SignAndNotarizeProvider,
            System::Linux => Signing::MetadataOnly,
        };
        let name = "microsandbox";
        let archive = Archive {
            file: provider_archive(self.name(), version, name),
            signed_record: Providers::name(self.name()),
            contents: Contents::microsandbox(),
            signing,
            smoke: Smoke::DescribeProvider,
        };
        vec![Provider { name, archive }]
    }
}

/// Provider publication also accepts names supplied by the build in `providers.json`.
pub fn provider_archive(target: &str, version: &str, name: &str) -> String {
    format!("{PACK_ID}-{version}-{target}-provider-{name}.tar.gz")
}
