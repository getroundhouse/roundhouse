use std::path::PathBuf;

use anyhow::Context as _;
use clap::{Args, Parser, Subcommand};
use distributions::Target;

use super::app;
use crate::release;
use crate::work::Work;

#[derive(Parser)]
#[command(about = "Plan, build, package and publish Roundhouse releases")]
struct Cli {
    #[command(subcommand)]
    publishes: Publishes,
}

#[derive(Subcommand)]
enum Publishes {
    /// Print the release version of this commit.
    Version,
    /// Type-check each native release build with its own Cargo features.
    Check,
    /// Build the release binaries on the target machine and print the build stamp.
    Build {
        /// Build the independent providers and write providers.json.
        #[arg(long)]
        providers: bool,
        /// Stamp local changes with the current time.
        #[arg(long)]
        allow_dirty: bool,
        /// Directory for the programs and their metadata.
        out: PathBuf,
    },
    /// Package a native build or programs built on another runner.
    Package(crate::package::Package),
    /// Check native binaries or an extracted archive in isolation.
    Smoke(crate::smoke::SmokeTest),
    /// Print the distributions, signing and smoke checks for a release as JSON, without building or publishing.
    Plan {
        /// A target such as linux-arm64. Omit to show all targets.
        #[arg(long, value_parser = target_named)]
        target: Option<Target>,
        /// The app channel whose feed and download keys to show.
        #[arg(long, default_value = "edge", value_parser = channel_named)]
        channel: update_feed::Channel,
        #[arg(long)]
        version: String,
    },
    /// Print download and installed sizes for one packaged target as JSON.
    Sizes {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        version: String,
        /// Measure the independent provider archives.
        #[arg(long)]
        providers: bool,
    },
    /// Summarize a release workflow run and compare its packages to a previous report.
    Report(crate::report::Report),
    /// Publish a new app build for one target.
    Release {
        #[command(subcommand)]
        step: app::Release,
    },
    /// Verify the main CI and app release jobs for this exact version with GitHub CLI.
    Qualify {
        #[arg(long)]
        version: String,
    },
    /// Select and promote one app version across all supported targets.
    Promote {
        #[command(subcommand)]
        step: app::Promote,
    },
    /// Verify signed app metadata and downloads through the public host.
    CheckChannel(app::CheckChannel),
    /// A platform's list of providers, and their archives.
    Providers {
        #[command(subcommand)]
        step: super::providers::ProvidersStep,
    },
}

#[derive(Args)]
pub(super) struct Run {
    /// Target key in the feed name, such as linux-arm64.
    #[arg(long, value_parser = target_named)]
    pub(super) target: Target,
    /// The run's folder.
    #[arg(long)]
    pub(super) work: PathBuf,
}

impl Run {
    pub(super) fn work(self) -> Work {
        Work::new(self.work, self.target, update_feed::KEY)
    }
}

pub(super) fn channel_named(name: &str) -> anyhow::Result<update_feed::Channel> {
    use update_feed::Channel;
    Channel::ALL.into_iter().find(|channel| channel.name() == name).with_context(|| {
        format!("unknown app channel {name:?}, choose one of {}", Channel::ALL.map(Channel::name).join(", "))
    })
}

pub(crate) fn target_named(name: &str) -> anyhow::Result<Target> {
    Target::named(name).with_context(|| {
        let names = Target::ALL.map(Target::name).join(", ");
        format!("{name:?} isn't a release target. Choose one of {names}")
    })
}

