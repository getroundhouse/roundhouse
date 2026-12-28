//! What the CLI says of each message it was sent, by the `uuid` it was sent with.

use protocol::event::EventBody;
use protocol::model::CacheRequest;
use tokio::sync::mpsc;

use super::output::{confirm, opens};
use super::{Shared, execution, handoff};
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

/// Returns what goes in the log, if anything. A prompt handed over is reported as its outcome instead.
pub(super) async fn said(
    shared: &Shared,
    output: &mpsc::Sender<AgentOutput>,
    answering: &mut Answering,
    uuid: &str,
    progress: PromptProgress,
) -> Option<EventBody> {
    if handoff::is_in_flight(shared, uuid) {
        if !matches!(progress, PromptProgress::Queued | PromptProgress::Other) {
            confirm(shared, output).await;
        }
        answering.0 |= progress == PromptProgress::Started;
        handoff::moved(shared, progress).await;
        return None;
    }
    let body = logged(shared, uuid, progress)?;
    if opens(&body) {
        confirm(shared, output).await;
    }
    if let EventBody::PromptTaken { .. } = body {
        answering.0 = true;
        drop(shared.state.lock().in_a_turn(uuid));
        execution::report(shared).await;
    }
    Some(body)
}

/// Only a compaction the CLI hasn't taken can be taken or dropped, so the cancel that ends a turn says nothing of what
/// it took.
fn logged(shared: &Shared, uuid: &str, progress: PromptProgress) -> Option<EventBody> {
    let compacts = &mut shared.state.lock().compacts;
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
