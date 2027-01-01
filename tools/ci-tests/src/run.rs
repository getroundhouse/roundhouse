use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, ExitCode, ExitStatus};

use anyhow::{Context as _, Result};
use cargo_metadata::{MetadataCommand, Package};
use clap::Parser;

use crate::report::Report;
use crate::selection::{Selection, Suite};

#[derive(Parser)]
#[command(about = "Run the CI selection for a platform using the local toolchain")]
pub(crate) enum CommandLine {
    /// Build the selected test binaries without running them.
    Build(Selection),
    /// List the selected tests without running them.
    List(Selection),
    /// Run once, or repeat the selection and summarize failures.
    Run {
        #[command(flatten)]
        selection: Selection,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=100))]
        repetitions: u8,
    },
}

struct Plan {
    nextest: Command,
    doctests: Option<Command>,
    report: Option<Report>,
}

impl CommandLine {
    pub(crate) fn execute(&self) -> Result<ExitCode> {
        let metadata = MetadataCommand::new().no_deps().other_options(["--locked".to_string()]).exec()?;
        let path = metadata.target_directory.join("nextest").join(self.selection().suite.profile()).join("junit.xml");
        self.plan(&metadata.packages)?.execute(path.as_std_path())
    }

    fn selection(&self) -> &Selection {
        match self {
            Self::Build(selection) | Self::List(selection) | Self::Run { selection, .. } => selection,
        }
    }

    fn plan(&self, packages: &[Package]) -> Result<Plan> {
        let selection = self.selection();
        let list = matches!(self, Self::List(_));
        let mut nextest = Command::new("cargo");
        nextest.args(["nextest", if list { "list" } else { "run" }]).args(selection.nextest_args(packages)?);

        let report = match self {
            Self::Build(_) => {
                nextest.arg("--no-run");
                return Ok(Plan { nextest, doctests: None, report: None });
            }
            Self::List(_) => None,
            Self::Run { repetitions: 1, .. } => match selection.suite {
                Suite::Linux | Suite::Macos => Some(Report::Check),
                Suite::Windows | Suite::MacosApps => None,
            },
            Self::Run { repetitions, .. } => {
                let platform = match selection.suite {
                    Suite::Linux => "Linux",
                    Suite::Macos => "macOS",
                    Suite::Windows => "Windows",
                    Suite::MacosApps => anyhow::bail!("stress runs exclude the tests that open apps"),
                };
                nextest.arg("--stress-count").arg(repetitions.to_string());
                nextest.args(["--no-tests", "fail", "--status-level", "fail"]);
                return Ok(Plan { nextest, doctests: None, report: Some(Report::Stress(platform)) });
            }
        };

        // Nextest skips doctests. Windows CI covers them for the packages it tests in full.
        let packages = selection.doctests();
        let doctests = (!packages.is_empty()).then(|| {
            let mut cargo = Command::new("cargo");
            cargo.args(["test", "--locked", "--doc"]);
            for package in packages {
                cargo.args(["-p", package]);
            }
            if list {
                cargo.args(["--", "--list"]);
            }
            cargo
        });
        Ok(Plan { nextest, doctests, report })
    }
}

impl Plan {
    fn execute(mut self, path: &Path) -> Result<ExitCode> {
        // A restored build or sticky disk can hold a previous run's report.
        if self.report.is_some()
            && let Err(error) = fs::remove_file(path)
            && error.kind() != ErrorKind::NotFound
        {
            return Err(error).with_context(|| format!("removing {}", path.display()));
        }

        let status = self.nextest.status().context("running cargo nextest")?;
        // A test failure still produces a useful report. A build or filter error can leave none.
        if let Some(report) = self.report
            && (status.success() || path.try_exists()?)
        {
            report.publish(path)?;
        }
        if status.success()
            && let Some(mut doctests) = self.doctests
        {
            return Ok(exit_code(doctests.status().context("running cargo test --doc")?));
        }
        Ok(exit_code(status))
    }
}

