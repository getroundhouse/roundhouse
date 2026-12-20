#![cfg(test)]

use gpui_kit::{ElementId, SharedString};
use protocol::event::{ContentBlock, EventBody};
use protocol::model::SessionStatus;

use super::Ui;

pub(crate) fn id(name: &str) -> SharedString {
    SharedString::from(name.to_string())
}

impl Ui<'_> {
    pub(crate) fn ask(&mut self, prompt: &str) {
        self.paste_text(prompt);
        self.press("enter");
        self.wait("the agent to ask", |ui| ui.session_status() == Some(SessionStatus::WaitingApproval));
        let asked = self.next_open_approval();
        self.wait("what it asks to show", |ui| ui.has(id("question")));
        // What's asked can show before the chat behind it has what came before it, which comes through the chat's own
        // subscription.
        self.wait("the chat behind it to have what it asked", |ui| ui.events().iter().any(|event| event.seq == asked));
    }

    pub(crate) fn let_what_is_asked_settle(&mut self) {
        self.cx.executor().advance_clock(client_transcript::QUESTION_SETTLES);
        self.frame();
        self.wait_for_the_chat_to_settle();
    }

    pub(crate) fn allow_tool_use(&mut self) {
        self.next_open_approval();
        self.wait("the request to be asked", |ui| ui.has(id("question-answer-0")));
        self.click(id("question-answer-0"));
        self.click(id("question-send"));
    }

    pub(crate) fn approve_plan(&mut self) {
        self.answer_plan("approve-plan");
    }

    pub(crate) fn keep_planning(&mut self) {
        self.answer_plan("keep-planning");
    }

    /// A plan's card is drawn in the request's row, which comes only once the log takes it in, so the card can come a
    /// moment after what [`Ui::next_open_approval`] waits for.
    fn answer_plan(&mut self, button: &'static str) {
        let id = ElementId::NamedInteger(button.into(), self.next_open_approval().get());
        self.wait("the plan's buttons", |ui| ui.visible(id.clone()));
        self.click(id);
    }

    /// One after another.
    pub(crate) fn told_to_agent(&self) -> String {
        let mut told = String::new();
        for event in self.events() {
            if let EventBody::AgentUser { blocks, .. } = &event.body {
                for block in blocks {
                    if let ContentBlock::CallResult { output, .. } = block {
                        told.push_str(&client_core::calls::typed::output(output));
                    }
                }
            }
        }
        told
    }

    /// Waits until the chat is idle and its turn is drawn to its end, so reading the transcript next can't race the
    /// separate log subscription.
    #[track_caller]
    pub(crate) fn wait_for_the_turn(&mut self) {
        self.wait("the turn to end", |ui| {
            ui.session_status() == Some(SessionStatus::Idle) && ui.turn_drawn_to_its_end()
        });
    }
}
