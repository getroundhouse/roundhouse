use serde::{Serialize, Serializer};

use crate::plan::{Download, DownloadFormat};

pub(crate) const PACK_ID: &str = "Roundhouse";

/// A target identifies the machine that runs the programs. Velopack calls its feed key a channel.
/// An audience such as stable or canary doesn't change the target or its files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    MacosArm64,
    LinuxAmd64,
    LinuxArm64,
    WinAmd64,
    WinArm64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum System {
    Mac,
    Linux,
    Windows,
}

impl Serialize for Target {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl Target {
    pub const ALL: [Self; 5] = [Self::MacosArm64, Self::LinuxAmd64, Self::LinuxArm64, Self::WinAmd64, Self::WinArm64];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|target| target.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::MacosArm64 => "macos-arm64",
            Self::LinuxAmd64 => "linux-amd64",
            Self::LinuxArm64 => "linux-arm64",
            Self::WinAmd64 => "win-amd64",
            Self::WinArm64 => "win-arm64",
        }
    }

    pub fn system(self) -> System {
        match self {
            Self::MacosArm64 => System::Mac,
            Self::LinuxAmd64 | Self::LinuxArm64 => System::Linux,
            Self::WinAmd64 | Self::WinArm64 => System::Windows,
        }
    }

    pub fn rust_target(self) -> &'static str {
        match self {
            Self::MacosArm64 => "aarch64-apple-darwin",
            Self::LinuxAmd64 => "x86_64-unknown-linux-gnu",
            Self::LinuxArm64 => "aarch64-unknown-linux-gnu",
            Self::WinAmd64 => "x86_64-pc-windows-msvc",
            Self::WinArm64 => "aarch64-pc-windows-msvc",
        }
    }

    pub(crate) fn runtime(self) -> &'static str {
        match self {
            Self::MacosArm64 => "osx-arm64",
            Self::LinuxAmd64 => "linux-x64",
            Self::LinuxArm64 => "linux-arm64",
            Self::WinAmd64 => "win-x64",
            Self::WinArm64 => "win-arm64",
        }
    }

    pub fn feed(self) -> String {
        format!("releases.{}.json", self.name())
    }

    /// A Mac and amd64 Windows still sign a second feed for clients on Velopack's original defaults.
    pub fn older_feed(self) -> Option<String> {
        match self {
            Self::MacosArm64 => Some("releases.osx.json".into()),
            Self::WinAmd64 => Some("releases.win.json".into()),
            Self::WinArm64 | Self::LinuxArm64 | Self::LinuxAmd64 => None,
        }
    }

    /// Velopack replaces these downloads on every release. Its full and optional delta packages are versioned
    /// separately and named by its feed.
    pub fn downloads(self) -> Vec<Download> {
        let named = |format| {
            let (ending, content_type) = match format {
                DownloadFormat::Portable => ("-Portable.zip", "application/zip"),
                DownloadFormat::Setup => ("-Setup.exe", "application/octet-stream"),
                DownloadFormat::AppImage => (".AppImage", "application/octet-stream"),
            };
            Download { file: format!("{PACK_ID}-{}{ending}", self.name()), format, content_type }
        };
        match self.system() {
            System::Mac => vec![named(DownloadFormat::Portable)],
            System::Windows => vec![named(DownloadFormat::Setup), named(DownloadFormat::Portable)],
            System::Linux => vec![named(DownloadFormat::AppImage)],
        }
    }
}
