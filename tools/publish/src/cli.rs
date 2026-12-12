use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::work::Work;
use crate::{built, checking, providers, store};

#[derive(Parser)]
#[command(about = "Publishes what a release's workflow built")]
struct Cli {
    #[command(subcommand)]
    publishes: Publishes,
}

#[derive(Subcommand)]
enum Publishes {
    /// A platform's list of providers, and their archives.
    Providers {
        #[command(subcommand)]
        step: Step,
    },
}

#[derive(Subcommand)]
enum Step {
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
    /// Which platform's providers, as its feed names it, such as `linux-arm64`.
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
}

pub(crate) fn run() -> anyhow::Result<()> {
    let Cli { publishes: Publishes::Providers { step } } = Cli::parse();
    let environment = |name: &str| std::env::var(name).ok();
    match step {
        Step::Read { run, store } => {
            let listed = providers::read(store::open(&store, &environment)?.as_ref(), &run.work()?)?;
            println!("{listed} listed");
        }
        Step::List { run, version, built: said } => {
            if let Some(list) = providers::list(&run.work()?, &version, &built::read(&said)?)? {
                println!("{}", list.display());
            }
        }
        Step::Upload { run, store, version } => {
            providers::upload(store::open(&store, &environment)?.as_ref(), &run.work()?, &version)?;
        }
        Step::Check { run, url, version } => {
            let served = checking::check(&url, &run.work()?, &version, checking::TRIES, checking::BETWEEN)?;
            println!("{}", served.join("\n"));
        }
    }
    Ok(())
}
