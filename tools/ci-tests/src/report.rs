use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use roxmltree::Document;

// Regular CI enforces the budget in docs/standards/testing.md even when the test passes.
const LIMIT_SECONDS: f64 = 10.0;

pub(crate) enum Report {
    Check,
    Stress(&'static str),
}

impl Report {
    pub(crate) fn publish(&self, path: &Path) -> Result<()> {
        let xml = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let document = Document::parse(&xml)?;
        match self {
            Self::Check => write(&document, None, std::io::stdout().lock()),
            Self::Stress(platform) => {
                let mut summary = Vec::new();
                write(&document, Some(platform), &mut summary)?;
                std::io::stdout().write_all(&summary)?;
                if let Some(path) = std::env::var_os("GITHUB_STEP_SUMMARY") {
                    fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(&summary)?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Default)]
struct Counts {
    runs: u32,
    failures: u32,
    slow: u32,
    longest: f64,
}

type Tests<'a> = BTreeMap<(&'a str, &'a str), Counts>;

fn write(document: &Document<'_>, stress: Option<&str>, mut out: impl Write) -> Result<()> {
    let mut tests = Tests::new();
    let mut untimed = 0;
    let mut runs = 0;
    for case in document.descendants().filter(|node| node.has_tag_name("testcase")) {
        if case.children().any(|node| node.has_tag_name("skipped")) {
            continue;
        }
        // Nextest adds the iteration number to the suite name. The classname stays the same.
        let binary = case.attribute("classname").context("missing nextest binary")?;
        let test = case.attribute("name").context("missing test name")?;
        runs += 1;
        let Some(seconds) = case.attribute("time") else {
            writeln!(out, "::error::{binary} {test} has no time in the report.")?;
            untimed += 1;
            continue;
        };
        let seconds: f64 = seconds.parse().with_context(|| format!("invalid duration for {binary} {test}"))?;
        ensure!(seconds.is_finite() && seconds >= 0.0, "invalid duration for {binary} {test}");

        let counts = tests.entry((binary, test)).or_default();
        counts.runs += 1;
        if case.children().any(|node| node.has_tag_name("failure") || node.has_tag_name("error")) {
            counts.failures += 1;
        }
        if seconds > LIMIT_SECONDS {
            counts.slow += 1;
        }
        counts.longest = counts.longest.max(seconds);
    }
    ensure!(runs > 0, "no tests in the nextest report");
    if let Some(platform) = stress {
        ensure!(untimed == 0, "{untimed} tests have no time in the report");
        return summary(&tests, runs, platform, &mut out);
    }

    let mut over = 0;
    let mut slow: Vec<_> = tests.iter().filter(|(_, counts)| counts.slow > 0).collect();
    slow.sort_by(|a, b| b.1.longest.total_cmp(&a.1.longest));
    for ((binary, test), counts) in slow {
        over += counts.slow;
        writeln!(out, "::error::{binary} {test} took {:.3}s, longer than {LIMIT_SECONDS}s.", counts.longest)?;
    }
    ensure!(over == 0 && untimed == 0, "{over} of {runs} tests took longer than {LIMIT_SECONDS}s, {untimed} untimed");
    writeln!(out, "None of {runs} tests took longer than {LIMIT_SECONDS}s.")?;
    Ok(())
}

fn summary(tests: &Tests<'_>, runs: u32, platform: &str, out: &mut impl Write) -> Result<()> {
    let failures: u32 = tests.values().map(|c| c.failures).sum();
    let slow: u32 = tests.values().map(|c| c.slow).sum();
    writeln!(out, "## {platform} stress tests\n")?;
    writeln!(out, "| Tests | Executions | Failures | Over time limit |")?;
    writeln!(out, "| ---: | ---: | ---: | ---: |")?;
    writeln!(out, "| {} | {runs} | {failures} | {slow} |", tests.len())?;

    if failures > 0 {
        writeln!(out, "\n### Failed tests\n\n| Binary | Test | Failures | Rate |\n| --- | --- | ---: | ---: |")?;
        let mut failed: Vec<_> = tests.iter().filter(|(_, counts)| counts.failures > 0).collect();
        failed.sort_by_key(|(_, counts)| Reverse(counts.failures));
        for ((binary, test), counts) in failed {
            let rate = 100.0 * f64::from(counts.failures) / f64::from(counts.runs);
            writeln!(out, "| `{binary}` | `{test}` | {}/{} | {rate:.1}% |", counts.failures, counts.runs)?;
        }
    }
    if slow > 0 {
        writeln!(out, "\n### Tests over {LIMIT_SECONDS} seconds\n")?;
        writeln!(out, "| Binary | Test | Over limit | Longest |\n| --- | --- | ---: | ---: |")?;
        let mut over: Vec<_> = tests.iter().filter(|(_, counts)| counts.slow > 0).collect();
        over.sort_by_key(|(_, counts)| Reverse(counts.slow));
        for ((binary, test), counts) in over {
            writeln!(out, "| `{binary}` | `{test}` | {}/{} | {:.3}s |", counts.slow, counts.runs, counts.longest)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(xml: &str, stress: Option<&str>) -> Result<String> {
        let mut out = Vec::new();
        write(&Document::parse(xml)?, stress, &mut out)?;
        Ok(String::from_utf8(out)?)
    }

    #[test]
    fn failures_follow_the_binary_and_test_across_iterations() {
        let xml = r#"<testsuites>
            <testsuite name="one@stress-0">
                <testcase classname="one" name="start" time="0.1"><failure/></testcase>
                <testcase classname="one" name="stop" time="0.1"/>
            </testsuite>
            <testsuite name="one@stress-1">
                <testcase classname="one" name="start" time="0.1"/>
            </testsuite>
            <testsuite name="two@stress-0">
                <testcase classname="two" name="start" time="11"><error/></testcase>
                <testcase classname="two" name="stop"><skipped/></testcase>
            </testsuite>
        </testsuites>"#;

        let report = render(xml, Some("Windows")).unwrap();

        assert!(report.contains("## Windows stress tests"));
        assert!(report.contains("| 3 | 4 | 2 | 1 |"));
        assert!(report.contains("| `one` | `start` | 1/2 | 50.0% |"));
        assert!(report.contains("| `two` | `start` | 1/1 | 100.0% |"));
        assert!(report.contains("| `two` | `start` | 1/1 | 11.000s |"));
    }

    #[test]
    fn only_regular_ci_fails_a_slow_pass() {
        let xml = r#"<testsuite>
            <testcase classname="one" name="start" time="10"/>
            <testcase classname="one" name="start" time="12"/>
            <testcase classname="one" name="start" time="11"/>
        </testsuite>"#;

        let report = render(xml, Some("macOS")).unwrap();

        assert!(!report.contains("Failed tests"));
        assert!(report.contains("| `one` | `start` | 2/3 | 12.000s |"));
        let mut out = Vec::new();
        let error = write(&Document::parse(xml).unwrap(), None, &mut out).unwrap_err();
        assert!(error.to_string().contains("2 of 3 tests"));
        assert!(String::from_utf8(out).unwrap().contains("::error::one start took 12.000s"));
        assert!(render(r#"<testcase classname="one" name="start" time="10"/>"#, None).is_ok());
    }

    #[test]
    fn a_missing_or_invalid_duration_cannot_pass_the_check() {
        for xml in [
            "<testsuites/>",
            r#"<testcase classname="one" name="start"/>"#,
            r#"<testcase classname="one" name="start" time="NaN"/>"#,
        ] {
            for mode in [None, Some("Linux")] {
                assert!(render(xml, mode).is_err());
            }
        }
    }
}
