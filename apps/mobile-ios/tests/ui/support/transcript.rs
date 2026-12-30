use gpui_kit::AppContext as _;
use mobile::MobileApp;
use protocol::client::chat_controls::ChatStatus;
use protocol::event::{ChatEvent, ContentBlock, EventBody, ExitReason};
use protocol::model::{RunId, Seq};

use super::{Phone, TestDaemon};

impl Phone<'_> {
    /// Stop also shows during preparation, before there's a turn to steer or interrupt.
    pub(crate) fn start_working(&mut self, prompt: &str) {
        self.send(prompt);
        self.wait("the agent to start working", |phone| {
            let Some(t) = phone.cx.read_entity(&phone.app, MobileApp::transcript) else { return false };
            phone.cx.read_entity(&t, |t, _| t.controls().is_some_and(|v| v.activity.status == ChatStatus::Working))
        });
        assert!(self.has("stop") && !self.has("send"));
    }

    pub(crate) fn transcript_shown(&self) -> bool {
        self.cx.read_entity(&self.app, MobileApp::transcript).is_some()
    }

    /// The outline and the chat's own records come apart from its window, and each can move the rows.
    pub(super) fn transcript_arrived(&self) -> bool {
        let transcript = self.cx.read_entity(&self.app, MobileApp::transcript);
        transcript.is_some_and(|transcript| self.cx.read_entity(&transcript, |t, _| t.all_arrived()))
    }

    /// Its status and its events come apart, so either can arrive first.
    pub(crate) fn next_open_approval(&mut self) -> Seq {
        let seen = self.seen_approval;
        let newest = |phone: &Self| {
            let transcript = phone.cx.read_entity(&phone.app, MobileApp::transcript)?;
            let approvals = phone.cx.read_entity(&transcript, |t, _| t.open_approvals());
            approvals.iter().map(|event| event.seq).filter(|seq| *seq > seen).max()
        };
        self.wait("the transcript to show the approval", |phone| newest(phone).is_some());
        self.seen_approval = newest(self).unwrap();
        self.seen_approval
    }

    fn events(&self) -> Vec<ChatEvent> {
        let Some(transcript) = self.cx.read_entity(&self.app, MobileApp::transcript) else { return Vec::new() };
        self.cx.read_entity(&transcript, |t, _| t.loaded_test_events())
    }

    /// Send as soon as the phone reconnects. Read the hub separately only if the answer never shows.
    #[track_caller]
    pub(crate) fn ask_when_hub_returns(&mut self, daemon: &mut TestDaemon, answer: &str) -> RunId {
        let before = self.shown_record().unwrap();
        let previous = before.meta.reading.reply_seq;
        self.wait("the connection to go", |phone| !phone.is_connected());
        daemon.start_hub();
        self.wait("the connection to come back", |phone| phone.is_connected());

        let turn_ended = |phone: &Self| {
            phone.shown_record().is_some_and(|chat| chat.id == before.id && chat.meta.reading.reply_seq > previous)
        };
        self.send(&format!("say:{answer}"));
        self.wait_saying(
            "the agent's answer",
            |phone| turn_ended(phone) && phone.assistant_text().contains(answer),
            |phone| {
                let from = previous.next();
                let recorded = daemon.recorded_events(&before.id).map(|events| event_kinds(&events, from));
                let loaded = event_kinds(&phone.events(), from);
                format!(
                    ", from event {from} the hub recorded {recorded:?}, the phone loaded {loaded:?}, \
                     turn ended on the phone {}, chat error {}",
                    turn_ended(phone),
                    phone.chat_says().is_some()
                )
            },
        );
        assert!(self.has("composer"), "still in the chat");
        self.events()
            .into_iter()
            .find(|event| event.seq > previous && matches!(event.body, EventBody::Assistant { .. }))
            .expect("the new reply")
            .run
            .expect("the run that answered")
    }

    pub(crate) fn assistant_text(&self) -> String {
        let mut text = String::new();
        for event in self.events() {
            if let EventBody::Assistant { blocks, .. } = &event.body {
                for block in blocks {
                    if let ContentBlock::Text { text: t, .. } = block {
                        text.push_str(t);
                    }
                }
            }
        }
        text
    }

    /// A prompt sent while the agent works shows here once it's steered it rather than queued.
    pub(crate) fn prompts(&self) -> Vec<String> {
        let prompt = |event: ChatEvent| match event.body {
            EventBody::UserPrompt { prompt, .. } => Some(prompt.text),
            _ => None,
        };
        self.events().into_iter().filter_map(prompt).collect()
    }
}

fn event_kinds(events: &[ChatEvent], from: Seq) -> Vec<&'static str> {
    use protocol::event::diagnostic::Report;

    events
        .iter()
        .filter(|event| event.seq >= from)
        .map(|event| match &event.body {
            EventBody::AgentExited { reason: ExitReason::StartFailed, .. } => "start_failed",
            EventBody::Diagnostic { fact } if matches!(**fact, Report::PromptDispatched { .. }) => "prompt_dispatched",
            body => body.kind(),
        })
        .collect()
}
