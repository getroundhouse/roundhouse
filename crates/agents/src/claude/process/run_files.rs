use std::path::PathBuf;

use crate::AgentOptions;

/// Removed when this is dropped, even when the run never started or supervising it panicked. A launch started again
/// writes them again, where they were.
pub(super) struct RunFiles {
    pid_file: Option<PathBuf>,
    tools_config: Option<PathBuf>,
    instructions: Option<PathBuf>,
}

impl RunFiles {
    pub(super) fn of(options: &AgentOptions) -> Self {
        Self {
            pid_file: options.pid_file.clone(),
            tools_config: options.tools.as_ref().map(|tools| tools.config.clone()),
            instructions: options.instructions.as_ref().map(|told| told.file.clone()),
        }
    }

    /// Gives the run responsibility for removing the record once it sees the process exit.
    pub(super) fn take_record(&mut self) -> Option<PathBuf> {
        self.pid_file.take()
    }
}

impl Drop for RunFiles {
    fn drop(&mut self) {
        for path in [&self.pid_file, &self.instructions].into_iter().flatten() {
            let _ = std::fs::remove_file(path);
        }
        if let Some(path) = &self.tools_config {
            super::tools::forget(path);
        }
    }
}
