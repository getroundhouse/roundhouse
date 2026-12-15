use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::channel::Channel;
use crate::checking::Host;
use crate::work::Work;
use crate::{built, checking, providers, release, store};

#[derive(Parser)]
#[command(about = "Publishes what a release's workflow built")]
struct Cli {
    #[command(subcommand)]
    publishes: Publishes,
}

#[derive(Subcommand)]
enum Publishes {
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
    /// Read the published feed, once its signature matches, and print `published` or `new`.
    Prepare {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        store: String,
        #[arg(long)]
        version: String,
    },
    /// Write the feed to sign, and print its path.
    Merge {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        version: String,
        /// How many of the newest releases the feed keeps.
        #[arg(long)]
        keep: usize,
        /// What `tools/build.sh --package` wrote of the build's floors.
        #[arg(long)]
        worker_versions: PathBuf,
    },
    /// Write the feed to sign of the channel this one took over from, and print its path.
    Bridge {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        version: String,
    },
    /// Write the record to sign of the release's hub archive, and print its path.
    Record {
        #[command(flatten)]
        run: Run,
        #[arg(long)]
        version: String,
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
        #[arg(long)]
        url: String,
        #[arg(long)]
        version: String,
    },
}

#[derive(Subcommand)]
enum ProvidersStep {
    /// Keep the published list in the run's folder, once its signature matches.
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
        /// What `tools/build.sh --providers` wrote of the build's providers.
        #[arg(long)]
        built: PathBuf,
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
        #[arg(long)]
        url: String,
        #[arg(long)]
        version: String,
    },
}

#[derive(Args)]
struct Run {
    /// Which platform's, as its feed names it, such as `linux-arm64`.
    #[arg(long)]
    channel: String,
    /// The run's folder.
    #[arg(long)]
    work: PathBuf,
}

impl Run {
    fn work(self) -> anyhow::Result<Work> {
        Work::new(self.work, self.channel, update_feed::KEY)
    }

    fn release(self) -> anyhow::Result<release::Run> {
        Ok(release::Run { dir: self.work, channel: Channel::named(&self.channel)?, key: update_feed::KEY })
    }
}

pub(crate) fn run() -> anyhow::Result<()> {
    // A release has up to four large uploads. Bound the buffers even on runners with many cores.
    rayon::ThreadPoolBuilder::new().num_threads(4).build_global()?;
    match Cli::parse().publishes {
        Publishes::Release { step } => run_release(step),
        Publishes::Providers { step } => run_providers(step),
    }
}

fn environment(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Prints the file a step wrote for the workflow to sign, if it wrote one.
fn print(written: Option<PathBuf>) {
    if let Some(written) = written {
        println!("{}", written.display());
    }
}

fn run_release(step: ReleaseStep) -> anyhow::Result<()> {
    match step {
        ReleaseStep::Prepare { run, store, version } => {
            let found = release::prepare(store::open(&store, &environment)?.as_ref(), &run.release()?, &version)?;
            println!("{found}");
        }
        ReleaseStep::Merge { run, version, keep, worker_versions } => {
            let floors = release::Floors::read(&worker_versions)?;
            print(Some(release::merge(&run.release()?, &version, keep, &floors)?));
        }
        ReleaseStep::Bridge { run, version } => print(release::bridge(&run.release()?, &version)?),
        ReleaseStep::Record { run, version } => print(release::record(&run.release()?, &version)?),
        ReleaseStep::Upload { run, store, version } => {
            release::upload(store::open(&store, &environment)?.as_ref(), &run.release()?, &version)?;
        }
        ReleaseStep::Check { run, url, version } => {
            let host = Host::new(&url, checking::TRIES, checking::BETWEEN);
            println!("{}", release::check(&host, &run.release()?, &version)?.join("\n"));
        }
    }
    Ok(())
}

fn run_providers(step: ProvidersStep) -> anyhow::Result<()> {
    match step {
        ProvidersStep::Read { run, store } => {
            let listed = providers::read(store::open(&store, &environment)?.as_ref(), &run.work()?)?;
            println!("{listed} listed");
        }
        ProvidersStep::List { run, version, built: said } => {
            print(providers::list(&run.work()?, &version, &built::read(&said)?)?);
        }
        ProvidersStep::Upload { run, store, version } => {
            providers::upload(store::open(&store, &environment)?.as_ref(), &run.work()?, &version)?;
        }
        ProvidersStep::Check { run, url, version } => {
            let served = checking::check(&url, &run.work()?, &version, checking::TRIES, checking::BETWEEN)?;
            println!("{}", served.join("\n"));
        }
    }
    Ok(())
}
