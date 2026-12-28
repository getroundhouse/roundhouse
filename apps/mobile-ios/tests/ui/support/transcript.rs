use gpui_kit::AppContext as _;
use mobile::MobileApp;
use protocol::client::chat_view::ChatStatus;
use protocol::event::{ContentBlock, EventBody, SessionEvent};
use protocol::model::Seq;

use super::Phone;

impl Phone<'_> {
    /// Stop also shows during preparation, before there's a turn to steer or interrupt.
    pub(crate) fn start_working(&mut self, prompt: &str) {
        self.send(prompt);
        self.wait("the agent to start working", |phone| {
            let Some(t) = phone.cx.read_entity(&phone.app, MobileApp::transcript) else { return false };
            phone.cx.read_entity(&t, |t, _| t.chat_view().is_some_and(|v| v.status == ChatStatus::Working))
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

    fn events(&self) -> Vec<SessionEvent> {
        let Some(transcript) = self.cx.read_entity(&self.app, MobileApp::transcript) else { return Vec::new() };
        self.cx.read_entity(&transcript, |t, _| t.loaded_test_events())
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
        let prompt = |event: SessionEvent| match event.body {
            EventBody::UserPrompt { prompt, .. } => Some(prompt.text),
            _ => None,
        };
        self.events().into_iter().filter_map(prompt).collect()
    }
}
