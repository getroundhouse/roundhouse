//! The adapter of the microsandbox provider, as `docs/decisions/microsandbox-adapter.md` says.

// Proving that making a sandbox from a base image is `Send` recurses through microsandbox's futures, deeper than the
// default 128 allows.
#![recursion_limit = "256"]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use protocol::provider::PROVIDER_PROTOCOL_VERSION;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod base_image;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod guest;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod naming;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod provider;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod sandbox;

/// What a hub's configuration and a release's list of providers call this one.
const NAME: &str = "microsandbox";

#[derive(Parser)]
#[command(version)]
struct Args {
    /// The `msb` that runs the VMs, signed to use the hypervisor, with its `libkrunfw` beside it. Without it, the one
    /// microsandbox's own install put in its home.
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
    // The hub keeps what an adapter writes to stderr in its log. So the adapter writes a line of JSON for each event,
    // as the hub does.
    let directives = std::env::var(protocol::paths::ENV_LOG).ok();
    let log = logging::Log::new(logging::Levels::new(directives.as_deref())).json_to(std::io::stderr).start();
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

    if let Some(msb) = &args.msb {
        microsandbox::config::set_sdk_msb_path(msb);
    }
    let runtime = tokio::runtime::Runtime::new().map_err(|e| format!("starting: {e}"))?;
    let make: providers::serve::MakeProvider =
        Box::new(move |hello| Ok(Arc::new(provider::Microsandbox::new(hello)) as Arc<dyn Provider>));
    let build = protocol::this_build!().version();
    let (stdin, stdout) = (tokio::io::stdin(), tokio::io::stdout());
    runtime
        .block_on(providers::serve::serve(make, build, stdin, stdout))
        .map_err(|e| format!("serving the hub: {e}"))?;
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
