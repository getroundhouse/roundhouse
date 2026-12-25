use std::collections::BTreeMap;

use agents_managed::Package;
use anyhow::{Context as _, Result, bail, ensure};
use fetching::Fetcher;
use protocol::checksum::Sha256;
use protocol::model::AgentKind;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::download;

const GOOGLE: &str = "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests";

#[derive(Deserialize)]
struct Claude {
    version: String,
    platforms: BTreeMap<String, ClaudeFile>,
}

#[derive(Deserialize)]
struct ClaudeFile {
    binary: String,
    checksum: Sha256,
    size: u64,
}

#[derive(Deserialize)]
struct Codex {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Deserialize)]
struct Antigravity {
    version: String,
    url: String,
    sha512: String,
}

fn manifest<T: DeserializeOwned>(fetcher: &Fetcher, url: &str) -> Result<T> {
    let bytes = fetcher.bytes(url, 8 * 1024 * 1024)?;
    serde_json::from_slice(&bytes).with_context(|| format!("reading {url}"))
}

pub(super) fn packages(fetcher: &Fetcher, agent: AgentKind, version: &str) -> Result<Map<String, Value>> {
    let mut platforms = Map::new();
    match agent {
        AgentKind::Claude => {
            let prefix = format!("https://downloads.claude.ai/claude-code-releases/{version}");
            let release: Claude = manifest(fetcher, &format!("{prefix}/manifest.json"))?;
            ensure!(release.version == version, "Anthropic returned {}", release.version);
            for (target, platform) in targets(agent) {
                let key = platform.replace("windows", "win32").replace("amd64", "x64").replace('_', "-");
                let file = release.platforms.get(&key).with_context(|| format!("missing Claude package for {key}"))?;
                let url = format!("{prefix}/{key}/{}", file.binary);
                let package = Package { url, size: file.size, sha256: file.checksum, installed: None };
                platforms.insert(target, serde_json::to_value(package)?);
            }
        }
        AgentKind::Codex => {
            let url = format!("https://api.github.com/repos/openai/codex/releases/tags/rust-v{version}");
            let release: Codex = manifest(fetcher, &url)?;
            for (os, triple) in
                [("macos", "apple-darwin"), ("linux", "unknown-linux-musl"), ("windows", "pc-windows-msvc")]
            {
                for cpu in ["aarch64", "x86_64"] {
                    let name = format!("codex-package-{cpu}-{triple}.tar.gz");
                    let asset =
                        release.assets.iter().find(|a| a.name == name).with_context(|| format!("missing {name}"))?;
                    let digest = asset
                        .digest
                        .as_deref()
                        .and_then(|s| s.strip_prefix("sha256:"))
                        .with_context(|| format!("no SHA-256 for {name}"))?;
                    let package = download::codex(fetcher, &asset.browser_download_url, asset.size, digest.parse()?)?;
                    platforms.insert(format!("{os}-{cpu}"), serde_json::to_value(package)?);
                }
            }
        }
        AgentKind::Antigravity => {
            for (target, platform) in targets(agent) {
                let release: Antigravity = manifest(fetcher, &format!("{GOOGLE}/{platform}.json"))?;
                ensure!(release.version == version, "{platform} is on {}, expected {version}", release.version);
                let package =
                    download::antigravity(fetcher, release.url, &release.sha512, target.starts_with("windows"))?;
                platforms.insert(target, serde_json::to_value(package)?);
            }
        }
        AgentKind::Unknown => bail!("unknown agent"),
    }
    Ok(platforms)
}

fn targets(agent: AgentKind) -> Vec<(String, String)> {
    let mut targets = Vec::new();
    for (os, platform) in [("macos", "darwin"), ("linux", "linux"), ("windows", "windows")] {
        for (arch, cpu) in [("aarch64", "arm64"), ("x86_64", "amd64")] {
            targets.push((format!("{os}-{arch}"), format!("{platform}_{cpu}")));
            if os == "linux" && agent == AgentKind::Claude {
                targets.push((format!("{os}-{arch}-musl"), format!("{platform}_{cpu}_musl")));
            }
        }
    }
    targets
}

#[test]
fn only_claude_publishes_separate_musl_packages() {
    let claude = targets(AgentKind::Claude);
    let google = targets(AgentKind::Antigravity);

    assert_eq!(google.len(), 6);
    assert_eq!(claude.len(), 8);
    for (arch, cpu) in [("aarch64", "arm64"), ("x86_64", "amd64")] {
        let linux = (format!("linux-{arch}"), format!("linux_{cpu}"));
        let musl = (format!("linux-{arch}-musl"), format!("linux_{cpu}_musl"));
        assert!(google.contains(&linux));
        assert!(!google.contains(&musl));
        assert!(claude.contains(&linux));
        assert!(claude.contains(&musl));
    }
}