fn exit_code(status: ExitStatus) -> ExitCode {
    status.code().and_then(|code| u8::try_from(code).ok()).map_or(ExitCode::FAILURE, ExitCode::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(args: &[&str]) -> Plan {
        CommandLine::try_parse_from(["ci-tests"].into_iter().chain(args.iter().copied())).unwrap().plan(&[]).unwrap()
    }

    fn args(command: &Command) -> Vec<&str> {
        command.get_args().map(|arg| arg.to_str().unwrap()).collect()
    }

    #[test]
    fn building_listing_and_repeating_use_the_same_nextest_selection() {
        for suite in ["linux", "macos", "windows"] {
            let regular = plan(&["run", suite]);
            let run = args(&regular.nextest);
            let build = plan(&["build", suite]);
            let list = plan(&["list", suite]);
            let stress = plan(&["run", suite, "--repetitions", "20"]);

            assert_eq!(args(&list.nextest)[2..], run[2..]);
            assert!(args(&build.nextest).starts_with(&run));
            assert!(args(&build.nextest).ends_with(&["--no-run"]));
            assert!(args(&stress.nextest).starts_with(&run));
            assert!(args(&stress.nextest).windows(2).any(|pair| pair == ["--stress-count", "20"]));
            assert!(build.report.is_none() && list.report.is_none());
            assert!(matches!(stress.report, Some(Report::Stress(_))));
            assert!(build.doctests.is_none() && stress.doctests.is_none());
        }
    }

    #[test]
    fn a_filter_union_can_only_narrow_the_platforms_selection() {
        for suite in ["linux", "macos", "windows"] {
            let regular = plan(&["run", suite]);
            let selection =
                args(&regular.nextest).into_iter().find_map(|arg| arg.strip_prefix("--filterset=")).unwrap();
            let filter = "test(first) | test(second)";
            let filtered = plan(&["run", suite, "--filter", filter, "--repetitions", "2"]);
            let expected = format!("--filterset=({selection}) & ({filter})");
            assert!(args(&filtered.nextest).contains(&expected.as_str()));
        }
    }

    #[test]
    fn windows_only_runs_doctests_for_whole_packages_and_an_unfiltered_run() {
        let regular = plan(&["run", "windows"]);
        let listed = plan(&["list", "windows"]);
        let docs = args(regular.doctests.as_ref().unwrap());

        assert!(docs.contains(&"protocol") && docs.contains(&"browser"));
        assert!(!docs.contains(&"daemon") && !docs.contains(&"agents-managed"));
        assert!(args(listed.doctests.as_ref().unwrap()).ends_with(&["--", "--list"]));
        assert!(plan(&["run", "windows", "--filter", "package(protocol)"]).doctests.is_none());
    }

    #[test]
    fn mac_runs_build_the_same_packages_but_only_the_app_run_selects_ignored_tests() {
        fn packages(plan: &Plan) -> Vec<&str> {
            args(&plan.nextest).windows(2).filter(|pair| pair[0] == "-p").map(|pair| pair[1]).collect()
        }

        let mac = plan(&["run", "macos"]);
        let apps = plan(&["run", "macos-apps"]);
        for plan in [&mac, &apps] {
            assert!(!args(&plan.nextest).contains(&"--workspace"));
            assert!(packages(plan).contains(&"desktop"));
        }
        assert_eq!(packages(&mac), packages(&apps));
        assert!(matches!(mac.report, Some(Report::Check)));
        assert!(!args(&mac.nextest).contains(&"--run-ignored"));
        assert!(args(&mac.nextest).iter().any(|arg| arg.contains("not test(/^gallery::/)")));
        assert!(args(&apps.nextest).windows(2).any(|pair| pair == ["--run-ignored", "only"]));
        assert!(apps.report.is_none());
    }

    #[test]
    fn repetition_counts_are_bounded() {
        for (value, valid) in [("0", false), ("1", true), ("100", true), ("101", false), ("infinite", false)] {
            let args = ["ci-tests", "run", "linux", "--repetitions", value];
            assert_eq!(CommandLine::try_parse_from(args).is_ok(), valid);
        }
    }
}
