use std::path::Path;
use std::process::{Output, Stdio};
use std::time::Duration;

use process::Environment;
use tokio::process::Command;

pub(super) enum Unran {
    Missing,
    Failed(String),
}

/// Several runs can share `within`. It never prompts, since nobody would see it.
pub(super) async fn run_gh(within: Duration, given: &Environment, dir: &Path, args: &[&str]) -> Result<Output, Unran> {
    let mut command = Command::new("gh");
    command.args(args).current_dir(dir).env("GH_PROMPT_DISABLED", "1").stdin(Stdio::null()).kill_on_drop(true);
    given.apply(command.as_std_mut());
    match tokio::time::timeout(within, command.output()).await {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Err(Unran::Missing),
        Ok(Err(e)) => Err(Unran::Failed(e.to_string())),
        Err(_) => Err(Unran::Failed(format!("gh took more than {within:?}"))),
    }
}
