//! Read a version proposal without checking out the PR or trusting any of its URLs and hashes.

use std::env;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::process::Command;

use anyhow::{Context as _, Result, ensure};
use protocol::model::AgentKind;
use serde::Deserialize;

#[derive(Deserialize)]
struct Comparison {
    total_commits: usize,
    files: Vec<ChangedFile>,
}

#[derive(Deserialize)]
struct ChangedFile {
    filename: String,
    status: String,
    sha: String,
}

fn api(path: &str) -> Result<String> {
    let result = Command::new("gh").args(["api", "-H", "Accept: application/vnd.github.raw+json", path]).output()?;
    ensure!(result.status.success(), "gh api {path} failed: {}", String::from_utf8_lossy(&result.stderr));
    Ok(String::from_utf8(result.stdout)?)
}

pub(super) fn refresh(base: &str, head: &str) -> Result<()> {
    let repo = env::var("GITHUB_REPOSITORY")?;
    let comparison = api(&format!("repos/{repo}/compare/{base}...{head}"))?;
    let diff: Comparison = serde_json::from_str(&comparison)?;
    let (agent, sha) = package(&diff)?;
    let proposed = api(&format!("repos/{repo}/git/blobs/{sha}"))?;
    let original = agents::package_manifest(agent).context("missing adapter manifest")?;
    let version = proposal(original, &proposed)?;
    super::run::update(agent, Some(&version))?;

    let mut output =
        OpenOptions::new().append(true).open(env::var_os("GITHUB_OUTPUT").context("missing GITHUB_OUTPUT")?)?;
    writeln!(output, "agent={}\nversion={version}", agent.as_str())?;
    Ok(())
}

fn package(diff: &Comparison) -> Result<(AgentKind, &str)> {
    let (1, [file]) = (diff.total_commits, diff.files.as_slice()) else {
        anyhow::bail!("expected one commit changing one file");
    };
    ensure!(file.status == "modified", "expected a modified manifest");
    let agent = AgentKind::ALL
        .into_iter()
        .find(|agent| file.filename == format!("crates/agents/src/{}/package.json", agent.as_str()))
        .context("expected an agent package manifest")?;
    Ok((agent, &file.sha))
}

fn release(text: &str) -> Result<[u32; 3]> {
    let parts = text.split('.').map(str::parse).collect::<Result<Vec<u32>, _>>()?;
    let [major, minor, patch] = <[u32; 3]>::try_from(parts).ok().context("expected a release version")?;
    ensure!(text == format!("{major}.{minor}.{patch}"), "expected a release version");
    Ok([major, minor, patch])
}

fn proposal(original: &str, proposed: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Pin {
        version: String,
    }

    let current = serde_json::from_str::<Pin>(original)?.version;
    let next = serde_json::from_str::<Pin>(proposed)?.version;
    ensure!(release(&next)? > release(&current)?, "expected a release newer than {current}");
    let expected = original.replacen(&format!(r#""version": "{current}""#), &format!(r#""version": "{next}""#), 1);
    ensure!(proposed == expected, "only the version may change");
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exactly_one_existing_agent_manifest_can_change() {
        let file =
            |path: &str, status: &str| ChangedFile { filename: path.into(), status: status.into(), sha: "blob".into() };
        for agent in AgentKind::ALL {
            let path = format!("crates/agents/src/{}/package.json", agent.as_str());
            let diff = Comparison { total_commits: 1, files: vec![file(&path, "modified")] };
            assert_eq!(package(&diff).unwrap(), (agent, "blob"));
        }
        let path = "crates/agents/src/claude/package.json";
        for (total_commits, files) in [
            (1, vec![]),
            (1, vec![file("other/package.json", "modified")]),
            (1, vec![file(path, "added")]),
            (1, vec![file(path, "modified"), file("other", "added")]),
            (2, vec![file(path, "modified")]),
        ] {
            assert!(package(&Comparison { total_commits, files }).is_err());
        }
    }

    #[test]
    fn only_a_newer_stable_version_can_change() {
        let original = r#"{"version": "2.9.8", "url": "https://publisher/2.9.8"}"#;
        let change = |version| original.replacen("2.9.8", version, 1);
        for next in ["2.9.9", "2.10.0", "3.0.0"] {
            assert_eq!(proposal(original, &change(next)).unwrap(), next);
        }
        for invalid in ["1.99.99", "2.9.8", "2.9.7", "3.0", "3.0.0-beta", "3.0.0.0", "3.0.01", "3.0.+1"] {
            assert!(proposal(original, &change(invalid)).is_err(), "{invalid}");
        }
        assert!(proposal(original, &original.replace("2.9.8", "3.0.0")).is_err());
        assert!(proposal(original, &change("3.0.0").replace("publisher", "other")).is_err());
    }
}
