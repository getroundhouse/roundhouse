//! What the CLI says of each message it was sent, by the `uuid` it was sent with.

use protocol::event::EventBody;
use protocol::model::CacheRequest;
use tokio::sync::mpsc;

use super::Shared;
use super::compact::AskedToCompact;
use super::output::{confirm, deliver_locked};
use crate::AgentOutput;
use crate::claude::normalize::PromptProgress;

/// Whether the CLI has taken a prompt that no request has answered yet.
#[derive(Default)]
pub(super) struct Answering(bool);

impl Answering {
    /// A turn's end forgets the prompt, since a turn the agent starts by itself answers none.
    pub(super) fn note(&mut self, body: &EventBody) {
        if let EventBody::TurnEnded { .. } = body {
            self.0 = false;
        }
    }

    pub(super) fn name(&mut self, mut request: CacheRequest) -> CacheRequest {
        request.first_for_prompt = std::mem::take(&mut self.0);
        request
    }
}

/// A prompt handed over is reported as its outcome. The compaction command still has a log position.
pub(super) async fn said(
    shared: &Shared,
    output: &mpsc::Sender<AgentOutput>,
    answering: &mut Answering,
    uuid: &str,
    progress: PromptProgress,
    line: String,
) -> bool {
    let mut state = shared.state.lock().await;
    if let Some(handoff) = state.handoff.as_mut().filter(|handoff| handoff.matches(uuid)) {
        let Some((prompt, outcome)) = handoff.progress(progress) else { return true };
        if !confirm(shared, output).await {
            return false;
        }
        if progress == PromptProgress::Started {
            answering.0 = true;
            state.begin(shared).await;
        }
        state.handoff = None;
        let closed = shared.covering.progress(&prompt, progress);
        state.settled(shared, prompt, outcome).await;
        if let Some(closed) = closed {
            shared.run.emit(AgentOutput::Report(closed)).await;
        }
        return true;
    }
    let Some(body) = logged(&mut state.compacts, uuid, progress) else { return true };
    answering.0 |= matches!(body, EventBody::PromptTaken { .. });
    deliver_locked(shared, &mut state, output, AgentOutput::event(body, Some(line))).await
}

/// Only a compaction the CLI hasn't taken can be taken or dropped, so the cancel that ends a turn says nothing of what
/// it took.
fn logged(compacts: &mut AskedToCompact, uuid: &str, progress: PromptProgress) -> Option<EventBody> {
    let logged = match progress {
        // Its being taken and the turn's end say these.
        PromptProgress::Queued | PromptProgress::Completed => return None,
        PromptProgress::Other => None,
        PromptProgress::Started => compacts.taken(uuid).map(|prompt| EventBody::PromptTaken { prompt }),
        PromptProgress::Cancelled | PromptProgress::Discarded | PromptProgress::Refused => {
            compacts.dropped(uuid).map(|prompt| EventBody::PromptDropped { prompt })
        }
    };
    Some(logged.unwrap_or_else(|| EventBody::AgentOther { kind: "command_lifecycle".to_string(), subagent: None }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(answering: &mut Answering) -> bool {
        answering.name(serde_json::from_str("{}").unwrap()).first_for_prompt
    }

    #[test]
    fn only_the_first_request_after_a_prompt_is_the_first_for_it() {
        let mut answering = Answering::default();
        assert!(!named(&mut answering), "a turn the agent started by itself");

        answering.0 = true;

        assert!(named(&mut answering));
        assert!(!named(&mut answering), "the next request of the same turn");
    }

    #[test]
    fn a_turn_that_ends_before_any_request_forgets_its_prompt() {
        let mut answering = Answering(true);

        answering.note(&protocol::fixtures::turn_ended(protocol::event::TurnOutcome::Cancelled));

        assert!(!named(&mut answering), "the next turn's first request is one the agent starts by itself");
    }
}
