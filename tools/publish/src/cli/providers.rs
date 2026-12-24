use std::path::PathBuf;

use clap::{Args, Subcommand};

use super::commands::{Run, environment, sign_metadata};
use crate::{built, checking, provider_promotion, providers, store};

#[derive(Args)]
pub(super) struct Selection {
    #[command(flatten)]
    run: Run,
    /// The provider's published name.
    #[arg(long)]
    name: String,
}

#[derive(Subcommand)]
pub(super) enum ProvidersStep {
    /// Print the native builds whose inputs changed since publication, as JSON.
    Changed {
        #[arg(long, default_value = update_feed::URL)]
        url: String,
    },
    /// Check main CI and the native provider release for each new version.
    Qualify(Selection),
    /// Prepare a signed Stable selection from this provider's Edge releases.
    Promote {
        #[command(flatten)]
        selection: Selection,
        #[arg(long)]
        sign: bool,
    },
    /// Verify the selected archives and publish the signed Stable selection.
    Advance {
        #[command(flatten)]
        selection: Selection,
        #[arg(long)]
        store: String,
    },
    /// Verify the promoted selection and archives through the public host.
    Verify {
        #[command(flatten)]
        selection: Selection,
        #[arg(long, default_value = update_feed::URL)]
        url: String,
    },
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

pub(super) fn run(step: ProvidersStep) -> anyhow::Result<()> {
    match step {
        ProvidersStep::Qualify(Selection { run, name }) => {
            let target = run.target;
            provider_promotion::qualify(&run.work(), &name, target)?;
        }
        ProvidersStep::Promote { selection: Selection { run, name }, sign } => {
            if let Some(path) = provider_promotion::prepare(&run.work(), &name)? {
                if sign {
                    sign_metadata(std::slice::from_ref(&path))?;
                }
                println!("{}", path.display());
            }
        }
        ProvidersStep::Advance { selection: Selection { run, name }, store } => {
            provider_promotion::advance(store::open(&store, &environment)?.as_ref(), &run.work(), &name)?;
        }
        ProvidersStep::Verify { selection: Selection { run, name }, url } => {
            let host = checking::Host::new(&url, checking::TRIES, checking::BETWEEN);
            provider_promotion::check(&host, &run.work(), &name)?;
        }
        ProvidersStep::Changed { url } => {
            println!("{}", serde_json::to_string(&crate::provider_plan::plan(&url)?)?);
        }
        ProvidersStep::Read { run, store } => {
            let listed = providers::read(store::open(&store, &environment)?.as_ref(), &run.work())?;
            println!("{listed} listed");
        }
        ProvidersStep::List { run, version, built: said, sign } => {
            let work = run.work();
            let files = providers::list(&work, &version, &built::read(&said)?)?;
            if let Some(path) = files.last() {
                if sign {
                    sign_metadata(&files)?;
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
