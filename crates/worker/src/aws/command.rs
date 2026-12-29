use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use super::credentials::Answer;
use super::files::handle;

/// The worker can wait for the hub and then for AWS, and some of AWS's tools stop the command after a minute.
pub(super) const WITHIN: Duration = Duration::from_secs(45);

/// Answers one of AWS's tools as its `credential_process`, for the worker whose files are in `dir`. When there are no
/// credentials, it says why on `said`, which the tools show, and prints nothing.
pub fn print_aws_credentials(dir: &Path, mut out: impl Write, mut said: impl Write) -> io::Result<ExitCode> {
    match asked(dir) {
        Ok(credentials) => {
            out.write_all(credentials.as_str().as_bytes())?;
            out.flush()?;
            Ok(ExitCode::SUCCESS)
        }
        Err(why) => {
            writeln!(said, "{why}")?;
            Ok(ExitCode::FAILURE)
        }
    }
}

fn asked(dir: &Path) -> Answer {
    let gone = || "Roundhouse’s worker isn’t answering, so there are no AWS credentials. Try again.".to_owned();
    let (answer, _) = handle(dir).and_then(|handle| credential_command::ask(&handle, WITHIN)).map_err(|_| gone())?;
    serde_json::from_slice::<Answer>(&answer).map_err(|_| gone())?
}
