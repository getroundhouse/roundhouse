//! The microsandbox provider, as `docs/decisions/microsandbox-provider.md` says.

// Proving that making a sandbox from a base image is `Send` recurses through microsandbox's futures, deeper than the
// default 128 allows.
#![recursion_limit = "256"]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use protocol::provider::PROVIDER_PROTOCOL_VERSION;

release_guard::forbid_testing_in_release!();

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod base_image;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod guest;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod msb;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod naming;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod provider;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod sandbox;

/// What a hub's configuration and a release's list of providers call this one.
const NAME: &str = "microsandbox";

#[derive(Parser)]
#[command(version, after_help = include_str!("../../../tools/package/minicbor.txt"))]
struct Args {
    /// The `msb` that runs the VMs, signed to use the hypervisor, with its `libkrunfw` beside it. Without it, the
    /// provider fetches the pair microsandbox released with its library's version.
    #[arg(long, global = true)]
    msb: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the provider protocol to a hub on stdin and stdout.
    Serve,
    /// Say which provider this is and which version of the provider protocol it speaks, as a line of JSON, which a
    /// release lists it by.
    Describe,
}

fn main() -> ExitCode {
    let args = Args::parse();
    // The hub keeps what a provider writes to stderr in its log. So the provider writes a line of JSON for each event,
    // as the hub does.
    let directives = std::env::var(protocol::paths::ENV_LOG).ok();
    let log = telemetry_sdk::Telemetry::new("roundhouse-microsandbox", directives.as_deref())
        .json_to(std::io::stderr)
        .start();
    if let Err(e) = log {
        eprintln!("roundhouse-microsandbox: starting its log: {e}");
    }
    let done = match args.command {
        Command::Serve => serve(&args),
        Command::Describe => {
            println!("{}", description());
            Ok(ExitCode::SUCCESS)
        }
    };
    match done {
        Ok(code) => code,
        Err(e) => {
            eprintln!("roundhouse-microsandbox: {e}");
            ExitCode::FAILURE
        }
    }
}

/// As `tools/publish` reads it, in `built.rs`.
fn description() -> String {
    format!(r#"{{"name":"{NAME}","providerVersion":{PROVIDER_PROTOCOL_VERSION}}}"#)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn serve(args: &Args) -> Result<ExitCode, String> {
    use std::sync::Arc;

    use providers::Provider;

    // Where microsandbox released no pair for this machine, the library looks in microsandbox's home, as it does
    // when it's told nothing.
    let pair = if args.msb.is_some() { None } else { msb::Pair::released().map(Arc::new) };
    // The library takes the path once, before it first looks, so it's told where the pair will be before it's there.
    match (&args.msb, &pair) {
        (Some(msb), _) => microsandbox::config::set_sdk_msb_path(msb),
        (None, Some(pair)) => microsandbox::config::set_sdk_msb_path(pair.msb()),
        (None, None) => {}
    }
    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("starting: {e}"))?;
    let fetching = pair.clone();
    let make: providers::serve::MakeProvider =
        Box::new(move |hello| Ok(Arc::new(provider::Microsandbox::new(hello, pair)) as Arc<dyn Provider>));
    let build = protocol::this_build!().version();
    let (stdin, stdout) = (tokio::io::stdin(), tokio::io::stdout());
    let served = runtime.block_on(async {
        // A hub's hello is answered at once, so the fetch starts apart from it, and a sandbox waits for it.
        if let Some(pair) = fetching {
            tokio::spawn(async move {
                if let Err(e) = pair.here().await {
                    tracing::warn!(name: "msb.unfetched", error = %e, "Couldn't fetch msb and libkrunfw yet");
                }
            });
        }
        providers::serve::serve(make, build, stdin, stdout).await
    });
    served.map_err(|e| format!("serving the hub: {e}"))?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn serve(_args: &Args) -> Result<ExitCode, String> {
    Err("microsandbox runs only on macOS and Linux".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_describes_itself_by_its_name_and_the_provider_version_it_speaks() {
        let described = format!(r#"{{"name":"microsandbox","providerVersion":{PROVIDER_PROTOCOL_VERSION}}}"#);

        assert_eq!(description(), described);
    }
}
