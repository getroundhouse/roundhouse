use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use fetching::Fetcher;
use protocol::model::AgentKind;
use protocol::worker::CLI_PREPARATION;

use super::publishers;

const USAGE: &str = "usage: cargo run --locked -p agents-managed-sync -- <claude|codex|antigravity> [version]";

pub(super) fn refresh(args: impl Iterator<Item = String>) -> Result<()> {
    match args.collect::<Vec<_>>().as_slice() {
        [flag, base, head] if flag == "--renovate" => super::renovate::refresh(base, head),
        [agent] => update(AgentKind::parse(agent).context(USAGE)?, None),
        [agent, version] => update(AgentKind::parse(agent).context(USAGE)?, Some(version)),
        _ => anyhow::bail!(USAGE),
    }
}

pub(super) fn update(agent: AgentKind, version: Option<&str>) -> Result<()> {
    let path = Path::new("crates/agents/src").join(agent.as_str()).join("package.json");
    let original = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let mut pin: serde_json::Value = serde_json::from_slice(&original)?;
    let version = version.or_else(|| pin["version"].as_str()).context(USAGE)?;
    ensure!(
        version.split('.').count() == 3 && version.split('.').all(|part| part.parse::<u32>().is_ok()),
        "expected a release version such as 1.2.3"
    );

    let fetcher = Fetcher::for_big_files_within(Duration::from_secs(30), Some(CLI_PREPARATION));
    let platforms = publishers::packages(&fetcher, agent, version)?;
    pin["version"] = version.into();
    pin["platforms"] = platforms.into();
    let mut updated = serde_json::to_vec_pretty(&pin)?;
    updated.push(b'\n');
    if updated != original {
        fs::write(&path, updated)?;
    }
    println!("Checked {}", path.display());
    Ok(())
}