pub(crate) fn run() -> anyhow::Result<()> {
    // A release has up to four large uploads. Bound the buffers even on runners with many cores.
    rayon::ThreadPoolBuilder::new().num_threads(4).build_global()?;
    match Cli::parse().publishes {
        Publishes::Package(args) => args.run(),
        Publishes::Smoke(args) => args.run(),
        Publishes::Version => {
            println!("{}", distributions::version(std::path::Path::new("."))?);
            Ok(())
        }
        Publishes::Check => crate::build::check(),
        Publishes::Build { providers, allow_dirty, out } => {
            let stamp = crate::build::Stamp::read(allow_dirty)?;
            crate::build::build(&stamp, &out, providers)?;
            println!("{}", stamp.build);
            Ok(())
        }
        Publishes::Plan { target, version, channel } => {
            release::parse_version(&version)?;

            let plans: Vec<_> = Target::ALL
                .into_iter()
                .filter(|candidate| target.is_none_or(|only| only == *candidate))
                .map(|target| target.app_on(&version, channel))
                .collect();
            println!("{}", serde_json::to_string_pretty(&plans)?);
            Ok(())
        }
        Publishes::Sizes { run, version, providers } => {
            crate::report::sizes(&run.work, run.target, &version, providers)
        }
        Publishes::Report(args) => args.run(),
        Publishes::Release { step } => step.run(),
        Publishes::Qualify { version } => crate::qualify::run(&version),
        Publishes::Promote { step } => step.run(),
        Publishes::CheckChannel(check) => check.run(),
        Publishes::Providers { step } => super::providers::run(step),
    }
}

pub(super) fn environment(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

pub(super) fn sign_metadata(files: &[PathBuf]) -> anyhow::Result<()> {
    let pem = environment("FEED_SIGNING_KEY").context("set FEED_SIGNING_KEY to the private PEM key")?;
    crate::sign::sign(files, &pem, update_feed::KEY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_edge_accepts_new_builds_and_only_stable_accepts_promotions() {
        for name in ["edge", "stable", "beta", "current", "linux-arm64"] {
            let parse = |args: &[&str]| {
                Cli::try_parse_from(["rh"].into_iter().chain(args.iter().copied()).chain([
                    "--work",
                    "work",
                    "--version",
                    "0.1.42",
                ]))
                .is_ok()
            };
            assert_eq!(
                parse(&["release", "upload", "--target", "linux-arm64", "--store", "store", "--channel", name]),
                name == "edge"
            );
            assert_eq!(
                parse(&["promote", "prepare", "--from", "edge", "--to", name, "--store", "store"]),
                name == "stable"
            );
            assert_eq!(parse(&["promote", "merge", "--to", name]), name == "stable");
            assert_eq!(parse(&["promote", "resume", "--to", name, "--store", "store"]), name == "stable");
            assert_eq!(parse(&["check-channel", "--channel", name]), matches!(name, "edge" | "stable"));
        }
    }

    #[test]
    fn a_rehearsal_cannot_sign_or_write_to_a_store() {
        let parse = |extra: &[&str]| {
            let options = ["--target", "macos-arm64", "--channel", "edge", "--version", "0.1.2550"];
            let paths = ["--work", "work", "--floors", "floors.json"];
            let args = ["rh", "release", "rehearse"].into_iter().chain(options).chain(paths);
            Cli::try_parse_from(args.chain(extra.iter().copied())).is_ok()
        };
        assert!(parse(&[]));
        assert!(!parse(&["--sign"]));
        assert!(!parse(&["--store", "bucket"]));
    }

    #[test]
    fn promotion_requires_both_channels_and_has_no_target_override() {
        let prepare = |args: &[&str]| {
            Cli::try_parse_from(
                ["rh", "promote", "prepare", "--store", "store", "--work", "work"]
                    .into_iter()
                    .chain(args.iter().copied()),
            )
            .is_ok()
        };
        assert!(!prepare(&["--to", "stable"]));
        assert!(!prepare(&["--from", "edge"]));
        assert!(!prepare(&["--from", "edge", "--to", "stable", "--target", "linux-arm64"]));
    }

    #[test]
    fn every_command_uses_the_same_set_of_release_targets() {
        for name in ["linux-arm64", "osx", "edge", "beta", "stable", "linux-x64"] {
            let valid = Target::named(name).is_some();
            for args in [
                vec!["plan", "--version", "0.1.42"],
                vec!["package"],
                vec!["sizes", "--work", "work", "--version", "0.1.42"],
                vec!["check-channel", "--channel", "edge", "--version", "0.1.42", "--work", "work"],
                vec!["providers", "read", "--work", "work", "--store", "store"],
            ] {
                let parsed = Cli::try_parse_from(["rh"].into_iter().chain(args).chain(["--target", name]));
                assert_eq!(parsed.is_ok(), valid, "{name}");
            }
        }
    }
}
