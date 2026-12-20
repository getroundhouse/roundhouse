//! The platforms a release is published for. Each has its own feed, `releases.<channel>.json`, and all are in the one
//! bucket.

use anyhow::Context as _;

/// What vpk and packaging start the name of every file with.
pub(crate) const PACK_ID: &str = "Roundhouse";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Channel {
    pub(crate) name: &'static str,
    system: System,
    /// Whether `roundhouse hub install` installs the hub as a service there, so each release publishes its hub as an
    /// archive.
    pub(crate) hub: bool,
    /// The channel this one took over from. An app or hub from before the change still reads the older channel's
    /// feed, so each release signs that feed too, listing its own full package, and those this channel keeps for apps
    /// to step to. amd64 Windows was `win` before 0.1.245, and the Mac was `osx`, Velopack's default, before
    /// `macos-arm64`. *Unconfirmed.*
    took_over: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum System {
    Mac,
    Windows,
    Linux,
}

const CHANNELS: [Channel; 5] = [
    Channel { name: "macos-arm64", system: System::Mac, hub: true, took_over: Some("osx") },
    Channel { name: "win-amd64", system: System::Windows, hub: false, took_over: Some("win") },
    Channel { name: "win-arm64", system: System::Windows, hub: false, took_over: None },
    Channel { name: "linux-amd64", system: System::Linux, hub: true, took_over: None },
    Channel { name: "linux-arm64", system: System::Linux, hub: true, took_over: None },
];

impl Channel {
    pub(crate) fn named(name: &str) -> anyhow::Result<Self> {
        let names = || CHANNELS.iter().map(|channel| channel.name).collect::<Vec<_>>().join(", ");
        let found = CHANNELS.iter().find(|channel| channel.name == name);
        found
            .cloned()
            .with_context(|| format!("{name:?} isn't a channel a release is published for, which are {}", names()))
    }

    #[cfg(test)]
    pub(crate) fn all() -> &'static [Channel] {
        &CHANNELS
    }

    /// Where the channel's feed is published.
    pub(crate) fn feed(&self) -> String {
        format!("releases.{}.json", self.name)
    }

    /// Where the feed of the channel this one took over from is published.
    pub(crate) fn older_feed(&self) -> Option<String> {
        self.took_over.map(|older| format!("releases.{older}.json"))
    }

    /// What people download, each with its content type. vpk makes these anew for each release under the same names.
    pub(crate) fn downloads(&self) -> Vec<(String, &'static str)> {
        let named = |ending: &str| format!("{PACK_ID}-{}{ending}", self.name);
        match self.system {
            System::Mac => vec![(named("-Portable.zip"), "application/zip")],
            System::Windows => {
                vec![(named("-Setup.exe"), "application/octet-stream"), (named("-Portable.zip"), "application/zip")]
            }
            System::Linux => vec![(named(".AppImage"), "application/octet-stream")],
        }
    }

    /// What people download to install the newest release's hub, by a name that stays the same.
    pub(crate) fn hub_download(&self) -> String {
        format!("{PACK_ID}-{}-hub.tar.gz", self.name)
    }

    pub(crate) fn worker_archive(&self, version: &str) -> Option<String> {
        (self.system == System::Linux && self.hub)
            .then(|| update_feed::HubRecord { version, channel: self.name }.worker_name())
    }

    /// As `hub_archive_name` in `tools/package/vpk.sh` names the archive of a release's hub.
    pub(crate) fn hub_archive(&self, version: &str) -> String {
        format!("{PACK_ID}-{version}-{}-hub.tar.gz", self.name)
    }
}
