use std::collections::BTreeMap;
use std::env::consts::{ARCH, EXE_SUFFIX, OS};
use std::io;
use std::path::PathBuf;

use protocol::checksum::Sha256;
use protocol::model::AgentKind;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub(super) struct Release {
    pub version: String,
    pub platforms: BTreeMap<String, Package>,
}

#[derive(Deserialize, Serialize)]
pub struct Package {
    pub url: String,
    pub size: u64,
    pub sha256: Sha256,
    /// For archives, the unpacked program or the whole Codex tree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<Sha256>,
}

impl Release {
    pub(super) fn pinned(agent: AgentKind) -> io::Result<Self> {
        let json = agents::package_manifest(agent).ok_or_else(|| io::Error::other("unknown agent"))?;
        Ok(serde_json::from_str(json)?)
    }

    pub(super) fn here(&self, agent: AgentKind) -> io::Result<&Package> {
        let platform = target(agent);
        self.platforms.get(&platform).ok_or_else(|| io::Error::other(format!("no package for {platform}")))
    }
}

pub(super) fn target(agent: AgentKind) -> String {
    // The standalone Codex package for Linux runs on both glibc and musl.
    let musl = cfg!(target_env = "musl") && agent != AgentKind::Codex;
    format!("{OS}-{ARCH}{}", if musl { "-musl" } else { "" })
}

pub(super) fn executable(agent: AgentKind) -> PathBuf {
    let name = match agent {
        AgentKind::Claude => "claude",
        AgentKind::Codex => "bin/codex",
        AgentKind::Antigravity => "agy",
        AgentKind::Unknown => unreachable!("only known agents have a release"),
    };
    PathBuf::from(format!("{name}{EXE_SUFFIX}"))
}
