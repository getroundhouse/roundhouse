//! The instructions go in a file, which keeps them off the CLI's command line.

use std::ffi::OsString;
use std::io;
use std::path::Path;

use crate::{AgentError, Instructions};

/// A subagent gets none of the agent's own system prompt, so it's told with a flag of its own. `--help` names neither,
/// and a CLI without either, or given a file that isn't there, refuses to start.
const FLAGS: [&str; 2] = ["--append-system-prompt-file", "--append-subagent-system-prompt-file"];

/// Writes the instructions and returns the flags that give them, for every launch, resumed ones too, since once a
/// conversation is compacted the CLI takes what the resuming launch gave. A file that can't be written fails the launch
/// rather than leave the agent untold.
pub(super) fn args(told: &Instructions) -> Result<Vec<OsString>, AgentError> {
    write(&told.file, &told.text).map_err(|source| AgentError::Instructions { path: told.file.clone(), source })?;
    Ok(FLAGS.into_iter().flat_map(|flag| [flag.into(), told.file.clone().into_os_string()]).collect())
}

fn write(file: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, text)
}
