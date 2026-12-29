//! Release jobs work on one target. Promotions always cover every supported target.

use std::path::PathBuf;

use anyhow::ensure;
use clap::{Args, Subcommand};
use distributions::Target;
use update_feed::{Channel, KEY};

use super::commands::{Run, channel_named, environment, sign_metadata, target_named};
use crate::checking::{self, Host};
use crate::release::{self, promote};
use crate::store;

fn release_channel(name: &str) -> anyhow::Result<Channel> {
    let channel = channel_named(name)?;
    ensure!(release::accepts(channel, None), "use promote to publish to {name}");
    Ok(channel)
}

fn destination(name: &str) -> anyhow::Result<Channel> {
    let channel = channel_named(name)?;
    ensure!(
        Channel::ALL.into_iter().any(|from| release::accepts(channel, Some(from))),
        "use release to publish to {name}"
    );
    Ok(channel)
}

#[derive(Args)]
pub(super) struct Build {
    #[command(flatten)]
    run: Run,
    /// Channel accepting new builds (edge).
    #[arg(long, value_parser = release_channel)]
    channel: Channel,
    #[arg(long)]
    version: String,
}

impl Build {
    fn job(&self) -> release::Run {
        release::Run { dir: self.run.work.clone(), target: self.run.target, channel: self.channel, key: KEY }
    }
}

#[derive(Subcommand)]
pub(super) enum Release {
    /// Verify the published feed and print `published`, `built` or `new`.
    Prepare {
        #[command(flatten)]
        build: Build,
        #[arg(long)]
        store: String,
    },
    /// Check a fresh package against simulated release history. Leave its metadata unsigned.
    Rehearse {
        #[command(flatten)]
        build: Build,
        #[arg(long)]
        floors: PathBuf,
    },
    /// Write the feed and supporting metadata for this target.
    Merge {
        #[command(flatten)]
        build: Build,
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
    /// Upload the release's packages and signed feed.
    Upload {
        #[command(flatten)]
        build: Build,
        #[arg(long)]
        store: String,
    },
}

impl Release {
    pub(super) fn run(self) -> anyhow::Result<()> {
        match self {
            Self::Prepare { build, store } => {
                let store = store::open(&store, &environment)?;
                let found = release::prepare(store.as_ref(), &build.job(), &build.version)?;
                println!("{found}");
                Ok(())
            }
            Self::Rehearse { build, floors } => {
                let floors = release::Floors::read(&floors)?;
                metadata(release::rehearse(build.job(), &build.version, &floors)?, false)
            }
            Self::Merge { build, keep, floors, sign } => {
                let floors = release::Floors::read(&floors)?;
                metadata(release::metadata(&build.job(), &build.version, keep, &floors)?, sign)
            }
            Self::Upload { build, store } => {
                let store = store::open(&store, &environment)?;
                release::upload(store.as_ref(), &build.job(), &build.version)
            }
        }
    }
}

fn metadata(paths: Vec<PathBuf>, sign: bool) -> anyhow::Result<()> {
    if sign {
        sign_metadata(&paths)?;
    }
    for path in paths {
        println!("{}", path.display());
    }
    Ok(())
}

#[derive(Args)]
pub(super) struct Destination {
    /// Channel receiving the promotion (stable).
    #[arg(long, value_parser = destination)]
    to: Channel,
    #[arg(long)]
    work: PathBuf,
}

impl Destination {
    fn job(&self) -> promote::Job<'_> {
        promote::Job { work: &self.work, to: self.to, key: KEY }
    }
}

#[derive(Subcommand)]
pub(super) enum Promote {
    /// Print the newest common candidate, or nothing if no newer version is available.
    Prepare {
        #[arg(long, value_parser = channel_named)]
        from: Channel,
        #[command(flatten)]
        destination: Destination,
        #[arg(long)]
        store: String,
        /// Pin an explicit version instead of choosing the newest one.
        #[arg(long)]
        version: Option<String>,
        /// Protect the selected packages through qualification and publication.
        #[arg(long)]
        hold: bool,
    },
    /// Release a candidate that failed qualification or signing.
    Unhold {
        #[command(flatten)]
        destination: Destination,
        #[arg(long)]
        version: String,
        #[arg(long)]
        store: String,
    },
    /// Derive the feeds from the verified inputs without accessing the bucket.
    Merge {
        #[command(flatten)]
        destination: Destination,
        #[arg(long)]
        version: String,
        /// Sign each feed with `FEED_SIGNING_KEY`.
        #[arg(long)]
        sign: bool,
    },
    /// Stage the signed feeds, verify the builds and advance every target.
    Upload {
        #[command(flatten)]
        destination: Destination,
        #[arg(long)]
        version: String,
        #[arg(long)]
        store: String,
    },
    /// Finish a staged promotion without rebuilding or signing again.
    Resume {
        #[command(flatten)]
        destination: Destination,
        #[arg(long)]
        version: String,
        #[arg(long)]
        store: String,
    },
}

impl Promote {
    pub(super) fn run(self) -> anyhow::Result<()> {
        match self {
            Self::Prepare { from, destination, store, version, hold } => {
                let job = destination.job();
                job.validate(from)?;
                let store = store::open(&store, &environment)?;
                if let Some(version) = job.prepare(store.as_ref(), from, version)? {
                    if hold {
                        job.hold(store.as_ref(), from, &version)?;
                    }
                    println!("{version}");
                }
                Ok(())
            }
            Self::Unhold { destination, store, version } => {
                let store = store::open(&store, &environment)?;
                destination.job().unhold(store.as_ref(), &version)
            }
            Self::Merge { destination, version, sign } => metadata(destination.job().merge(&version)?, sign),
            Self::Upload { destination, store, version } => {
                let store = store::open(&store, &environment)?;
                destination.job().upload(store.as_ref(), &version)
            }
            Self::Resume { destination, store, version } => {
                let store = store::open(&store, &environment)?;
                destination.job().resume(store.as_ref(), &version)
            }
        }
    }
}

#[derive(Args)]
pub(super) struct CheckChannel {
    #[arg(long, value_parser = channel_named)]
    channel: Channel,
    /// Omit to check all targets in a promotion.
    #[arg(long, value_parser = target_named)]
    target: Option<Target>,
    #[arg(long)]
    work: PathBuf,
    #[arg(long)]
    version: String,
    #[arg(long, default_value = update_feed::URL)]
    url: String,
}

impl CheckChannel {
    pub(super) fn run(&self) -> anyhow::Result<()> {
        release::parse_version(&self.version)?;
        let host = Host::new(&self.url, checking::TRIES, checking::BETWEEN);
        for target in Target::ALL.into_iter().filter(|t| self.target.is_none_or(|only| only == *t)) {
            let run = release::Run { dir: self.work.clone(), target, channel: self.channel, key: KEY };
            println!("{}", release::check(&host, &run, &self.version)?.join("\n"));
        }
        Ok(())
    }
}
