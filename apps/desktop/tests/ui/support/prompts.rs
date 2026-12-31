#![cfg(test)]

use protocol::capability::approvals::Asks;
use protocol::client::ApiError;
use protocol::client::chat_controls::ChatStatus;
use protocol::event::{AgentRunState, ChatEvent, EventBody};
use protocol::model::{ChatId, ClientMessageId, PromptLine, QueuedPrompt, Seq};
use protocol::prompt::{Prompt, PromptFrom};
use serde_json::Value;
use test_hub::events::{mcp, mcp_said};
use test_hub::{AgentTurn, TestHub};

use super::{Ui, wait_until};

impl Ui<'_> {
    /// The preview folds whitespace, so check the saved text at the revision the queue shows.
    #[track_caller]
    pub(crate) fn wait_for_queued_text(&mut self, text: &str) -> QueuedPrompt {
        let preview = protocol::short_text::one_line(text, PromptLine::MOST_CHARS);
        self.wait("the queued prompt", |ui| crate::queue::queued(ui).first().is_some_and(|row| row.preview == preview));
        let row = crate::queue::queued(self).remove(0);
        let queued = self.view().hub().read_queued(self.active_chat(), row.client_msg_id, row.revision).wait().unwrap();
        assert_eq!(queued.prompt.text, text);
        queued
    }
}

pub(crate) fn queued_prompt(id: impl Into<ClientMessageId>, text: impl Into<String>) -> QueuedPrompt {
    QueuedPrompt {
        client_msg_id: id.into(),
        revision: 0,
        prompt: Prompt::new(text),
        from: PromptFrom::Person,
        compaction: None,
    }
}

pub(crate) fn finished_reply(hub: &TestHub, chat: &ChatId, text: &str) -> Seq {
    hub.agent();
    let sent = hub.connect("test").unwrap().chat_prompt(chat, text, None).unwrap();
    waiting::thread::wait_ok(|| {
        let reply = hub.meta(chat).reading.reply_seq;
        (reply > sent).then_some(reply).ok_or("the agent hasn't replied")
    })
}

/// Another client starts a turn whose agent asks these in order, waiting for each answer.
pub(crate) fn ask_in_chat<const N: usize>(hub: &TestHub, chat: &ChatId, requests: [Asks; N]) {
    hub.queue_turn(move |mut turn| {
        let requests = requests.clone();
        async move {
            for asks in requests {
                let approval = protocol::fixtures::approval_request(&turn.next_id("approval"), asks);
                if turn.ask_approval(approval.approval_id, None, None, approval.request).await.is_none() {
                    return;
                }
            }
        }
    });
    hub.connect("test").unwrap().chat_prompt(chat, "Ask me", None).unwrap();
}

/// Shows the tool call and its answer in the transcript, including a refusal.
pub(crate) async fn call_in_chat(turn: &AgentTurn, tool: &str, args: Value) -> Result<Value, ApiError> {
    let id = turn.next_id("toolu");
    turn.event(mcp(&turn.next_id("msg"), &id, "roundhouse", tool, args.clone()));
    let result = turn.call_tool_as(&id, tool, args).await;
    let text = result.as_ref().map_or_else(|error| error.message.clone(), Value::to_string);
    turn.event(mcp_said(&id, &text, result.is_err()));
    result
}

/// The last event other than a title check. The hub saves a check whenever it finishes, even after the turn is over.
pub(crate) fn last_event(hub: &TestHub, chat: &ChatId) -> ChatEvent {
    let events = hub.events_from(chat, Seq::default());
    events.into_iter().rfind(|event| !matches!(event.body, EventBody::ChatTitleChecked(_))).unwrap()
}

pub(crate) fn wait_for_turn_idle(hub: &TestHub, chat: &ChatId) {
    wait_until("the agent to say it's idle, after the turn's end", || {
        hub.controls(chat).activity.status == ChatStatus::Idle
            && matches!(last_event(hub, chat).body, EventBody::AgentState { state: AgentRunState::Idle })
    });
}
