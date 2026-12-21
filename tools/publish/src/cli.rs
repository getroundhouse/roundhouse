use std::path::PathBuf;

use anyhow::Context as _;
use clap::{Args, Parser, Subcommand};
use distributions::Target;

use crate::checking::Host;
use crate::work::Work;
use crate::{built, checking, providers, release, store};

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
    /// A platform's release, as an update: its packages, its feed, and what people download.
    Release {
        #[command(subcommand)]
        step: ReleaseStep,
    },
    /// A platform's list of providers, and their archives.
    Providers {
        #[command(subcommand)]
        step: ProvidersStep,
    },
}

#[derive(Subcommand)]
enum ReleaseStep {
    /// Read the published feed, once its signature matches, and print `published`, `built` or `new`.
    Prepare {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        store: String,
        #[arg(long)]
        version: String,
    },
    /// Write the feed and all supporting metadata for this target.
    Merge {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        version: String,
        /// Keep the latest releases in addition to required upgrade steps.
        #[arg(long, default_value_t = 10)]
        keep: usize,
        /// Both update floors from the native build.
        #[arg(long)]
        floors: PathBuf,
        /// Sign the generated files with `FEED_SIGNING_KEY`.
        #[arg(long)]
        sign: bool,
    },
    /// Upload the release's packages and the signed feed.
    Upload {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        store: String,
        #[arg(long)]
        version: String,
    },
    /// Check what apps read.
    Check {
        #[command(flatten)]
        run: Run,
        #[arg(long, default_value = update_feed::URL)]
        url: String,
        #[arg(long)]
        version: String,
    },
}

#[derive(Subcommand)]
enum ProvidersStep {
    /// Verify the provider list and finish any interrupted publication before preparing the next list.
    Read {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        store: String,
    },
    /// Write the list to sign, and print its path.
    List {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        version: String,
        /// What `cargo rh build --providers` wrote of the build's providers.
        #[arg(long)]
        built: PathBuf,
        /// Sign the generated list with `FEED_SIGNING_KEY`.
        #[arg(long)]
        sign: bool,
    },
    /// Upload the release's providers and the signed list.
    Upload {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        store: String,
        #[arg(long)]
        version: String,
    },
    /// Check what hubs read.
    Check {
        #[command(flatten)]
        run: Run,
        #[arg(long, default_value = update_feed::URL)]
        url: String,
        #[arg(long)]
        version: String,
    },
}

#[derive(Args)]
struct Run {
    /// Target key in the feed name, such as linux-arm64.
    #[arg(long, value_parser = target_named)]
    target: Target,
    /// The run's folder.
    #[arg(long)]
    work: PathBuf,
}

impl Run {
    fn work(self) -> Work {
        Work::new(self.work, self.target, update_feed::KEY)
    }

    fn release(self) -> release::Run {
        release::Run { dir: self.work, target: self.target, key: update_feed::KEY }
    }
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
        Publishes::Plan { target, version } => {
            release::parse_version(&version)?;

            let plans: Vec<_> = Target::ALL
                .into_iter()
                .filter(|candidate| target.is_none_or(|only| only == *candidate))
                .map(|target| target.plan(&version))
                .collect();
            println!("{}", serde_json::to_string_pretty(&plans)?);
            Ok(())
        }
        Publishes::Sizes { run, version, providers } => {
            crate::report::sizes(&run.work, run.target, &version, providers)
        }
        Publishes::Report(args) => args.run(),
        Publishes::Release { step } => run_release(step),
        Publishes::Providers { step } => run_providers(step),
    }
}

fn environment(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn sign_metadata(files: &[PathBuf]) -> anyhow::Result<()> {
    let pem = environment("FEED_SIGNING_KEY").context("set FEED_SIGNING_KEY to the private PEM key")?;
    crate::sign::sign(files, &pem, update_feed::KEY)
}

fn run_release(step: ReleaseStep) -> anyhow::Result<()> {
    match step {
        ReleaseStep::Prepare { run, store, version } => {
            let found = release::prepare(store::open(&store, &environment)?.as_ref(), &run.release(), &version)?;
            println!("{found}");
        }
        ReleaseStep::Merge { run, version, keep, floors, sign } => {
            let floors = release::Floors::read(&floors)?;
            let files = release::metadata(&run.release(), &version, keep, &floors)?;
            if sign {
                sign_metadata(&files)?;
            }
            for path in files {
                println!("{}", path.display());
            }
        }
        ReleaseStep::Upload { run, store, version } => {
            release::upload(store::open(&store, &environment)?.as_ref(), &run.release(), &version)?;
        }
        ReleaseStep::Check { run, url, version } => {
            let host = Host::new(&url, checking::TRIES, checking::BETWEEN);
            println!("{}", release::check(&host, &run.release(), &version)?.join("\n"));
        }
    }
    Ok(())
}

fn run_providers(step: ProvidersStep) -> anyhow::Result<()> {
    match step {
        ProvidersStep::Read { run, store } => {
            let listed = providers::read(store::open(&store, &environment)?.as_ref(), &run.work())?;
            println!("{listed} listed");
        }
        ProvidersStep::List { run, version, built: said, sign } => {
            if let Some(path) = providers::list(&run.work(), &version, &built::read(&said)?)? {
                if sign {
                    sign_metadata(std::slice::from_ref(&path))?;
                }
                println!("{}", path.display());
            }
        }
        ProvidersStep::Upload { run, store, version } => {
            providers::upload(store::open(&store, &environment)?.as_ref(), &run.work(), &version)?;
        }
        ProvidersStep::Check { run, url, version } => {
            let served = checking::check(&url, &run.work(), &version, checking::TRIES, checking::BETWEEN)?;
            println!("{}", served.join("\n"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_uses_the_same_set_of_release_targets() {
        for name in ["linux-arm64", "osx", "edge", "beta", "stable", "linux-x64"] {
            let valid = Target::named(name).is_some();
            for args in [
                vec!["plan", "--version", "0.1.42"],
                vec!["package"],
                vec!["sizes", "--work", "work", "--version", "0.1.42"],
                vec!["release", "check", "--version", "0.1.42", "--work", "work"],
                vec!["providers", "read", "--work", "work", "--store", "store"],
            ] {
                let parsed = Cli::try_parse_from(["rh"].into_iter().chain(args).chain(["--target", name]));
                assert_eq!(parsed.is_ok(), valid, "{name}");
            }
        }
    }
}
