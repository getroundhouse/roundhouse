use std::env;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use jiff::Span;

use crate::build::Profile;
use crate::history::{self, BUDGET_BYTES, Night, OBSERVATIONS, Ranking};

pub(crate) fn publish(output: &Path, previous: Option<&Path>) -> Result<()> {
    let profile = read(&output.join("profile.json"))?;
    let history = previous.map(|dir| read(&dir.join("history.json"))).transpose()?.unwrap_or_default();
    let scheduled = env::var("GITHUB_EVENT_NAME")? == "schedule";
    let repo = format!("{}/{}", env::var("GITHUB_SERVER_URL")?, env::var("GITHUB_REPOSITORY")?);
    let report = compare(profile, history, scheduled, &repo)?;
    fs::write(env::var("GITHUB_STEP_SUMMARY")?, report.summary).context("writing the Actions summary")?;
    if let Some(history) = report.history {
        fs::write(output.join("history.json"), serde_json::to_vec(&history)?).context("writing history.json")?;
    }
    if let Some(issue) = report.issue {
        let mut file =
            OpenOptions::new().append(true).open(env::var("GITHUB_OUTPUT")?).context("opening GITHUB_OUTPUT")?;
        writeln!(file, "issue={}", serde_json::to_string(&issue)?).context("writing issue details")?;
    }
    Ok(())
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let data = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(&data).with_context(|| format!("parsing {}", path.display()))
}

struct Report {
    summary: String,
    history: Option<Vec<Night>>,
    issue: Option<String>,
}

fn compare(profile: Profile, mut previous: Vec<Night>, scheduled: bool, repo: &str) -> Result<Report> {
    if scheduled {
        previous.retain(|night| night.run.date < profile.run.date);
    }
    let targets = history::largest(&profile.units, true);
    let dependencies = history::largest(&profile.units, false);
    let current = Night::new(profile.run, &targets, &previous);
    let summary = summary(&current, &previous, &targets, &dependencies, scheduled)?;
    if !scheduled {
        return Ok(Report { summary, history: None, issue: None });
    }
    let issue = if current.should_notify(&previous)
        && let Some(last) = previous.last()
    {
        Some(issue_body(&current, last, &targets, repo)?)
    } else {
        None
    };
    previous.drain(..previous.len().saturating_sub(30));
    previous.push(current);
    Ok(Report { summary, history: Some(previous), issue })
}

fn gib(bytes: u64) -> String {
    const GIB: u128 = 1024 * 1024 * 1024;
    let hundredths = (u128::from(bytes) * 100 + GIB / 2) / GIB;
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

fn sample(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "—".to_owned(), gib)
}

fn summary(
    current: &Night,
    history: &[Night],
    targets: &Ranking<'_>,
    dependencies: &Ranking<'_>,
    scheduled: bool,
) -> Result<String> {
    let mut text = String::from("## Clean Linux ARM64 test build\n\n");
    if !scheduled {
        writeln!(text, "Comparison only. This run leaves the nightly history and issues unchanged.")?;
    } else if history.len() < OBSERVATIONS {
        writeln!(
            text,
            "Collecting a baseline. {} of {OBSERVATIONS} nights recorded. No issue will open.",
            history.len() + 1
        )?;
    } else {
        writeln!(text, "Two consecutive observations confirm a regression. Memory readings never block a PR.")?;
    }
    let ago = |days| {
        let date = current.run.date.checked_sub(Span::new().days(days)).ok()?;
        history.iter().find(|n| n.run.date == date)
    };
    let refs = [history.last(), ago(7), ago(30)];
    build_table(&mut text, current, refs)?;
    writeln!(text, "\n### Largest workspace compilations\n")?;
    writeln!(
        text,
        "Memory in GiB. Cargo includes linking. Samples can miss brief peaks. A dash means no matching measurement.\n"
    )?;
    writeln!(text, "| Target | Cargo | rustc | mold | Previous | 7 days | 30 days | Time | Review |")?;
    writeln!(text, "|---|---:|---:|---:|---:|---:|---:|---:|---|")?;
    for (index, (name, row)) in targets.iter().enumerate() {
        if index >= 10 && row.peak_bytes <= BUDGET_BYTES {
            break;
        }
        let notice = match current.flags.get(name) {
            Some(flag) if scheduled && flag.confirmed => "Confirmed",
            Some(_) => "Investigate",
            None if row.peak_bytes > BUDGET_BYTES => "Over budget",
            None => "",
        };
        let past = refs.map(|night| sample(night.and_then(|n| n.peaks.get(name)).copied())).join(" | ");
        writeln!(
            text,
            "| `{name}` | {} | {} | {} | {past} | {:.1} s | {notice} |",
            gib(row.peak_bytes),
            sample(row.samples.rustc_bytes),
            sample(row.samples.mold_bytes),
            row.seconds
        )?;
    }
    if !dependencies.is_empty() {
        writeln!(text, "\n### Largest dependencies\n")?;
        for (name, row) in dependencies.iter().take(5) {
            writeln!(text, "- `{name}` used {} GiB and took {:.1} s.", gib(row.peak_bytes), row.seconds)?;
        }
    }
    Ok(text)
}

