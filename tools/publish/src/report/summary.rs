use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use anyhow::{Context as _, ensure};
use clap::Args;
use distributions::Target;
use serde::{Deserialize, Serialize};

use super::sizes::{PackageSize, Sizes};
use crate::release::parse_version;

#[derive(Args)]
pub(crate) struct Report {
    /// JSON from the report job's needs context.
    #[arg(long)]
    needs: PathBuf,
    /// Earlier successful release's report.json, if available.
    #[arg(long)]
    previous: Option<PathBuf>,
    /// Directory for report.json and the Markdown summary.
    #[arg(long)]
    out: PathBuf,
}

#[derive(Deserialize)]
pub(super) struct JobResult {
    #[serde(default)]
    outputs: BTreeMap<String, String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Status {
    release: Option<String>,
    providers: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Summary {
    version: Option<String>,
    sizes: BTreeMap<String, Vec<PackageSize>>,
    status: BTreeMap<String, Status>,
}

impl Report {
    pub(crate) fn run(self) -> anyhow::Result<()> {
        let needs = serde_json::from_slice(&fs::read(self.needs)?)?;
        let report = Summary::collect(needs)?;
        let previous = self.previous.and_then(|path| {
            let read = || -> anyhow::Result<Summary> { Ok(serde_json::from_slice(&fs::read(path)?)?) };
            read().map_err(|error| eprintln!("Can't read the previous report. {error:#}")).ok()
        });
        fs::create_dir_all(&self.out)?;
        fs::write(self.out.join("report.json"), serde_json::to_vec_pretty(&report)?)?;
        fs::write(self.out.join("report.md"), report.markdown(previous.as_ref())?)?;
        Ok(())
    }
}

impl Summary {
    pub(super) fn collect(needs: BTreeMap<String, JobResult>) -> anyhow::Result<Self> {
        let mut report = Self::default();
        for (job, result) in needs {
            for (name, value) in result.outputs {
                if value.is_empty() {
                    continue;
                }
                if let Some(target) = name.strip_prefix("state-") {
                    crate::cli::target_named(target)?;
                    let status = report.status.entry(target.into()).or_default();
                    if job == "publish-providers" {
                        status.providers = Some(value);
                    } else {
                        status.release = Some(value);
                    }
                } else if Target::named(&name).is_some() {
                    let sizes: Sizes = serde_json::from_str(&value).with_context(|| format!("reading {job} {name}"))?;
                    ensure!(name == sizes.target, "wrong target for {job} {name}");
                    parse_version(&sizes.version)?;
                    ensure!(report.version.get_or_insert(sizes.version.clone()) == &sizes.version, "mixed versions");
                    report.sizes.entry(name).or_default().extend(sizes.files);
                }
            }
        }
        Ok(report)
    }

    pub(super) fn markdown(&self, previous: Option<&Self>) -> anyhow::Result<String> {
        let mut text = String::new();
        writeln!(text, "## Release {}", self.version.as_deref().unwrap_or("workflow"))?;
        self.package_table(&mut text, previous)?;
        if !self.status.is_empty() {
            writeln!(text, "\n### Status\n")?;
            writeln!(text, "| Target | App | Providers |")?;
            writeln!(text, "| --- | --- | --- |")?;
            for (target, status) in &self.status {
                let app = status.release.as_deref().unwrap_or("—");
                let providers = status.providers.as_deref().unwrap_or("—");
                writeln!(text, "| {target} | {app} | {providers} |")?;
            }
        }
        Ok(text)
    }

    fn package_table(&self, text: &mut String, previous: Option<&Self>) -> anyhow::Result<()> {
        writeln!(text, "\n### Package sizes in MiB\n")?;
        if self.sizes.is_empty() {
            writeln!(text, "No packages measured.")?;
            return Ok(());
        }
        let baseline = previous.filter(|old| {
            old.version
                .as_deref()
                .and_then(|version| parse_version(version).ok())
                .zip(self.version.as_deref().and_then(|version| parse_version(version).ok()))
                .is_some_and(|(then, now)| then < now)
        });
        if let Some(version) = baseline.and_then(|old| old.version.as_deref()) {
            writeln!(text, "Changes from {version}.\n")?;
        } else {
            writeln!(text, "No earlier release for comparison.\n")?;
        }
        writeln!(text, "| Target | Package | Download | Change | Installed | Change |")?;
        writeln!(text, "| --- | --- | ---: | ---: | ---: | ---: |")?;
        for (target, files) in &self.sizes {
            for file in files {
                let before = baseline
                    .and_then(|old| old.sizes.get(target))
                    .and_then(|files| files.iter().find(|f| f.kind == file.kind));
                writeln!(
                    text,
                    "| {target} | {} | {} | {} | {} | {} |",
                    file.kind,
                    mib(file.download_bytes),
                    change(Some(file.download_bytes), before.map(|f| f.download_bytes)),
                    file.installed_bytes.map_or_else(|| "—".into(), mib),
                    change(file.installed_bytes, before.and_then(|f| f.installed_bytes))
                )?;
            }
        }
        writeln!(
            text,
            "\nInstalled counts regular files or the AppImage itself. Setup and update downloads share the desktop payload."
        )?;
        Ok(())
    }
}

fn mib(bytes: u64) -> String {
    let hundredths = (u128::from(bytes) * 100 + 524_288) / 1_048_576;
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

fn change(now: Option<u64>, before: Option<u64>) -> String {
    let Some((now, before)) = now.zip(before) else { return "—".into() };
    let sign = match now.cmp(&before) {
        std::cmp::Ordering::Equal => return "0".into(),
        std::cmp::Ordering::Less => "−",
        std::cmp::Ordering::Greater => "+",
    };
    let amount = mib(now.abs_diff(before));
    if amount == "0.00" { format!("{sign}<0.01") } else { format!("{sign}{amount}") }
}
