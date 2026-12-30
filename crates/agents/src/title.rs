use std::path::Path;

use protocol::attachment::{AttachmentFile, NewAttachment};
use protocol::capability::approvals::ApprovalMode;
use protocol::capability::conversation::Start;
use protocol::event::{ContentBlock, EventBody, TurnOutcome};
use protocol::model::{AgentKind, RunId};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::AgentSpec;
use tempfile::TempDir;
use tokio::sync::mpsc;

use crate::{AgentError, AgentOptions, AgentOutput, NoTitle};

pub(crate) struct Check {
    pub selection: ModelSelection,
    pub instructions: String,
}

impl Check {
    pub(crate) fn spec(&self, cwd: &Path, mode: Option<ApprovalMode>) -> AgentSpec {
        AgentSpec {
            cli_source: protocol::model::CliSource::Managed,
            chat_id: "title".into(),
            run: RunId::new(1),
            agent: self.selection.agent,
            cwd: cwd.to_string_lossy().into_owned(),
            start: Start::New { conversation: None },
            settings: self.selection.clone().into_settings(mode),
            env: Vec::new(),
            tools_token: None,
            chat_questions: false,
            server_forms: false,
            login: None,
            repository: None,
            interaction: protocol::model::InteractionMode::Typing,
            browser: false,
            computer: false,
            codex_apps: false,
        }
    }
}

/// Run in a fresh scratch directory and leave parsing the structured reply to the hub.
pub async fn check_title(
    selection: ModelSelection,
    instructions: String,
    prompt: Prompt<NewAttachment>,
    options: &AgentOptions,
    scratch_dir: &Path,
) -> Result<String, AgentError> {
    let check = Check { selection, instructions };
    match check.selection.agent {
        AgentKind::Claude => crate::claude::title_answer(&prompt, options, scratch_dir, &check).await,
        AgentKind::Codex => crate::codex::title_answer(&prompt, options, scratch_dir, &check).await,
        AgentKind::Antigravity => crate::antigravity::title_answer(&prompt, options, scratch_dir, &check).await,
        AgentKind::Unknown => Err(AgentError::UnknownKind),
    }
}

/// Fails at once if the model asks for an approval or a question.
pub(crate) async fn read_answer(rx: &mut mpsc::Receiver<AgentOutput>) -> Result<String, AgentError> {
    let mut text = String::new();
    while let Some(output) = rx.recv().await {
        match output {
            AgentOutput::Event { body: EventBody::Assistant { blocks, .. }, .. } => {
                for block in blocks {
                    if let ContentBlock::Text { text: said, .. } = block {
                        text.push_str(&said);
                    }
                }
            }
            AgentOutput::Event { body: EventBody::TurnEnded { outcome: TurnOutcome::Success, .. }, .. } => {
                return Ok(text);
            }
            AgentOutput::Event { body: EventBody::TurnEnded { .. }, .. } | AgentOutput::Exited { .. } => {
                return Err(NoTitle::NoResult.into());
            }
            AgentOutput::Event { body: EventBody::ApprovalRequested { .. }, .. } => return Err(NoTitle::Asked.into()),
            AgentOutput::Event { .. }
            | AgentOutput::Delta(_)
            | AgentOutput::Retrying(_)
            | AgentOutput::Report(_)
            | AgentOutput::Execution(_) => {}
        }
    }
    Err(AgentError::Exited)
}

pub(crate) async fn room(
    prompt: &Prompt<NewAttachment>,
    scratch_dir: &Path,
) -> Result<(TempDir, Vec<AttachmentFile>), AgentError> {
    let scratch_dir = scratch_dir.to_owned();
    let room = tokio::task::spawn_blocking(move || tempfile::tempdir_in(scratch_dir))
        .await
        .map_err(|_| AgentError::Exited)?
        .map_err(NoTitle::NoRoom)?;
    let mut files = Vec::new();
    for (i, file) in prompt.files.iter().enumerate() {
        let path = room.path().join(format!("image-{i}"));
        tokio::fs::write(&path, file.data.as_slice()).await?;
        files.push(AttachmentFile { attachment: file.attachment.clone(), path: path.to_string_lossy().into_owned() });
    }
    Ok((room, files))
}

#[cfg(test)]
mod tests {
    use protocol::capability::approvals::{Asks, Request};
    use protocol::capability::asking::{Choose, Question, TypedAnswer};
    use protocol::event::About;

    use super::*;

    #[tokio::test]
    async fn a_title_that_asks_anything_ends_at_once_without_one() {
        let question = Question {
            text: "Which?".into(),
            header: None,
            options: Vec::new(),
            choose: Choose::One,
            typed: TypedAnswer::Yes,
        };
        let request = Request {
            asks: Asks::Questions { questions: vec![question] },
            suggested: Vec::new(),
            always: false,
            why: None,
        };
        let asked = EventBody::ApprovalRequested {
            approval_id: "title-1".into(),
            request: Box::new(request),
            about: About::Itself,
            asked_by: None,
        };
        let (tx, mut rx) = mpsc::channel(4);
        tx.send(AgentOutput::event(asked, None)).await.unwrap();
        let read = waiting::task::for_signal("title to end when model asks", read_answer(&mut rx)).await;
        assert!(matches!(read, Err(AgentError::NoTitle(NoTitle::Asked))));
        drop(tx);
    }
}
