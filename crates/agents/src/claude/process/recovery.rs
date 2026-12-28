//! One correction of a conversation flag, whether the CLI refuses before verification or after a prompt.

use protocol::capability::conversation::Start;
use protocol::worker::AgentSpec;
use tokio::sync::mpsc;

use crate::{AgentError, AgentOutput};

#[derive(Default)]
pub(super) struct Recovery {
    corrected: bool,
    pub(super) seed: Option<tempfile::NamedTempFile>,
}

impl Recovery {
    pub(super) async fn correct(
        &mut self,
        spec: &AgentSpec,
        stderr: &[String],
        output: &mpsc::Sender<AgentOutput>,
    ) -> Result<Option<bool>, AgentError> {
        if self.corrected {
            return Ok(None);
        }
        let Some(failure) = classify_launch_failure(stderr) else { return Ok(None) };
        self.corrected = true;
        match failure {
            LaunchFailure::AlreadyExists => Ok(Some(true)),
            LaunchFailure::NoConversation => {
                // A missing seed file on a handoff can't be fixed by repeating the same launch.
                let Start::Resume { history, .. } = &spec.start else { return Ok(None) };
                if !history.is_empty() {
                    self.seed = Some(super::history::seed(history, &spec.cwd)?);
                }
                let notice = crate::recovery::conversation_missing("Claude Code", history);
                let _ = output.send(AgentOutput::event(notice, None)).await;
                Ok(Some(false))
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum LaunchFailure {
    NoConversation,
    AlreadyExists,
}

pub(super) fn classify_launch_failure(stderr: &[String]) -> Option<LaunchFailure> {
    stderr.iter().find_map(|line| {
        if line.contains("No conversation found") {
            Some(LaunchFailure::NoConversation)
        } else if line.contains("is already in use") {
            Some(LaunchFailure::AlreadyExists)
        } else {
            None
        }
    })
}
