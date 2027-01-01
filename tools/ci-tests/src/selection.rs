use anyhow::Result;
use cargo_metadata::Package;
use clap::{Args, ValueEnum};

use crate::macos;

#[derive(Args)]
pub(crate) struct Selection {
    pub(crate) suite: Suite,
    /// Narrow the platform's tests with a nextest filterset.
    #[arg(long, default_value = "")]
    pub(crate) filter: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub(crate) enum Suite {
    Linux,
    Macos,
    Windows,
    /// Separate, ignored Mac tests that open applications.
    MacosApps,
}

impl Suite {
    pub(crate) fn profile(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::MacosApps => "macos-apps",
        }
    }
}

// Some workspace test targets need Unix. Only packages tested in full also run their doctests.
const WINDOWS_WHOLE: &[&str] =
    &["device-key", "process", "private-files", "protocol", "terminal-state", "video", "libvpx-build", "browser"];
const WINDOWS_FILTER: &str = "not (package(agents-managed) | package(daemon))
    | binary_id(=agents-managed::contracts)
    | (binary_id(=daemon::e2e) & (
        test(dialing::) | test(carrying_on::) | test(disconnected::) | test(dropped::)
        | test(misbehaving_worker::) | test(worker_state::)
        | test(environment::a_setup_script_on_windows_runs_in_gits_bash)
    ))";

impl Selection {
    pub(crate) fn nextest_args(&self, packages: &[Package]) -> Result<Vec<String>> {
        let mut args = vec!["--locked".into(), "--profile".into(), self.suite.profile().into()];
        let mut filter = match self.suite {
            Suite::Linux => {
                args.push("--workspace".into());
                "all()".into()
            }
            Suite::Macos | Suite::MacosApps => {
                let tests = macos::Tests::from_workspace(packages)?;
                for package in tests.packages() {
                    args.extend(["-p".into(), package.into()]);
                }
                if self.suite == Suite::MacosApps {
                    args.extend(["--run-ignored".into(), "only".into()]);
                    "binary_id(=daemon::e2e) & test(/^computer::/)".into()
                } else {
                    tests.filterset()
                }
            }
            Suite::Windows => {
                for package in WINDOWS_WHOLE.iter().copied().chain(["agents-managed", "daemon"]) {
                    args.extend(["-p".into(), package.into()]);
                }
                WINDOWS_FILTER.into()
            }
        };
        if !self.filter.is_empty() {
            filter = format!("({filter}) & ({})", self.filter);
        }
        args.push(format!("--filterset={filter}"));
        Ok(args)
    }

    pub(crate) fn doctests(&self) -> &'static [&'static str] {
        if self.suite == Suite::Windows && self.filter.is_empty() { WINDOWS_WHOLE } else { &[] }
    }
}