fn build_table(text: &mut String, current: &Night, refs: [Option<&Night>; 3]) -> Result<()> {
    writeln!(text, "\n| Run | Date | Commit | Time | Peak anonymous memory | Targets over 2 GiB | Toolchain |")?;
    writeln!(text, "|---|---|---|---:|---:|---:|---|")?;
    for (label, night) in [("Current", Some(current)), ("Previous", refs[0]), ("7 days", refs[1]), ("30 days", refs[2])]
    {
        if let Some(night) = night {
            let run = &night.run;
            let count = night.peaks.values().filter(|&&peak| peak > BUDGET_BYTES).count();
            writeln!(
                text,
                "| {label} | {} | `{:.9}` | {:.1} s | {} GiB | {count} | `{:.10}` |",
                run.date,
                run.sha,
                run.seconds,
                gib(run.anonymous_bytes),
                run.toolchain
            )?;
        }
    }
    if refs[0].is_some_and(|last| current.run.toolchain != last.run.toolchain) {
        writeln!(
            text,
            "\n**The toolchain changed.** Check the artifact versions before attributing a change to code."
        )?;
    }
    Ok(())
}

fn issue_body(current: &Night, last: &Night, targets: &Ranking<'_>, repo: &str) -> Result<String> {
    let mut text =
        String::from("These workspace targets exceeded the build memory budget on two successive scheduled runs.\n");
    writeln!(
        text,
        "Check whether the compiler or linker drove the peak and compare whole-build memory after the fix.\n"
    )?;
    writeln!(text, "| Target | Reference | Previous | Current | rustc | mold | Changes since the last normal run |")?;
    writeln!(text, "|---|---:|---:|---:|---:|---:|---|")?;
    for (name, row) in targets {
        let Some(flag) = current.flags.get(name).filter(|f| f.confirmed) else { continue };
        let reference = if flag.reference_bytes == 0 { "New target".into() } else { gib(flag.reference_bytes) };
        let changes = format!("[Compare]({repo}/compare/{}...{})", flag.before, current.run.sha);
        writeln!(
            text,
            "| `{name}` | {reference} | {} | {} | {} | {} | {changes} |",
            sample(last.peaks.get(name).copied()),
            gib(row.peak_bytes),
            sample(row.samples.rustc_bytes),
            sample(row.samples.mold_bytes)
        )?;
    }
    writeln!(text, "\nAll figures are GiB. A dash means the sampler could not attribute a peak.")?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn profile(day: i32, peak: u64) -> Profile {
        let date = jiff::civil::date(2026, 1, 1).checked_add(Span::new().days(day)).unwrap();
        let units = [("app", peak), ("dep", 8 * GIB)].map(|(name, bytes)| {
            json!({
                "package":name, "version":"1","target":name,"kind":"lib","mode":"test","features":[],
                "workspace":name=="app","peak":bytes,"rustc":bytes,"mold":null,"seconds":12
            })
        });
        serde_json::from_value(json!({
            "date":date,"sha":format!("{day:040x}"),"seconds":45,"anonymous":7*GIB,"toolchain":"compiler",
            "versions":{},"units":units
        }))
        .unwrap()
    }

    #[derive(Default)]
    struct Builds(Vec<Night>);

    impl Builds {
        fn run(&mut self, day: i32, peak: u64, scheduled: bool) -> Report {
            let previous = serde_json::from_slice(&serde_json::to_vec(&self.0).unwrap()).unwrap();
            let mut report = compare(profile(day, peak), previous, scheduled, "https://example.org/org/repo").unwrap();
            if scheduled {
                self.0 = report.history.take().unwrap();
            } else {
                assert!(report.history.is_none());
            }
            report
        }
    }

    #[test]
    fn a_sustained_increase_waits_fourteen_nights_then_reports_once() {
        let mut builds = Builds::default();
        for day in 0..14 {
            let peak = if day < 5 { 3 * GIB } else { 4 * GIB };
            assert!(builds.run(day, peak, true).issue.is_none());
        }
        let confirmed = builds.run(14, 4 * GIB, true);
        assert!(confirmed.summary.contains("Confirmed"));
        let issue = confirmed.issue.unwrap();
        assert!(issue.contains("app unit tests"));
        assert!(!issue.contains("dep unit tests"));
        assert!(issue.contains("3.00 | 4.00 | 4.00"));
        assert!(issue.contains(&format!("/compare/{:040x}...{:040x}", 4, 14)));
        assert!(builds.run(15, 4 * GIB, true).issue.is_none());
    }

    #[test]
    fn a_spike_recovers_and_pr_or_manual_builds_never_confirm_or_publish() {
        let mut builds = Builds::default();
        for day in 0..30 {
            builds.run(day, GIB, true);
        }
        let summary = builds.run(30, GIB, true).summary;
        assert!(summary.contains("2026-01-24"));
        assert!(summary.contains("2026-01-01"));
        assert!(summary.contains("dep unit tests"));
        assert!(builds.run(31, 3 * GIB, true).issue.is_none());
        let comparison = builds.run(32, 3 * GIB, false);
        assert!(comparison.summary.contains("Comparison only"));
        assert!(!comparison.summary.contains("Confirmed"));
        assert!(comparison.issue.is_none());
        assert!(builds.run(32, GIB, true).issue.is_none());
        assert!(builds.run(33, 3 * GIB, true).issue.is_none());
        let issue = builds.run(34, 3 * GIB, true).issue.unwrap();
        assert!(issue.contains("app unit tests"));
        assert_eq!(builds.0.len(), 31);
    }
}
