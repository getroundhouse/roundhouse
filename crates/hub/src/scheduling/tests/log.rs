use protocol::event::EventBody;
use protocol::model::Seq;

use super::bench::Bench;

impl Bench {
    pub(super) fn bodies(&self) -> Vec<EventBody> {
        let events = self.store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false).unwrap();
        events.into_iter().map(|event| event.body).collect()
    }

    /// What the chat's log says, with each prompt by its ID. An agent starting and the diagnostics are left out,
    /// since a delivery says as much.
    pub(super) fn log(&self) -> Vec<String> {
        let events = self.store.read_events(&"s".into(), Seq::new(1), 100, u64::MAX, false).unwrap();
        let named = |seq: Seq| {
            let sent = events.iter().find(|event| event.seq == seq).map(|event| &event.body);
            let Some(EventBody::UserPrompt { client_msg_id: Some(id), .. }) = sent else {
                panic!("no prompt at {seq}")
            };
            id.to_string()
        };
        let line = |body: &EventBody| {
            if let EventBody::UserPrompt { client_msg_id: Some(id), .. } = body {
                format!("{id} sent")
            } else if let EventBody::PromptTaken { prompt } = body {
                format!("{} taken", named(*prompt))
            } else if let EventBody::PromptDropped { prompt } = body {
                format!("{} dropped", named(*prompt))
            } else if let EventBody::PromptUnconfirmed { prompt, .. } = body {
                format!("{} unconfirmed", named(*prompt))
            } else if let EventBody::TurnEnded { outcome, .. } = body {
                format!("turn ended: {outcome:?}")
            } else if let EventBody::AgentExited { reason, .. } = body {
                format!("agent exited: {reason:?}")
            } else if let EventBody::AgentInit { agent_conversation_id: Some(id), .. } = body {
                format!("{id} opened")
            } else if let EventBody::Notice { message, .. } = body {
                message.clone()
            } else if let EventBody::AgentChanged { to, .. } = body {
                format!("changed to {to:?}")
            } else if let EventBody::AgentMode { mode, .. } = body {
                format!("mode changed, planning: {}", mode.plan)
            } else {
                panic!("unexpected in the log: {}", body.kind())
            }
        };
        let left_out = |body: &EventBody| matches!(body, EventBody::AgentStarted { .. } | EventBody::Diagnostic { .. });
        events.iter().filter(|event| !left_out(&event.body)).map(|event| line(&event.body)).collect()
    }
}
